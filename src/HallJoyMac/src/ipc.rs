//! Private filesystem socket on Darwin. The Store file lock is already
//! owned before binding. Never unlink a regular file, symlink or foreign node.
use std::{
    fs, io,
    os::{
        fd::AsRawFd,
        unix::{
            fs::{FileTypeExt, MetadataExt, PermissionsExt},
            net::{SocketAddr, UnixListener, UnixStream},
        },
    },
    path::{Path, PathBuf},
};

pub(super) fn address(root: &Path) -> io::Result<SocketAddr> {
    SocketAddr::from_pathname(root.join("activate.sock"))
}
pub(super) fn local(peer: &UnixStream) -> bool {
    let (mut user, mut group) = (0, 0);
    // SAFETY: the connected fd remains borrowed, and both buffers are live.
    unsafe {
        libc::getpeereid(peer.as_raw_fd(), &mut user, &mut group) == 0 && user == libc::geteuid()
    }
}
pub(super) struct Cleanup(PathBuf, u64, u64);
impl Cleanup {
    fn key(path: &Path) -> io::Result<(u64, u64)> {
        let m = fs::symlink_metadata(path)?;
        if !m.file_type().is_socket() || m.uid() != unsafe { libc::geteuid() } {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        Ok((m.dev(), m.ino()))
    }
    pub(super) fn new(listener: &UnixListener) -> io::Result<Self> {
        let address = listener.local_addr()?;
        let p = address.as_pathname().ok_or(io::ErrorKind::InvalidInput)?;
        let (dev, ino) = Self::key(p)?;
        Ok(Self(p.to_owned(), dev, ino))
    }
}
impl Drop for Cleanup {
    fn drop(&mut self) {
        if Self::key(&self.0).ok() == Some((self.1, self.2)) {
            let _ = fs::remove_file(&self.0);
        }
    }
}
pub(super) fn bind(root: &Path) -> io::Result<UnixListener> {
    let addr = address(root)?;
    let path = addr.as_pathname().ok_or(io::ErrorKind::InvalidInput)?;
    match Cleanup::key(path) {
        Ok(identity) => {
            match UnixStream::connect(path) {
                Ok(_) => return Err(io::ErrorKind::AddrInUse.into()),
                Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => {}
                Err(e) => return Err(e),
            }
            if Cleanup::key(path)? != identity {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            fs::remove_file(path)?;
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let listener = UnixListener::bind(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    listener.set_nonblocking(true)?;
    Ok(listener)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, os::unix::fs::symlink};

    #[test]
    fn only_a_stale_private_socket_is_replaced() -> io::Result<()> {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("hj-{n:x}"));
        fs::DirBuilder::new().create(&root)?;
        let path = root.join("activate.sock");
        let target = root.join("guard");
        fs::File::create_new(&target)?.write_all(b"unchanged")?;
        symlink(&target, &path)?;
        assert_eq!(
            bind(&root).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert!(fs::symlink_metadata(&path)?.is_symlink());
        fs::remove_file(&path)?;
        drop(bind(&root)?);
        assert!(path.exists());
        let listener = bind(&root)?;
        let cleanup = Cleanup::new(&listener)?;
        assert_eq!(fs::metadata(&path)?.mode() & 0o777, 0o600);
        let peer = UnixStream::connect(&path)?;
        let incoming = listener.accept()?.0;
        assert!(local(&peer) && local(&incoming));
        assert_eq!(bind(&root).unwrap_err().kind(), io::ErrorKind::AddrInUse);
        drop((peer, incoming, listener));
        fs::remove_file(&path)?;
        fs::rename(&target, &path)?;
        drop(cleanup);
        assert_eq!(fs::read(&path)?, b"unchanged");
        fs::remove_file(path)?;
        fs::remove_dir(root)
    }
}
