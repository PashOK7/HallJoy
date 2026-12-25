//! Recover normal typing if the owning process dies during a mode change.
//! One guard per verified active collection. No inventory scans, device
//! selection by name, arbitrary command payloads, or idle polling.
use super::hid_host::{self, Candidate, File};
use halljoy_mapping::vendor_hid::{mad68_dual, mad68pr};
use std::{
    io::{self, Read, Write},
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

const MAGIC: [u8; 8] = *b"HJ_typ01";
const READY: [u8; 8] = *b"HJ_ready";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Mode {
    ProR = 1,
    Dual = 2,
}

impl Mode {
    pub(super) fn id(self) -> (u16, u16) {
        match self {
            Self::ProR => mad68pr::USB,
            Self::Dual => mad68_dual::USB,
        }
    }

    pub(super) fn reviewed(self, revision: u16, interface: Option<u16>, descriptor: &[u8]) -> bool {
        (self != Self::ProR || (revision == mad68pr::REVIEWED && interface == Some(1)))
            && super::vendor::restore_collection(self, descriptor)
    }
    fn restore(self, mut write: impl FnMut(&[u8]) -> io::Result<usize>) -> io::Result<()> {
        let report: &[u8] = match self {
            Self::ProR => &mad68pr::restore_report(),
            Self::Dual => &mad68_dual::restore_report(),
        };
        if write(report)? != report.len() {
            return Err(io::ErrorKind::WriteZero.into());
        }
        Ok(())
    }
}

pub(super) struct Guard {
    child: Option<Child>,
    active: bool,
}

impl Guard {
    pub(super) fn start(mode: Mode, device: &File, node: &Candidate) -> io::Result<Self> {
        let target = hid_host::RestoreTarget::new(device, node)?;
        let mut cmd = Command::new(std::env::current_exe()?);
        #[cfg(not(test))]
        cmd.arg("--halljoy-typing-guard");
        #[cfg(test)]
        cmd.args([
            "--exact",
            "platform::typing::child_process",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ]);
        target.configure(&mut cmd)?;
        Self::launch(cmd, mode, |child| target.share(child))
    }

    fn launch(
        mut cmd: Command,
        mode: Mode,
        share: impl FnOnce(&Child) -> io::Result<[u64; 2]>,
    ) -> io::Result<Self> {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let init = (|| -> io::Result<()> {
            let [handle, token] = share(&child)?;
            let pipe = child.stdin.as_mut().ok_or(io::ErrorKind::BrokenPipe)?;
            pipe.write_all(&MAGIC)?;
            pipe.write_all(&[mode as u8])?;
            pipe.write_all(&handle.to_le_bytes())?;
            pipe.write_all(&token.to_le_bytes())?;
            // Only the handshake uses this thread. Never block discovery on
            // an unresponsive child, and leave no polling worker in the parent.
            let mut reader = child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
            let (send, recv) = mpsc::sync_channel(1);
            let worker = std::thread::Builder::new()
                .name("typing-guard-ready".into())
                .spawn(move || {
                    let mut answer = [0; 8];
                    let result = reader.read_exact(&mut answer).and_then(|_| {
                        // Only the Rust test harness emits a prefix on stdout.
                        #[cfg(test)]
                        for _ in 0..256 {
                            if answer == READY {
                                break;
                            }
                            answer.rotate_left(1);
                            reader.read_exact(&mut answer[7..])?;
                        }
                        if answer == READY {
                            Ok(())
                        } else {
                            Err(io::ErrorKind::InvalidData.into())
                        }
                    });
                    let _ = send.send(result);
                })?;
            let result = recv
                .recv_timeout(Duration::from_secs(2))
                .map_err(|_| io::ErrorKind::TimedOut)?;
            let _ = worker.join();
            result
        })();
        if let Err(error) = init {
            // The arm message is sent strictly after this handshake.
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        Ok(Self {
            child: Some(child),
            active: false,
        })
    }

    pub(super) fn set(&mut self, active: bool) -> io::Result<()> {
        if self.active == active {
            return Ok(());
        }
        let child = self.child.as_mut().ok_or(io::ErrorKind::BrokenPipe)?;
        if child.try_wait()?.is_some() {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        child
            .stdin
            .as_mut()
            .ok_or(io::ErrorKind::BrokenPipe)?
            .write_all(&[u8::from(active)])?;
        self.active = active;
        Ok(())
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        drop(child.stdin.take());
        let until = Instant::now() + Duration::from_millis(250);
        // Keep the HID writer lease until the guard has consumed its final
        // state. Normal exit is bounded even when a USB device disappears.
        while matches!(child.try_wait(), Ok(None)) {
            if Instant::now() >= until {
                // Reap late exits on Unix, without cancelling an active
                // recovery write for a slow or suspended device.
                #[cfg(unix)]
                let _ = std::thread::Builder::new()
                    .name("typing-guard-exit".into())
                    .spawn(move || {
                        let _ = child.wait();
                    });
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

fn monitor<F: FnMut(&[u8]) -> io::Result<usize>>(
    mut read: impl Read,
    mut ready: impl Write,
    prepare: impl FnOnce(Mode, [u64; 2]) -> io::Result<F>,
) -> io::Result<()> {
    let mut tag = [0; 8];
    read.read_exact(&mut tag)?;
    if tag != MAGIC {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut byte = [0];
    read.read_exact(&mut byte)?;
    let mode = match byte[0] {
        1 => Mode::ProR,
        2 => Mode::Dual,
        _ => return Err(io::ErrorKind::InvalidData.into()),
    };
    let mut ids = [0; 2];
    for id in &mut ids {
        read.read_exact(&mut tag)?;
        *id = u64::from_le_bytes(tag);
    }
    let writer = prepare(mode, ids)?;
    ready.write_all(&READY)?;
    ready.flush()?;
    let mut pending = false;
    loop {
        match read.read(&mut byte) {
            Ok(1) if byte[0] <= 1 => pending = byte[0] == 1,
            Err(ref error) if error.kind() == io::ErrorKind::Interrupted => continue,
            _ => break,
        }
    }
    if pending {
        mode.restore(writer)?;
    }
    Ok(())
}

pub(crate) fn typing_child() -> io::Result<()> {
    monitor(io::stdin().lock(), io::stdout().lock(), |mode, ids| {
        let mut target = hid_host::RestoreTarget::receive(mode, ids)?;
        Ok(move |packet: &[u8]| target.send(packet))
    })
}

#[cfg(unix)]
pub(super) mod unix {
    use std::{
        fs::File,
        io,
        os::{
            fd::{AsRawFd, FromRawFd},
            unix::process::CommandExt,
        },
        process::Command,
    };

    pub(in crate::platform) fn configure(cmd: &mut Command, file: &File) -> io::Result<()> {
        let fd = file.as_raw_fd();
        if fd < 3 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        // SAFETY: the target retains file through spawn. Only change the
        // close-on-exec flag in the child, using an async-signal-safe operation.
        unsafe {
            cmd.pre_exec(move || {
                if libc::fcntl(fd, libc::F_SETFD, 0) == -1 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        Ok(())
    }

    pub(in crate::platform) fn receive(raw: u64) -> io::Result<File> {
        let fd = i32::try_from(raw).map_err(|_| io::ErrorKind::InvalidData)?;
        if fd < 3 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        // SAFETY: the kernel validates the inherited FD. Never take ownership
        // of a numeric argument without acquiring a new file descriptor.
        let owned = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 3) };
        if owned < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(unsafe { File::from_raw_fd(owned) })
    }
}

#[cfg(test)]
#[test]
#[ignore = "companion of isolated USB tests"]
fn child_process() {
    typing_child().unwrap();
}

// Same anonymous pipes and process entry as production. The peer validates
// exact recovery reports in memory. It never opens a device.
pub(crate) fn fixture_peer() -> io::Result<()> {
    let mut actual = None;
    let mut expected = None;
    monitor(io::stdin().lock(), io::stdout().lock(), |mode, ids| {
        match ids {
            [0, 0] => {}
            [0, 1] => expected = Some(mode),
            _ => return Err(io::ErrorKind::InvalidData.into()),
        }
        Ok(|p: &[u8]| {
            let identity = match p {
                [0, 0x55, 0xa9, tail @ ..] if tail.len() == 62 && tail.iter().all(|&b| b == 0) => {
                    Mode::ProR
                }
                [6, 0x36, 0, 0, 1, 0x37, 0, 0, tail @ ..]
                    if tail.len() == 56 && tail.iter().all(|&b| b == 0) =>
                {
                    Mode::Dual
                }
                _ => return Err(io::ErrorKind::InvalidData.into()),
            };
            if actual.replace(identity).is_some() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            Ok(p.len())
        })
    })?;
    if actual != expected {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

pub(crate) fn qualify() -> io::Result<()> {
    for mode in [Mode::ProR, Mode::Dual] {
        for states in [&[][..], &[true, false], &[true], &[true, false, true, true]] {
            let mut cmd = Command::new(std::env::current_exe()?);
            cmd.arg("--halljoy-test-typing-peer");
            let mut watch = Guard::launch(cmd, mode, |_| {
                Ok([0, u64::from(states.last() == Some(&true))])
            })?;
            for &active in states {
                watch.set(active)?;
            }
            let mut child = watch.child.take().ok_or(io::ErrorKind::BrokenPipe)?;
            drop(child.stdin.take());
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                if let Some(result) = child.try_wait()? {
                    if !result.success() {
                        return Err(io::Error::other("typing guard recovery fixture failed"));
                    }
                    break;
                }
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(io::ErrorKind::TimedOut.into());
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_identity_and_report_only() {
        let pro = [
            5, 1, 9, 0, 0xa1, 1, 0x75, 8, 0x95, 64, 0x81, 2, 0x91, 2, 0xc0,
        ];
        let dual = [
            6, 0x87, 0xff, 9, 0x20, 0xa1, 1, 0x85, 6, 0x75, 8, 0x95, 63, 0x81, 2, 0x91, 2, 0xc0,
        ];
        assert!(Mode::ProR.reviewed(0x102, Some(1), &pro));
        assert!(Mode::Dual.reviewed(0, None, &dual));
        assert!(!Mode::ProR.reviewed(0x102, Some(0), &pro));
        assert!(!Mode::ProR.reviewed(0x103, Some(1), &pro));
        assert!(!Mode::ProR.reviewed(0x102, Some(1), &dual));
        assert!(!Mode::Dual.reviewed(0, None, &pro));
    }
    #[test]
    fn only_a_pending_state_sends_one_restore() {
        for mode in [Mode::ProR, Mode::Dual] {
            let init = [&MAGIC[..], &[mode as u8], &[0; 16]].concat();
            for states in [&[][..], &[1, 0], &[1], &[1, 0, 1], &[1, 3], &[3]] {
                let data = [&init[..], states].concat();
                let mut writes = vec![];
                let mut ack = vec![];
                monitor(data.as_slice(), &mut ack, |found, ids| {
                    assert_eq!((found, ids), (mode, [0, 0]));
                    Ok(|p: &[u8]| {
                        writes.push(p.to_vec());
                        Ok(p.len())
                    })
                })
                .unwrap();
                assert_eq!(ack, READY);
                let expected = match mode {
                    Mode::ProR => mad68pr::restore_report().to_vec(),
                    Mode::Dual => mad68_dual::restore_report().to_vec(),
                };
                if matches!(states, [1] | [1, 0, 1] | [1, 3]) {
                    assert_eq!(writes, [expected]);
                } else {
                    assert!(writes.is_empty());
                }
            }
            assert!(mode.restore(|_| Ok(0)).is_err());
            for n in 0..init.len() {
                let mut ack = vec![];
                let result = monitor(&init[..n], &mut ack, |_, _| {
                    Ok(|_: &[u8]| panic!("unexpected write"))
                });
                assert!(result.is_err() && ack.is_empty());
            }
        }
    }
}
