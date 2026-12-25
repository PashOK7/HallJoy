use super::{KEY_COUNT, Model, Transport, drive_observed, model};
use crate::{
    keychron::Packet,
    qualification::{Receipt, Trace, ensure},
};
use std::io;

#[derive(Copy, Clone, PartialEq)]
enum Mode {
    K3,
    Wide,
    Unit,
    WrongPosition,
    NoRange,
    WrongVersion,
}

struct Wire {
    model: Model,
    case: Mode,
    group: usize,
    stopped: bool,
}
impl Transport for Wire {
    fn now_ms(&self) -> u64 {
        0
    }
    fn cancelled(&self) -> bool {
        self.stopped
    }
    fn digital_keys(&mut self, down: &mut [bool; KEY_COUNT]) {
        self.group += 1;
        if self.group > 4 {
            self.stopped = true;
        }
        down[4] = true;
        down[7] = true;
    }
    fn flush_read_queue(&mut self) -> bool {
        true
    }
    fn read(&mut self) -> Option<Packet> {
        None
    }
    fn exchange(&mut self, command: &Packet) -> Option<Packet> {
        let mut p = *command;
        match command[1] {
            1 => {
                p[2] = if matches!(self.case, Mode::K3 | Mode::WrongVersion) {
                    4
                } else {
                    5
                };
                p[4] = u8::from(self.case != Mode::Unit);
            }
            0x50 if self.case != Mode::NoRange => p[3..5].copy_from_slice(&3700u16.to_le_bytes()),
            0x10 | 0x50 => p[8] = if self.case == Mode::Unit { 3 } else { 0 },
            0x30 => {
                p[3..5].copy_from_slice(&command[2..4]);
                if self.case == Mode::WrongPosition {
                    p[4] ^= 1;
                }
                let n = usize::from(command[2]) * usize::from(self.model.columns)
                    + usize::from(command[3]);
                let max: u16 = match self.case {
                    Mode::K3 => 174,
                    Mode::Unit => 3350,
                    _ => 3700,
                };
                let raw = match (*self.model.hids.get(n)?, self.group) {
                    (4, 2) => {
                        if self.case == Mode::K3 {
                            5
                        } else {
                            1873
                        }
                    }
                    (7, 2 | 3) => max,
                    _ => 0,
                };
                if self.case == Mode::K3 {
                    p[6] = raw as u8;
                } else {
                    p[5..7].copy_from_slice(&raw.to_le_bytes());
                }
            }
            _ => return None,
        }
        Some(p)
    }
}
fn run(case: Mode, model: Model) -> io::Result<Trace> {
    let mut io = Wire {
        model,
        case,
        group: 0,
        stopped: false,
    };
    let mut trace = Trace::default();
    let mut stock = None;
    let mut values = vec![];
    let s = drive_observed(
        &mut io,
        model,
        |legacy| stock = Some(legacy),
        |v| {
            trace.frame(v)?;
            values.push([v[4], v[7]]);
            Ok(())
        },
    );
    let partial = match case {
        Mode::K3 => 5.0 / 174.0,
        Mode::Unit => 1873.0 / 3350.0,
        Mode::Wide => 1873.0 / 3700.0,
        _ => {
            ensure(
                s.is_err() && stock.is_none() && values.is_empty(),
                "invalid stock session was published",
            )?;
            return Ok(trace);
        }
    };
    s?;
    ensure(
        stock == Some(true)
            && trace.first_neutral
            && values.starts_with(&[[0.0, 0.0], [partial, 1.0], [0.0, 1.0], [0.0, 0.0]]),
        "stock travel verification",
    )?;
    Ok(trace)
}
pub(crate) fn qualify() -> io::Result<Receipt> {
    let mut r = Receipt::default();
    let mut names = std::collections::BTreeSet::new();
    let find = |pid| {
        model((0x3434, pid)).ok_or_else(|| io::Error::other("missing Keychron catalog entry"))
    };
    for (pid, name, index) in [
        (0xe30, "K3 HE", 3),
        (0x1010, "Q1 HE 8K", 3),
        (0x1030, "Q3 HE 8K", 3),
        (0x1050, "Q5 HE 8K", 1),
        (0x1060, "Q6 HE 8K", 1),
    ] {
        for i in 0..index {
            let m = find(pid + i)?;
            ensure(
                !m.far_only
                    && m.layout()
                        == format!("Keychron {name} {}", ["ANSI", "ISO", "JIS"][i as usize])
                    && m.hids.len() == m.rows as usize * m.columns as usize
                    && m.hids.contains(&4)
                    && m.hids.contains(&7)
                    && names.insert(m.layout()),
                "wrong stock geometry",
            )?;
        }
    }
    for (mode, pid) in [
        (Mode::K3, 0xe30),
        (Mode::Wide, 0x1060),
        (Mode::Unit, 0x1012),
    ] {
        r.sample(&run(mode, find(pid)?)?)?;
    }
    for mode in [Mode::WrongPosition, Mode::NoRange, Mode::WrongVersion] {
        r.refused(
            run(mode, find(0x1031)?)?.frames == 0,
            "unexpected Keychron input",
        )?;
    }
    r.record("layout_auto", 1);
    r.record("proof_to_subscribe", 1);
    r.record("identities", names.len());
    Ok(r)
}
#[test]
fn keychron_stock_qualification() {
    qualify().unwrap();
}

// A FAR frame is one query followed by all pages, including the final empty
// report on an exact multiple of 30. A broken final round must retire both
// held keys without exposing data from an incomplete matrix.
struct FarWire {
    rounds: std::collections::VecDeque<Vec<Packet>>,
    pending: std::collections::VecDeque<Packet>,
    queried_digital: bool,
    version: bool,
}
impl Transport for FarWire {
    fn now_ms(&self) -> u64 {
        0
    }
    fn cancelled(&self) -> bool {
        false
    }
    fn digital_keys(&mut self, _: &mut [bool; KEY_COUNT]) {
        self.queried_digital = true;
    }
    fn flush_read_queue(&mut self) -> bool {
        self.pending.is_empty()
    }
    fn read(&mut self) -> Option<Packet> {
        self.pending.pop_front()
    }
    fn exchange(&mut self, req: &Packet) -> Option<Packet> {
        if req[..2] == [0xa9, 1] {
            let mut answer = *req;
            answer[2] = 4;
            if self.version {
                answer[31] = 0x45;
            }
            return Some(answer);
        }
        if req[..2] != [0xa9, 0x31] {
            return None;
        }
        self.pending.extend(self.rounds.pop_front()?);
        self.read()
    }
}
pub(crate) fn far() -> io::Result<()> {
    ensure(super::MODELS.len() >= 41, "missing FAR model")?;
    for &m in super::MODELS {
        ensure(
            model(m.id).is_some_and(|entry| entry.layout() == m.layout())
                && !m.layout().is_empty()
                && m.hids.len() == usize::from(m.rows) * usize::from(m.columns)
                && m.hids.len() <= super::MAX_SLOTS
                && m.hids.contains(&4)
                && m.hids.contains(&7)
                && m.hids.iter().all(|&hid| usize::from(hid) < KEY_COUNT),
            "FAR model geometry or lookup",
        )?;
        let frame = |a, d| {
            let mut p = [0u8; 32];
            p[..2].copy_from_slice(&[0xa9, 0x31]);
            let mut pages = vec![p; m.hids.len() / 30 + 1];
            for (slot, key) in m.hids.iter().enumerate() {
                pages[slot / 30][2 + slot % 30] = match key {
                    4 => a,
                    7 => d,
                    0 => 235,
                    _ => 0,
                };
            }
            pages
        };
        let mut torn = frame(235, 0);
        torn.pop();
        let mut wire = FarWire {
            rounds: [
                frame(0, 0),
                frame(47, 235),
                frame(0, 235),
                frame(0, 0),
                frame(235, 47),
                torn.clone(),
            ]
            .into(),
            pending: Default::default(),
            queried_digital: false,
            version: true,
        };
        let mut route = vec![];
        let mut values = vec![];
        let outcome = drive_observed(
            &mut wire,
            m,
            |stock| route.push(stock),
            |v| {
                ensure(
                    v.iter()
                        .enumerate()
                        .all(|(i, &n)| i == 4 || i == 7 || n == 0.0),
                    "FAR matrix hole emitted a key",
                )?;
                values.push([v[4], v[7]]);
                Ok(())
            },
        );
        ensure(
            outcome.is_err_and(|e| e.kind() == io::ErrorKind::TimedOut)
                && route == [false]
                && !wire.queried_digital
                && wire.rounds.is_empty()
                && wire.pending.is_empty()
                && values
                    == [
                        [0.0, 0.0],
                        [0.2, 1.0],
                        [0.0, 1.0],
                        [0.0, 0.0],
                        [1.0, 0.2],
                        [0.0, 0.0],
                    ],
            "FAR chord, release or broken round",
        )?;
        wire.rounds.push_back(torn);
        let mut published = false;
        let failed = drive_observed(
            &mut wire,
            m,
            |stock| route.push(stock),
            |_| {
                published = true;
                Ok(())
            },
        );
        ensure(
            failed.is_err() && !published && route == [false],
            "partial first FAR frame acquired route",
        )?;
        if m.far_only {
            wire.version = false;
            let failed = drive_observed(
                &mut wire,
                m,
                |stock| route.push(stock),
                |_| {
                    published = true;
                    Ok(())
                },
            );
            ensure(
                failed.is_err_and(|e| e.kind() == io::ErrorKind::InvalidData)
                    && !published
                    && route == [false],
                "non-FAR firmware admitted on FAR-only model",
            )?;
        }
    }
    Ok(())
}
