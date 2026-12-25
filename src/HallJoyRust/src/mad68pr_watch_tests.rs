use super::*;
use crate::KEY_COUNT;
use std::collections::VecDeque;

const W: usize = 0x1a;
const A: usize = 4;
const Q: usize = 0x14;
const fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}
fn slot(hid: usize) -> usize {
    DESCRIPTORS
        .iter()
        .position(|&(_, h)| usize::from(h) == hid)
        .unwrap()
}
fn sample(hid: usize, depth: u16) -> Packet {
    let descriptor = DESCRIPTORS[slot(hid)].0;
    let mut packet = [0; 64];
    packet[0] = 0xa0;
    packet[1..4].copy_from_slice(&descriptor);
    packet[4..6].copy_from_slice(&depth.to_be_bytes());
    packet[14..16].copy_from_slice(&400u16.to_be_bytes());
    packet
}
fn scan() -> Matrix {
    let mut state = Matrix::new(Duration::ZERO);
    for &(d, _) in &DESCRIPTORS {
        let mut packet = sample(W, 0);
        packet[1..4].copy_from_slice(&d);
        assert!(state.observe(&packet, ms(100)));
    }
    assert!(state.ready());
    assert_eq!(state.coverage, 68);
    state
}

#[test]
fn mad68pr_per_key_gate_respects_leading_values_and_post_edge_proof() {
    let mut s = scan();
    s.observe(&sample(A, 1337), ms(4600));
    s.observe(&sample(W, 897), ms(4600));
    s.transition(slot(W), true, ms(4850));
    assert_eq!(s.depths().unwrap()[W], 897.0 / 1600.0);
    assert!(!s.full);
    // A conflicting recent sample must not mask a release.
    s.transition(slot(W), false, ms(4851));
    let frame = s.depths().unwrap();
    assert_eq!(frame[W], 0.0);
    assert_eq!(frame[A], 1337.0 / 1600.0);
    assert!(!s.observe(&sample(W, 1601), ms(4852)));
    let mut invalid = sample(W, 480);
    invalid[1..4].fill(0xff);
    assert!(!s.observe(&invalid, ms(4853)));
    s.observe(&sample(Q, 600), ms(4854));
    assert_eq!(s.depths().unwrap()[W], 0.0);
    assert_eq!(s.depths().unwrap()[Q], 0.0);
    // A fresh A0 is authoritative even when still above the threshold.
    s.observe(&sample(W, 884), ms(4855));
    assert!(s.full);
    assert_eq!(s.depths().unwrap()[Q], 600.0 / 1600.0);
    assert_eq!(s.depths().unwrap()[W], 884.0 / 1600.0);
    s.transition(slot(W), true, ms(5106));
    assert_eq!(s.depths().unwrap()[W], 0.0);
    s.observe(&sample(W, 884), ms(5107));
    assert_eq!(s.depths().unwrap()[W], 884.0 / 1600.0);
    s.transition(slot(Q), false, ms(6000));
    assert!(!s.expire(ms(12000)));
    assert!(s.full);
    assert_eq!(s.depths().unwrap()[Q], 0.0);
    assert_eq!(s.depths().unwrap()[W], 884.0 / 1600.0);
}

#[test]
fn mad68pr_silent_hold_and_live_scanner_starvation_do_not_request_recovery() {
    let mut s = scan();
    s.observe(&sample(W, 800), ms(50_000));
    assert!(!s.expire(ms(70_000)));
    assert_eq!(s.depths().unwrap()[W], 0.5);
    s.transition(slot(W), false, ms(70_001));
    s.observe(&sample(A, 750), ms(70_970));
    assert!(!s.expire(ms(71_001)));
    assert!(!s.expire(ms(72_990)));
    assert_ne!(s.pending, 0);
    assert!(!s.expire(ms(73_001)));
    assert_eq!(s.pending, 0);
    assert_eq!(s.depths().unwrap()[W], 0.0);
    s.observe(&sample(W, 20), ms(73_500));
    assert_eq!(s.depths().unwrap()[W], 20.0 / 1600.0);
    s.transition(slot(W), true, ms(80_000));
    assert!(!s.expire(ms(80_999)));
    assert!(s.expire(ms(81_000)));
    assert!(!s.expire(ms(81_100)));
}

#[test]
fn mad68pr_one_bit_and_a_stale_sample_cannot_promote_the_matrix() {
    let mut s = scan();
    s.transition(slot(W), true, ms(4450));
    s.observe(&sample(W, 600), ms(4600));
    assert!(!s.full);
    s.transition(slot(W), false, ms(4900));
    s.observe(&sample(W, 599), ms(4901));
    assert!(!s.full);
    s.transition(slot(A), true, ms(5000));
    assert_eq!(s.depths().unwrap()[A], 0.0);
    s.observe(&sample(A, 9), ms(5001));
    assert!(s.full);
    assert_eq!(s.depths().unwrap()[A], 9.0 / 1600.0);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Response {
    Normal,
    Reject,
    Lost(u8),
    Disconnect,
    Cancel,
    RejectRestore,
    Late,
}

struct Session {
    at: Duration,
    end: Duration,
    replies: VecDeque<Packet>,
    stream: VecDeque<(Duration, Packet)>,
    keys: Vec<(Duration, Duration, usize)>,
    access_until: Duration,
    sent: Vec<(u8, Duration)>,
    response: Response,
    guard_blocked: bool,
    protected: bool,
    stopped: bool,
}
impl Session {
    fn new(end: u64) -> Self {
        Self {
            at: Duration::ZERO,
            end: ms(end),
            replies: VecDeque::new(),
            stream: VecDeque::new(),
            keys: vec![],
            access_until: Duration::MAX,
            sent: vec![],
            response: Response::Normal,
            guard_blocked:false,
            protected:false,
            stopped: false,
        }
    }
    fn sweep(&mut self, start: u64) {
        for (i, &(descriptor, _)) in DESCRIPTORS.iter().enumerate() {
            let mut packet = sample(W, 0);
            packet[1..4].copy_from_slice(&descriptor);
            self.stream.push_back((ms(start + i as u64), packet));
        }
    }
    fn opcodes(&self) -> Vec<u8> {
        self.sent.iter().map(|x| x.0).collect()
    }
    fn held(&self) -> impl Iterator<Item = usize> + '_ {
        self.keys
            .iter()
            .filter(|(start, end, _)| *start <= self.at && self.at < *end)
            .map(|k| k.2)
    }
    fn next_packet(&mut self, output: &mut [u8], deadline: Duration) -> io::Result<Option<usize>> {
        if let Some(packet) = self.replies.pop_front() {
            output.copy_from_slice(&packet);
            return Ok(Some(64));
        }
        let bound = if self.at >= self.end {
            deadline
        } else {
            deadline.min(self.end)
        };
        if self.stream.front().is_some_and(|p| p.0 <= bound) {
            let (at, packet) = self.stream.pop_front().unwrap();
            self.at = self.at.max(at);
            output.copy_from_slice(&packet);
            return Ok(Some(64));
        }
        self.at = bound;
        Ok(None)
    }
}

impl Transport for Session {
    fn restore_pending(&mut self,active:bool)->io::Result<()>{
        if self.guard_blocked && active {return Err(io::ErrorKind::BrokenPipe.into());}
        self.protected=active;
        Ok(())
    }

    fn now(&self) -> Duration {
        self.at
    }
    fn cancelled(&self) -> bool {
        self.stopped || self.at >= self.end
    }
    fn keyboard_state(&mut self, down: &mut [bool; KEY_COUNT]) -> io::Result<()> {
        if self.at >= self.access_until {
            return Err(io::ErrorKind::NotConnected.into());
        }
        for key in self.held() {
            down[key] = true;
        }
        Ok(())
    }
    fn keyboard_released(&self) -> io::Result<bool> {
        if self.at >= self.access_until {
            return Err(io::ErrorKind::NotConnected.into());
        }
        Ok(self.held().next().is_none())
    }
    fn write(&mut self, payload: &[u8], output: Output) -> io::Result<()> {
        assert!(output == Output::Interrupt);
        assert_eq!(payload.len(), 64);
        assert_eq!(payload[0], 0x55);
        assert!(payload[2..].iter().all(|&b| b == 0));
        let op = payload[1];
        assert!(matches!(op, 0xa8 | 0xa9));
        self.sent.push((op, self.at));
        let mut packet = [0; 64];
        packet[0] = 0xaa;
        packet[1] = op;
        if op == 0xa8 {
            assert!(self.protected);
            assert!(self.keyboard_released()?);
            match self.response {
                Response::Normal | Response::RejectRestore => {}
                Response::Cancel => {
                    self.stopped = true;
                    return Ok(());
                }
                Response::Disconnect => return Err(io::ErrorKind::BrokenPipe.into()),
                Response::Reject | Response::Lost(_) | Response::Late => {
                    if self.response == Response::Late {
                        return Ok(());
                    }
                    let count = if let Response::Lost(n) = self.response {
                        n
                    } else {
                        12
                    };
                    for &(descriptor, _) in &DESCRIPTORS[..count as usize] {
                        let mut p = sample(W, 0);
                        p[1..4].copy_from_slice(&descriptor);
                        self.replies.push_back(p);
                    }
                    if matches!(self.response, Response::Lost(_)) {
                        return Ok(());
                    }
                    packet[0] = 0xab;
                }
            }
        } else if self.sent.len() == 3 {
            if self.response == Response::RejectRestore {
                packet[0] = 0xab;
            }
            if self.response == Response::Late {
                for &(descriptor, _) in &DESCRIPTORS[..12] {
                    let mut p = sample(W, 0);
                    p[1..4].copy_from_slice(&descriptor);
                    self.replies.push_back(p);
                }
            }
        }
        self.replies.push_back(packet);
        Ok(())
    }
    fn read(&mut self, b: &mut [u8], deadline: Duration) -> io::Result<Option<usize>> {
        if self.stopped {
            return Err(io::ErrorKind::Interrupted.into());
        }
        self.next_packet(b, deadline)
    }
    fn read_cleanup(&mut self, b: &mut [u8], deadline: Duration) -> io::Result<Option<usize>> {
        self.next_packet(b, deadline)
    }
    fn wait(&self, _: Duration) {
        panic!("must remain responsive to A0 while waiting")
    }
    fn require_idle(&mut self) -> io::Result<()> {
        unreachable!()
    }
    fn discard_pending(&mut self) -> io::Result<()> {
        unreachable!()
    }
}

#[test]
fn mad68pr_activation_restores_typing_after_errors_cancellation_and_nack() {
    for (response, expected) in [
        (Response::Normal, None),
        (Response::Lost(12), None),
        (Response::Lost(11), Some(io::ErrorKind::TimedOut)),
        (Response::Late, Some(io::ErrorKind::TimedOut)),
        (Response::Reject, Some(io::ErrorKind::InvalidData)),
        (Response::RejectRestore, Some(io::ErrorKind::InvalidData)),
        (Response::Disconnect, Some(io::ErrorKind::BrokenPipe)),
        (Response::Cancel, Some(io::ErrorKind::Interrupted)),
    ] {
        let mut io = Session::new(3050);
        io.response = response;
        let result = drive(&mut io, REVIEWED, |_| Ok(()));
        assert_eq!(result.err().map(|e| e.kind()), expected);
        assert_eq!(io.opcodes(), [0xa9, 0xa8, 0xa9, 0xa9]);
        assert!(io.sent[1].1 >= ms(1900));
        assert!(!io.protected);
    }
}

#[test]
fn mad68pr_no_control_for_held_unreviewed_or_unreadable_keyboard() {
    for (rev, access, hold) in [
        (0x103, 12000, 0),
        (REVIEWED, 0, 0),
        (REVIEWED, 1700, 0),
        (REVIEWED, 12000, 6700),
    ] {
        let mut io = Session::new(6400);
        io.access_until = ms(access);
        io.keys.push((ms(0), ms(hold), Q));
        drive(&mut io, rev, |_| Ok(())).unwrap();
        assert!(io.sent.is_empty());
    }
}

#[test]
fn mad68pr_production_stream_recovers_only_a_dead_wasd_session_after_release() {
    let mut io = Session::new(14100);
    io.sweep(0);
    io.sweep(200);
    io.sweep(400);
    io.stream.push_back((ms(4600), sample(W, 800)));
    io.stream.push_back((ms(4601), sample(A, 1600)));
    io.stream.push_back((ms(4602), sample(Q, 881)));
    io.keys
        .extend([(ms(4610), ms(8400), W), (ms(8300), ms(10500), Q)]);
    io.sweep(11_500);
    io.stream.push_back((ms(12500), sample(W, 742)));
    let mut frames = vec![];
    drive(&mut io, REVIEWED, |f| {
        frames.push([f[W], f[A], f[Q]]);
        Ok(())
    })
    .unwrap();
    assert!(frames.contains(&[0.5, 1.0, 881.0 / 1600.0]));
    assert!(frames.contains(&[0.0, 1.0, 0.0]));
    assert!(frames.contains(&[742.0 / 1600.0, 0.0, 0.0]));
    assert_eq!(frames.last(), Some(&[0.0; 3]));
    assert_eq!(io.opcodes(), [0xa9, 0xa8, 0xa9, 0xa9]);
    assert!(io.sent[1].1 >= ms(11000));
}

#[test]
fn mad68pr_fresh_packet_or_lost_evdev_cancels_pending_recovery() {
    for lost in [false, true] {
        let mut io = Session::new(12500);
        io.sweep(0);
        io.stream.push_back((ms(1600), sample(W, 800)));
        io.keys.push((ms(1610), ms(6900), W));
        if lost {
            io.access_until = ms(8100);
        } else {
            io.stream.push_back((ms(8100), sample(W, 0)));
        }
        let mut frames = vec![];
        drive(&mut io, REVIEWED, |f| {
            frames.push(f[W]);
            Ok(())
        })
        .unwrap();
        assert_eq!(frames, [0.0, 0.5, 0.0]);
        assert!(io.sent.is_empty());
    }
}

#[test]
fn mad68pr_recovery_is_bounded_even_across_a_rolling_minute() {
    let mut io = Session::new(100_000);
    let mut recovery = Recovery::default();
    for at in [0, 40000] {
        io.at = ms(at);
        recovery.schedule(io.at);
        assert!(!recovery.permitted(&io));
        io.at += ms(500);
        assert!(recovery.permitted(&io));
        recovery.record(io.at);
    }
    recovery.schedule(ms(60499));
    io.at = ms(61000);
    assert!(!recovery.permitted(&io));
    recovery.schedule(io.at);
    assert!(!recovery.permitted(&io));
    io.at += ms(500);
    assert!(recovery.permitted(&io));
}

#[test]
fn mad68pr_cannot_suppress_typing_if_recovery_process_was_lost(){
    let mut device=Session::new(3050);
    device.guard_blocked=true;
    let err=drive(&mut device,REVIEWED,|_|Ok(())).unwrap_err();
    assert_eq!(err.kind(),io::ErrorKind::BrokenPipe);
    assert!(!device.opcodes().contains(&0xa8));
    assert!(!device.protected);
}
