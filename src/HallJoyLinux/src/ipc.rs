//! Abstract Unix socket scoped to the owner and profile directory.
use std::{io, os::{fd::AsRawFd, linux::net::SocketAddrExt, unix::{
    fs::MetadataExt, net::{SocketAddr, UnixListener, UnixStream},
}}, path::Path};

pub(super) fn address(root: &Path) -> io::Result<SocketAddr> {
    let stat = root.metadata()?;
    SocketAddr::from_abstract_name(
        format!(
            "halljoy-{}-{}-{}",
            unsafe { libc::geteuid() },
            stat.dev(),
            stat.ino()
        )
        .as_bytes(),
    )
}
pub(super) fn local(peer: &UnixStream) -> bool {
    let mut credentials = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut size = size_of::<libc::ucred>() as libc::socklen_t;
    // The fd is borrowed during getsockopt and the buffer has exactly size bytes.
    unsafe {
        libc::getsockopt(
            peer.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut credentials as *mut libc::ucred).cast(),
            &mut size,
        ) == 0
            && size as usize == size_of::<libc::ucred>()
            && credentials.uid == libc::geteuid()
    }
}
pub(super) fn bind(root: &Path) -> io::Result<UnixListener> {
    let listener = UnixListener::bind_addr(&address(root)?)?;
    listener.set_nonblocking(true)?;
    Ok(listener)
}

// These tests own well-known service names. They must never claim them in
// the interactive user's session. The fixed path belongs to the QEMU guest.
#[cfg(test)]
pub(crate) fn assert_private_bus() {
    use std::os::unix::fs::FileTypeExt;
    let address = std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap();
    let socket = Path::new(address.strip_prefix("unix:path=").expect("private session bus"));
    assert!(socket.symlink_metadata().unwrap().file_type().is_socket());
    if address == "unix:path=/tmp/halljoy-qa-bus" {
        return;
    }
    let dir = socket.parent().unwrap();
    let suffix = dir.to_str().unwrap().strip_prefix("/tmp/halljoy-bus-").unwrap();
    assert!(suffix.len() == 8 && suffix.bytes().all(|c| c.is_ascii_alphanumeric()));
    assert_eq!(address, format!("unix:path=/tmp/halljoy-bus-{suffix}/bus"));
    let meta = dir.symlink_metadata().unwrap();
    assert!(meta.is_dir() && meta.mode() & 0o077 == 0);
    // SAFETY: geteuid has no arguments.
    assert_eq!(meta.uid(), unsafe { libc::geteuid() });
}
