//! The error the kernel leaves on a socket.

#![allow(unsafe_code)]

use std::io;
use std::os::fd::{AsRawFd, OwnedFd};

/// Takes the error the kernel left on the socket, clearing it.
pub(crate) fn take_error(fd: &OwnedFd) -> io::Result<Option<io::Error>> {
    let mut value: libc::c_int = 0;
    let mut length = size_of::<libc::c_int>() as libc::socklen_t;
    // SAFETY: `value` is a c_int and `length` its size.
    let got = unsafe {
        libc::getsockopt(
            fd.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_ERROR,
            (&raw mut value).cast(),
            &raw mut length,
        )
    };
    if got < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((value != 0).then(|| io::Error::from_raw_os_error(value)))
}

/// A socket with an error left by a refused datagram, which needs no privilege.
#[cfg(test)]
pub(crate) fn socket_with_an_error() -> OwnedFd {
    let closed = std::net::UdpSocket::bind("127.0.0.1:0").expect("bound");
    let address = closed.local_addr().expect("its address");
    drop(closed);
    let socket = std::net::UdpSocket::bind("127.0.0.1:0").expect("bound");
    socket.connect(address).expect("connected");
    socket.send(&[0]).expect("sent");
    socket.into()
}
