//! Capture devices from a helper: the App Sandbox lets a program use one, but not open it or set it up.

#![allow(unsafe_code)]

use std::io;
use std::mem::zeroed;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd};
use std::sync::{Arc, PoisonError, RwLock};

use crate::MacAddress;
use crate::socket::{Instruction, Program, filter, payload_filter};

const SEE_SENT: libc::c_ulong = 0x8004_4277;
const VLAN: u32 = 0x8100;
const AVTP: u32 = 0x22f0;
const PAYLOADS_BUFFER: u32 = 1 << 16;
const STREAM_BUFFER: u32 = 1 << 20;
const SEND_BUFFER: u32 = 1 << 12;

/// What a capture device is for, which its filter and settings follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Untagged frames of one ethertype, those this computer sends too, and sending.
    Payloads { ethertype: u16 },
    /// AVTP frames of one subtype to either address, tagged or not, those this computer sends left out.
    Stream {
        subtype: u8,
        destinations: [MacAddress; 2],
    },
    /// Sending only.
    Send,
}

impl Kind {
    fn buffer(self) -> u32 {
        match self {
            Self::Payloads { .. } => PAYLOADS_BUFFER,
            Self::Stream { .. } => STREAM_BUFFER,
            Self::Send => SEND_BUFFER,
        }
    }

    fn filter(self) -> Vec<Instruction> {
        match self {
            Self::Payloads { ethertype } => filter(Some(ethertype)),
            Self::Stream {
                subtype,
                destinations,
            } => stream_filter(subtype, destinations),
            Self::Send => filter(None),
        }
    }
}

/// A capture device set up for its kind, and the length each read of it must have.
#[derive(Debug)]
pub struct Device {
    pub fd: OwnedFd,
    pub buffer: u32,
}

impl Device {
    /// Opens one in this program, taking frames to every address where `promiscuous`.
    pub fn open(interface: &str, kind: Kind, promiscuous: bool) -> io::Result<Self> {
        let fd = first_free()?;
        // The buffer is sized before the device is bound.
        control(&fd, libc::BIOCSBLEN, &mut kind.buffer())?;
        bind(&fd, interface)?;
        control(&fd, libc::BIOCIMMEDIATE, &mut 1)?;
        control(&fd, libc::BIOCSHDRCMPLT, &mut 1)?;
        let see_sent = matches!(kind, Kind::Payloads { .. });
        control(&fd, SEE_SENT, &mut u32::from(see_sent))?;
        set_filter(&fd, kind.filter())?;
        let mut buffer = 0;
        control(&fd, libc::BIOCGBLEN, &mut buffer)?;
        let device = Self { fd, buffer };
        if promiscuous && kind != Kind::Send {
            device.take_every_address()?;
        }
        Ok(device)
    }

    pub fn take_every_address(&self) -> io::Result<()> {
        // SAFETY: BIOCPROMISC takes no argument.
        if unsafe { libc::ioctl(self.fd.as_raw_fd(), libc::BIOCPROMISC as _) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Keeps only frames of `ethertype` whose payload starts with an octet from `first` to `last`.
    pub fn keep_payloads_starting(&self, ethertype: u16, first: u8, last: u8) -> io::Result<()> {
        set_filter(&self.fd, payload_filter(ethertype, first, last))
    }

    /// The frames lost since it opened, for want of room.
    pub fn dropped(&self) -> io::Result<u32> {
        let mut stats = [0u32; 2];
        // SAFETY: a bpf_stat is two u_ints, received and dropped.
        if unsafe { libc::ioctl(self.fd.as_raw_fd(), libc::BIOCGSTATS, &raw mut stats) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(stats[1])
    }
}

/// What a helper answers, each device known to it by a number of its own.
pub trait Broker: Send + Sync {
    /// A device taking frames to every address.
    fn open(&self, interface: &str, kind: Kind) -> io::Result<(Device, u64)>;
    fn keep_payloads_starting(&self, device: u64, first: u8, last: u8) -> io::Result<()>;
    fn dropped(&self, device: u64) -> io::Result<u32>;
    fn close(&self, device: u64);
}

static INSTALLED: RwLock<Option<Arc<dyn Broker>>> = RwLock::new(None);

/// Has every capture device opened from now on come from `broker`, or from this program where `None`.
pub fn install(broker: Option<Arc<dyn Broker>>) {
    *INSTALLED.write().unwrap_or_else(PoisonError::into_inner) = broker;
}

pub fn installed() -> Option<Arc<dyn Broker>> {
    INSTALLED
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// A capture device, and the helper it came from if any.
pub struct Capture {
    device: Device,
    kind: Kind,
    helper: Option<(Arc<dyn Broker>, u64)>,
}

impl Capture {
    pub fn open(interface: &str, kind: Kind) -> io::Result<Self> {
        let (device, helper) = match installed() {
            Some(broker) => {
                let (device, number) = broker.open(interface, kind)?;
                (device, Some((broker, number)))
            }
            None => {
                let promiscuous = matches!(kind, Kind::Stream { .. });
                (Device::open(interface, kind, promiscuous)?, None)
            }
        };
        Ok(Self {
            device,
            kind,
            helper,
        })
    }

    pub fn buffer(&self) -> u32 {
        self.device.buffer
    }

    /// Whether it came from a helper, taking frames to every address already.
    pub fn from_helper(&self) -> bool {
        self.helper.is_some()
    }

    pub fn take_every_address(&self) -> io::Result<()> {
        if self.from_helper() {
            return Ok(());
        }
        self.device.take_every_address()
    }

    pub fn keep_payloads_starting(&self, first: u8, last: u8) -> io::Result<()> {
        let Kind::Payloads { ethertype } = self.kind else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        match &self.helper {
            Some((broker, number)) => broker.keep_payloads_starting(*number, first, last),
            None => self.device.keep_payloads_starting(ethertype, first, last),
        }
    }

    pub fn dropped(&self) -> io::Result<u32> {
        match &self.helper {
            Some((broker, number)) => broker.dropped(*number),
            None => self.device.dropped(),
        }
    }
}

impl AsFd for Capture {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.device.fd.as_fd()
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        if let Some((broker, number)) = &self.helper {
            broker.close(*number);
        }
    }
}

/// A capture device opens, here or from the helper.
pub(crate) fn check_access() -> io::Result<()> {
    if installed().is_some() {
        return Ok(());
    }
    first_free().map(drop)
}

fn first_free() -> io::Result<OwnedFd> {
    let mut denied = false;
    for index in 0..256 {
        let path = format!("/dev/bpf{index}\0");
        // SAFETY: `path` is NUL-terminated and lives through the call.
        let raw = unsafe { libc::open(path.as_ptr().cast(), libc::O_RDWR | libc::O_CLOEXEC) };
        if raw >= 0 {
            // SAFETY: `raw` is a descriptor this function just opened.
            return Ok(unsafe { OwnedFd::from_raw_fd(raw) });
        }
        match io::Error::last_os_error().raw_os_error() {
            Some(libc::EACCES | libc::EPERM) => denied = true,
            Some(libc::ENOENT) => break,
            _ => {}
        }
    }
    Err(if denied {
        crate::Blocked::CaptureDevices.error()
    } else {
        io::Error::other("no free /dev/bpf device")
    })
}

/// An interface request naming `interface`.
pub(crate) fn request(interface: &str) -> io::Result<libc::ifreq> {
    // SAFETY: ifreq is plain data, valid when zeroed.
    let mut request: libc::ifreq = unsafe { zeroed() };
    let bytes = interface.as_bytes();
    if bytes.is_empty() || bytes.len() >= request.ifr_name.len() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("no interface named {interface}"),
        ));
    }
    for (place, &byte) in request.ifr_name.iter_mut().zip(bytes) {
        *place = byte as libc::c_char;
    }
    Ok(request)
}

fn bind(fd: &OwnedFd, interface: &str) -> io::Result<()> {
    let mut bound = request(interface)?;
    // SAFETY: `bound` is a valid ifreq that lives through the call.
    if unsafe { libc::ioctl(fd.as_raw_fd(), libc::BIOCSETIF, &raw mut bound) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn control(fd: &OwnedFd, code: libc::c_ulong, value: &mut u32) -> io::Result<()> {
    // SAFETY: each request used here takes a pointer to a u_int, which lives through the call.
    if unsafe { libc::ioctl(fd.as_raw_fd(), code, std::ptr::from_mut(value)) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn set_filter(fd: &OwnedFd, mut instructions: Vec<Instruction>) -> io::Result<()> {
    let mut program = Program {
        length: instructions.len() as u32,
        instructions: instructions.as_mut_ptr(),
    };
    // SAFETY: `program` points at `instructions`, which both live through the call.
    if unsafe { libc::ioctl(fd.as_raw_fd(), libc::BIOCSETF, &raw mut program) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn stream_filter(subtype: u8, destinations: [MacAddress; 2]) -> Vec<Instruction> {
    let step = |code: u16, jump_true: u8, jump_false: u8, value: u32| Instruction {
        code,
        jump_true,
        jump_false,
        value,
    };
    let halves = |MacAddress(mac): MacAddress| {
        (
            u32::from_be_bytes([mac[0], mac[1], mac[2], mac[3]]),
            u32::from(u16::from_be_bytes([mac[4], mac[5]])),
        )
    };
    let [(high, low), (other_high, other_low)] = destinations.map(halves);
    vec![
        step(0x20, 0, 0, 0),                  // 0: ld [0]
        step(0x15, 0, 2, high),               // 1: jeq #first[0..4], else 4
        step(0x28, 0, 0, 4),                  // 2: ldh [4]
        step(0x15, 4, 0, low),                // 3: jeq #first[4..6], 8
        step(0x20, 0, 0, 0),                  // 4: ld [0]
        step(0x15, 0, 12, other_high),        // 5: jeq #second[0..4], else 18
        step(0x28, 0, 0, 4),                  // 6: ldh [4]
        step(0x15, 0, 10, other_low),         // 7: jeq #second[4..6], else 18
        step(0x28, 0, 0, 12),                 // 8: ldh [12]
        step(0x15, 0, 2, AVTP),               // 9: jeq #avtp, else 12
        step(0x30, 0, 0, 14),                 // 10: ldb [14]
        step(0x05, 0, 0, 4),                  // 11: ja 16
        step(0x15, 0, 5, VLAN),               // 12: jeq #vlan, else 18
        step(0x28, 0, 0, 16),                 // 13: ldh [16]
        step(0x15, 0, 3, AVTP),               // 14: jeq #avtp, else 18
        step(0x30, 0, 0, 18),                 // 15: ldb [18]
        step(0x15, 0, 1, u32::from(subtype)), // 16: jeq #subtype, else 18
        step(0x06, 0, 0, u32::MAX),           // 17: ret #-1
        step(0x06, 0, 0, 0),                  // 18: ret #0
    ]
}
