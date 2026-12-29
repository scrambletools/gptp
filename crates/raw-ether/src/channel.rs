//! Raw Ethernet through macOS' own Ethernet channels, of the Network
//! framework, rather than `/dev/bpf*`: what an app in the App Sandbox may
//! use, so one from the App Store too. It takes the entitlement
//! `com.apple.developer.networking.custom-protocol`, which a provisioning
//! profile has to grant.
//!
//! A channel takes the frames of its ethertype that arrive on the
//! interface away from the system, macOS' own AVB included, for as long as
//! it is open. It hears nothing this computer sends.

use std::cell::Cell;
use std::collections::VecDeque;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::io;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::{Duration, Instant};

use block2::{DynBlock, RcBlock};

use super::{Blocked, Received};
use crate::MacAddress;

/// How long the system may take to open a channel, and to close it.
const PATIENCE: Duration = Duration::from_secs(5);
/// Frames kept for a program slow to receive them; past that the oldest
/// go, as from a full capture buffer.
const MOST_WAITING: usize = 4096;

/// `nw_ethernet_channel_state_t`.
const READY: c_int = 3;
const FAILED: c_int = 4;
const CANCELLED: c_int = 5;
/// `nw_error_domain_posix`.
const POSIX: c_int = 1;

type Object = *mut c_void;
type Address = *const [u8; 6];
type StateHandler = DynBlock<dyn Fn(c_int, Object)>;
type FrameHandler = DynBlock<dyn Fn(Object, u16, Address, Address)>;
type PathHandler = DynBlock<dyn Fn(Object)>;
/// It answers with a C `bool`, 1 to go on to the next interface.
type InterfaceHandler = DynBlock<dyn Fn(Object) -> u8>;

#[link(name = "Network", kind = "framework")]
unsafe extern "C" {
    fn nw_retain(object: Object) -> Object;
    fn nw_release(object: Object);
    fn nw_path_monitor_create() -> Object;
    fn nw_path_monitor_set_queue(monitor: Object, queue: Object);
    fn nw_path_monitor_set_update_handler(monitor: Object, handler: &PathHandler);
    fn nw_path_monitor_start(monitor: Object);
    fn nw_path_monitor_cancel(monitor: Object);
    fn nw_path_enumerate_interfaces(path: Object, handler: &InterfaceHandler);
    fn nw_interface_get_name(interface: Object) -> *const c_char;
    fn nw_ethernet_channel_create(ethertype: u16, interface: Object) -> Object;
    fn nw_ethernet_channel_set_queue(channel: Object, queue: Object);
    fn nw_ethernet_channel_set_state_changed_handler(channel: Object, handler: &StateHandler);
    fn nw_ethernet_channel_set_receive_handler(channel: Object, handler: &FrameHandler);
    fn nw_ethernet_channel_start(channel: Object);
    fn nw_ethernet_channel_cancel(channel: Object);
    fn nw_ethernet_channel_send(
        channel: Object,
        content: Object,
        vlan_tag: u16,
        remote: Address,
        completion: &DynBlock<dyn Fn(Object)>,
    );
    fn nw_error_get_error_domain(error: Object) -> c_int;
    fn nw_error_get_error_code(error: Object) -> c_int;
}

unsafe extern "C" {
    fn dispatch_queue_create(label: *const c_char, attributes: *const c_void) -> Object;
    fn dispatch_release(object: Object);
    fn dispatch_data_create(
        buffer: *const c_void,
        size: usize,
        queue: Object,
        destructor: *const c_void,
    ) -> Object;
    fn dispatch_data_create_map(
        data: Object,
        buffer: *mut *const c_void,
        size: *mut usize,
    ) -> Object;
}

/// An object of the Network framework, held until dropped.
struct Held(NonNull<c_void>);

// SAFETY: the framework's objects are used from any thread, and count
// their references atomically.
unsafe impl Send for Held {}
// SAFETY: as above.
unsafe impl Sync for Held {}

impl Held {
    fn as_ptr(&self) -> Object {
        self.0.as_ptr()
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        // SAFETY: this holds one reference, given up here.
        unsafe { nw_release(self.as_ptr()) };
    }
}

/// A serial queue of Grand Central Dispatch.
struct Queue(NonNull<c_void>);

// SAFETY: queues are made to be used from any thread.
unsafe impl Send for Queue {}
// SAFETY: as above.
unsafe impl Sync for Queue {}

impl Queue {
    fn new() -> io::Result<Self> {
        // SAFETY: the label is a string that lives through the call; no
        // attributes make a serial queue.
        let queue = unsafe { dispatch_queue_create(c"raw-ether".as_ptr(), std::ptr::null()) };
        NonNull::new(queue)
            .map(Self)
            .ok_or_else(|| io::Error::other("no dispatch queue"))
    }

    fn as_ptr(&self) -> Object {
        self.0.as_ptr()
    }
}

impl Drop for Queue {
    fn drop(&mut self) {
        // SAFETY: this holds one reference, given up here; whatever still
        // runs on the queue holds its own.
        unsafe { dispatch_release(self.as_ptr()) };
    }
}

/// How long each kind of path monitor may take to answer.
const MONITOR: Duration = Duration::from_secs(2);

/// A path monitor for every interface the system would route over.
fn routed() -> Object {
    // SAFETY: takes nothing and returns an object to release.
    unsafe { nw_path_monitor_create() }
}

/// A path monitor for the interfaces that can have Ethernet channels, also
/// those with no IP address, from macOS 13; null before that. Without the
/// entitlement it never answers.
fn for_channels() -> Object {
    // SAFETY: the name is a string that lives through the call.
    let made_for = unsafe {
        libc::dlsym(
            libc::RTLD_DEFAULT,
            c"nw_path_monitor_create_for_ethernet_channel".as_ptr(),
        )
    };
    if made_for.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: the function found is declared to take nothing and return an
    // object to release.
    unsafe {
        let create: unsafe extern "C" fn() -> Object = std::mem::transmute(made_for);
        create()
    }
}

/// The system's object for the interface named `name`.
fn find(name: &str) -> io::Result<Held> {
    for create in [routed, for_channels] {
        if let Some(monitor) = NonNull::new(create()).map(Held)
            && let Some(found) = look(&monitor, name)?
        {
            return Ok(found);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        format!("no interface named {name} for an Ethernet channel"),
    ))
}

/// The interface named `name`, if `monitor`, not yet started, tells of it.
fn look(monitor: &Held, name: &str) -> io::Result<Option<Held>> {
    let queue = Queue::new()?;
    let (found, answers) = mpsc::channel();
    let wanted = name.to_owned();
    let handler = RcBlock::new(move |path: Object| {
        let hit = Rc::new(Cell::new(None));
        let kept = Rc::clone(&hit);
        let wanted = wanted.clone();
        let look = RcBlock::new(move |interface: Object| -> u8 {
            // SAFETY: the interface is valid through this call, and so is
            // its name; it is retained to be kept past it.
            unsafe {
                if CStr::from_ptr(nw_interface_get_name(interface)).to_bytes() != wanted.as_bytes()
                {
                    return 1;
                }
                kept.set(NonNull::new(nw_retain(interface)).map(Held));
            }
            0
        });
        // SAFETY: the path is valid through this call, which is done with
        // the block when it returns.
        unsafe { nw_path_enumerate_interfaces(path, &look) };
        let _ = found.send(hit.take());
    });
    // SAFETY: the monitor and queue are valid, and the monitor keeps its
    // own references to the queue and the block.
    unsafe {
        nw_path_monitor_set_queue(monitor.as_ptr(), queue.as_ptr());
        nw_path_monitor_set_update_handler(monitor.as_ptr(), &handler);
        nw_path_monitor_start(monitor.as_ptr());
    }
    let answer = answers.recv_timeout(MONITOR);
    // SAFETY: the monitor is valid, and told once.
    unsafe { nw_path_monitor_cancel(monitor.as_ptr()) };
    Ok(answer.ok().flatten())
}

/// A frame heard: where from, whether sent to a group, and its payload.
struct Frame {
    source: MacAddress,
    group: bool,
    payload: Vec<u8>,
}

#[derive(Default)]
struct Heard {
    frames: VecDeque<Frame>,
    /// The channel opened, at least once.
    ready: bool,
    /// It is closed, and calls nothing any more.
    closed: bool,
    /// Why it does not work, as an `errno`, or 0 when macOS gave another
    /// kind of reason.
    error: Option<i32>,
    /// The first octets of the payloads kept.
    first: Option<(u8, u8)>,
}

/// What the channel's queue and the program share.
#[derive(Default)]
struct Shared {
    heard: Mutex<Heard>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Heard> {
        self.heard.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits until something changes, or `deadline` passes: false then.
    fn wait<'a>(
        &self,
        heard: MutexGuard<'a, Heard>,
        deadline: Option<Instant>,
    ) -> (MutexGuard<'a, Heard>, bool) {
        let Some(deadline) = deadline else {
            let heard = self
                .changed
                .wait(heard)
                .unwrap_or_else(PoisonError::into_inner);
            return (heard, true);
        };
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return (heard, false);
        }
        let (heard, _) = self
            .changed
            .wait_timeout(heard, left)
            .unwrap_or_else(PoisonError::into_inner);
        (heard, true)
    }

    fn state(&self, state: c_int, error: Object) {
        let mut heard = self.lock();
        match state {
            READY => {
                heard.ready = true;
                heard.error = None;
            }
            FAILED => heard.error = Some(errno(error)),
            CANCELLED => heard.closed = true,
            // Waiting, for a link that is down say, it recovers by itself.
            _ => {}
        }
        self.changed.notify_all();
    }

    fn frame(&self, frame: Frame) {
        let mut heard = self.lock();
        if let Some((first, last)) = heard.first
            && !frame
                .payload
                .first()
                .is_some_and(|octet| (first..=last).contains(octet))
        {
            return;
        }
        if heard.frames.len() >= MOST_WAITING {
            heard.frames.pop_front();
        }
        heard.frames.push_back(frame);
        self.changed.notify_all();
    }
}

/// The `errno` in an error of the Network framework, or 0.
fn errno(error: Object) -> i32 {
    if error.is_null() {
        return 0;
    }
    // SAFETY: the error is valid through the handler's call this is part of.
    unsafe {
        if nw_error_get_error_domain(error) == POSIX {
            nw_error_get_error_code(error)
        } else {
            0
        }
    }
}

fn failure(errno: i32) -> io::Error {
    match errno {
        0 => io::Error::other("the Ethernet channel failed"),
        errno => io::Error::from_raw_os_error(errno),
    }
}

/// Copies what a dispatch data object holds.
fn octets(data: Object) -> Vec<u8> {
    if data.is_null() {
        return Vec::new();
    }
    let mut start: *const c_void = std::ptr::null();
    let mut size = 0;
    // SAFETY: the data is valid through the handler's call this is part
    // of. The map keeps the octets it points at until released.
    unsafe {
        let map = dispatch_data_create_map(data, &raw mut start, &raw mut size);
        let copy = if start.is_null() {
            Vec::new()
        } else {
            std::slice::from_raw_parts(start.cast::<u8>(), size).to_vec()
        };
        if !map.is_null() {
            dispatch_release(map);
        }
        copy
    }
}

pub struct Socket {
    channel: Held,
    /// What the channel calls its handlers on.
    _queue: Queue,
    shared: Arc<Shared>,
}

/// Whether the entitlement is there shows only as a channel is made, for
/// which there has to be an interface.
pub fn check_access() -> io::Result<()> {
    Ok(())
}

impl Socket {
    pub fn open(interface: &str, ethertype: u16) -> io::Result<Self> {
        let found = find(interface)?;
        let queue = Queue::new()?;
        // SAFETY: the interface is valid, and the channel keeps its own
        // reference to it.
        let channel = unsafe { nw_ethernet_channel_create(ethertype, found.as_ptr()) };
        let channel = NonNull::new(channel)
            .map(Held)
            .ok_or_else(|| Blocked::Entitlement.error())?;
        let shared = Arc::new(Shared::default());
        let states = Arc::clone(&shared);
        let on_state = RcBlock::new(move |state, error| states.state(state, error));
        let frames = Arc::clone(&shared);
        let on_frame = RcBlock::new(
            move |content: Object, _vlan: u16, local: Address, remote: Address| {
                if local.is_null() || remote.is_null() {
                    return;
                }
                // SAFETY: both addresses are valid through this call.
                let (local, remote) = unsafe { (*local, *remote) };
                frames.frame(Frame {
                    source: MacAddress(remote),
                    group: local[0] & 1 == 1,
                    payload: octets(content),
                });
            },
        );
        let socket = Self {
            channel,
            _queue: queue,
            shared,
        };
        // SAFETY: the channel and queue are valid, and the channel keeps
        // its own references to the queue and the blocks. It is started
        // once, with both handlers set.
        unsafe {
            let channel = socket.channel.as_ptr();
            nw_ethernet_channel_set_queue(channel, socket._queue.as_ptr());
            nw_ethernet_channel_set_state_changed_handler(channel, &on_state);
            nw_ethernet_channel_set_receive_handler(channel, &on_frame);
            nw_ethernet_channel_start(channel);
        }
        let deadline = Some(Instant::now() + PATIENCE);
        let mut heard = socket.shared.lock();
        while !heard.ready {
            if let Some(error) = heard.error {
                return Err(failure(error));
            }
            let (next, in_time) = socket.shared.wait(heard, deadline);
            heard = next;
            if !in_time {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("the Ethernet channel on {interface} did not open"),
                ));
            }
        }
        drop(heard);
        Ok(socket)
    }

    /// A channel hears every group the interface takes in.
    pub fn join_multicast(&self, _group: MacAddress) -> io::Result<()> {
        Ok(())
    }

    pub fn set_promiscuous(&self, on: bool) -> io::Result<()> {
        if !on {
            return Ok(());
        }
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "an Ethernet channel hears only what is sent to this computer",
        ))
    }

    pub fn ignore_outgoing(&self) -> io::Result<()> {
        Ok(())
    }

    pub fn keep_payloads_starting(&self, first: u8, last: u8) -> io::Result<()> {
        self.shared.lock().first = Some((first, last));
        Ok(())
    }

    /// Hands the frame to the system. Whether it left shows later, if at
    /// all, as with a capture device.
    pub fn send(&self, destination: MacAddress, payload: &[u8]) -> io::Result<()> {
        if let Some(error) = self.shared.lock().error {
            return Err(failure(error));
        }
        let done = RcBlock::new(|_error: Object| {});
        // SAFETY: the payload is copied, as no destructor asks. The
        // channel keeps its own references to the data and the block, and
        // copies the address.
        unsafe {
            let data = dispatch_data_create(
                payload.as_ptr().cast(),
                payload.len(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            nw_ethernet_channel_send(
                self.channel.as_ptr(),
                data,
                0,
                &raw const destination.0,
                &done,
            );
            dispatch_release(data);
        }
        Ok(())
    }

    pub fn receive(
        &self,
        buffer: &mut [u8],
        timeout: Option<Duration>,
    ) -> io::Result<Option<Received>> {
        let deadline = timeout.map(|timeout| Instant::now() + timeout);
        let mut heard = self.shared.lock();
        loop {
            if let Some(frame) = heard.frames.pop_front() {
                let length = frame.payload.len().min(buffer.len());
                buffer[..length].copy_from_slice(&frame.payload[..length]);
                return Ok(Some(Received {
                    source: frame.source,
                    length,
                    group: frame.group,
                }));
            }
            if let Some(error) = heard.error {
                return Err(failure(error));
            }
            let (next, in_time) = self.shared.wait(heard, deadline);
            heard = next;
            if !in_time {
                return Ok(None);
            }
        }
    }
}

impl Drop for Socket {
    /// Waits for the channel to close, so the frames are the system's
    /// again and another channel can open.
    fn drop(&mut self) {
        // SAFETY: the channel is valid, and told once.
        unsafe { nw_ethernet_channel_cancel(self.channel.as_ptr()) };
        let deadline = Some(Instant::now() + PATIENCE);
        let mut heard = self.shared.lock();
        while !heard.closed {
            let (next, in_time) = self.shared.wait(heard, deadline);
            heard = next;
            if !in_time {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_an_interface_and_says_what_a_channel_needs() {
        let interfaces = crate::interfaces();
        let Some(up) = interfaces.iter().find(|found| found.up && found.physical) else {
            return;
        };
        // Tests are not signed with the entitlement.
        let error = Socket::open(&up.name, 0x22f0).err().expect("no channel");
        assert_eq!(Blocked::of(&error), Some(Blocked::Entitlement), "{error}");
        let error = Socket::open("en999", 0x22f0).err().expect("no interface");
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn keeps_the_payloads_asked_for() {
        let shared = Shared::default();
        shared.lock().first = Some((0xfa, 0xfc));
        for payload in [vec![0xfa], vec![0x02], vec![], vec![0xfc, 1]] {
            shared.frame(Frame {
                source: MacAddress([2, 0, 0, 0, 0, 1]),
                group: false,
                payload,
            });
        }
        let heard = shared.lock();
        let kept: Vec<_> = heard
            .frames
            .iter()
            .map(|frame| &frame.payload[..])
            .collect();
        assert_eq!(kept, [&[0xfa][..], &[0xfc, 1]]);
    }
}
