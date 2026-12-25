//! Bounded transport between the IOKit run loop and a keyboard session.
//! The callback copies one report into preallocated storage and never waits
//! for a consumer. A lost report invalidates that session instead of replaying
//! older key depths or fabricating a zero frame.
use std::{
    io,
    sync::{Condvar, Mutex},
    time::Duration,
};

const N: usize = 128;
struct Ring {
    bytes: Box<[u8]>,
    stride: usize,
    lengths: [u16; N],
    next: usize,
    used: usize,
    failure: Option<io::ErrorKind>,
}

pub(super) struct Input {
    ring: Mutex<Ring>,
    notify: Condvar,
}

impl Input {
    pub(super) fn new(stride: usize) -> Self {
        assert!((1..=16_384).contains(&stride));
        Self {
            ring: Mutex::new(Ring {
                bytes: vec![0; stride * N].into_boxed_slice(),
                stride,
                lengths: [0; N],
                next: 0,
                used: 0,
                failure: None,
            }),
            notify: Condvar::new(),
        }
    }

    pub(super) fn push(&self, id: u32, report: &[u8]) {
        let mut r = self.ring.lock().unwrap_or_else(|e| e.into_inner());
        if r.failure.is_some() {
            return;
        }
        if report.is_empty() || report.len() > r.stride || (id != 0 && id != u32::from(report[0])) {
            r.failure = Some(io::ErrorKind::InvalidData);
        } else if r.used == N {
            r.failure = Some(io::ErrorKind::ConnectionAborted);
        } else {
            let at = (r.next + r.used) % N;
            let index = at * r.stride;
            r.bytes[index..index + report.len()].copy_from_slice(report);
            r.lengths[at] = report.len() as u16;
            r.used += 1;
        }
        drop(r);
        self.notify.notify_one();
    }

    pub(super) fn close(&self) {
        let mut ring = self.ring.lock().unwrap_or_else(|e| e.into_inner());
        ring.failure.get_or_insert(io::ErrorKind::NotConnected);
        drop(ring);
        self.notify.notify_all();
    }

    pub(super) fn wait(&self, timeout_ms: i32) -> io::Result<bool> {
        let ring = self.ring.lock().unwrap_or_else(|e| e.into_inner());
        let ring = if timeout_ms > 0 && ring.used == 0 && ring.failure.is_none() {
            self.notify
                .wait_timeout_while(ring, Duration::from_millis(timeout_ms as u64), |r| {
                    r.used == 0 && r.failure.is_none()
                })
                .unwrap_or_else(|e| e.into_inner())
                .0
        } else {
            ring
        };
        if let Some(reason) = ring.failure {
            return Err(reason.into());
        }
        Ok(ring.used != 0)
    }

    pub(super) fn pop(&self, dst: &mut [u8]) -> io::Result<usize> {
        let mut r = self.ring.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(reason) = r.failure {
            return Err(reason.into());
        }
        if r.used == 0 {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let count = usize::from(r.lengths[r.next]).min(dst.len());
        let start = r.next * r.stride;
        dst[..count].copy_from_slice(&r.bytes[start..start + count]);
        r.next = (r.next + 1) % N;
        r.used -= 1;
        Ok(count)
    }
}

/// Keep report IDs on numbered transfers. macOS expects no artificial
/// leading zero on USB reports without a report ID.
pub(super) fn payload(wire: &[u8]) -> io::Result<(isize, usize)> {
    let Some(&id) = wire.first() else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    let start = usize::from(id == 0);
    if wire.len() <= start {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok((isize::from(id), start))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn report_number_is_applied_just_once() {
        assert_eq!(payload(&[0, 0x7e, 21]).unwrap(), (0, 1));
        assert_eq!(payload(&[0x09, 0x7e]).unwrap(), (9, 0));
        assert!(payload(&[0]).is_err());
        assert!(payload(&[]).is_err());
        let q = Input::new(65);
        let mut b = [0; 65];
        q.push(0, &[0, 2, 3]);
        assert_eq!(q.pop(&mut b).unwrap(), 3);
        assert_eq!(&b[..3], &[0, 2, 3]);
        q.push(5, &[5, 3]);
        assert_eq!(q.pop(&mut b).unwrap(), 2);
        assert_eq!(&b[..2], &[5, 3]);
        q.push(5, &[6]);
        assert_eq!(q.wait(0).unwrap_err().kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn wraps_without_allocation_or_coalescing_and_rejects_lost_input() {
        let q = Input::new(3);
        let mut b = [0; 3];
        for i in 0..(5 * N) {
            q.push(0, &[i as u8; 3]);
            assert!(q.wait(0).unwrap());
            assert_eq!(q.pop(&mut b).unwrap(), 3);
            assert_eq!(b, [i as u8; 3]);
        }
        assert!(!q.wait(0).unwrap());
        for _ in 0..N + 1 {
            q.push(0, &[2]);
        }
        assert_eq!(
            q.pop(&mut b).unwrap_err().kind(),
            io::ErrorKind::ConnectionAborted
        );
        let q = Input::new(2);
        q.push(0, &[1, 2, 3]);
        assert_eq!(
            q.pop(&mut b).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn timeout_is_idle_and_close_invalidates_buffered_keys() {
        let q = Input::new(65);
        let mut b = [0; 64];
        assert!(!q.wait(2).unwrap());
        assert_eq!(q.pop(&mut b).unwrap_err().kind(), io::ErrorKind::WouldBlock);
        q.push(4, &[4, 5]);
        q.close();
        assert_eq!(q.wait(5).unwrap_err().kind(), io::ErrorKind::NotConnected);
        assert_eq!(
            q.pop(&mut b).unwrap_err().kind(),
            io::ErrorKind::NotConnected
        );
    }
}
