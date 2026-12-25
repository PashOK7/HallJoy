use std::{io, time::Duration};

use super::{Output, Publisher, Transport, depth_frame, error};
use crate::{
    Depths,
    steelseries::{legacy, session},
};

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/apex_factory.rs"));

pub const VENDOR: u16 = 0x1038;
pub const COLLECTION: u32 = 0xffc0_0001;
pub const PAYLOAD: usize = 64;
const SLOTS: usize = 70;
const FRAME_TIMEOUT: Duration = Duration::from_millis(100);
const CALIBRATION_INTERVAL: Duration = Duration::from_secs(2);

type Report = [u8; PAYLOAD + 1];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Model {
    Legacy,
    TklGen3,
    MiniUsb,
    MiniRadio,
}

impl Model {
    pub fn from_usb(id:(u16,u16))->Option<Self>{
        if id.0==VENDOR{Self::from_product(id.1)}else{None}
    }
    pub fn from_product(product: u16) -> Option<Self> {
        match product {
            0x1610 | 0x1614 | 0x1640 => Some(Self::Legacy),
            0x1642 => Some(Self::TklGen3),
            0x1626 => Some(Self::MiniUsb),
            0x1624 => Some(Self::MiniRadio),
            _ => None,
        }
    }

    pub fn feature_payload(self) -> usize {
        match self {
            Self::Legacy => 642,
            Self::TklGen3 => 644,
            Self::MiniUsb | Self::MiniRadio => 641,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Legacy => "SteelSeries Apex Pro",
            Self::TklGen3 => "SteelSeries Apex Pro TKL Gen 3",
            Self::MiniUsb => "SteelSeries Apex Pro Mini Wireless (USB)",
            Self::MiniRadio => "SteelSeries Apex Pro Mini Wireless (receiver)",
        }
    }

    pub fn drive(
        self,
        io: &mut impl Transport,
        submit: impl FnMut(&Depths) -> io::Result<()>,
    ) -> io::Result<()> {
        if io.cancelled() {
            return Ok(());
        }
        let mut publisher = Publisher::new(submit);
        io.discard_pending()?;
        let port = &mut Adapter {
            io,
            publisher: &mut publisher,
            model: self,
            first: true,
            aliases: None,
            physical: false,
        };
        let result = match self {
            Self::Legacy => legacy::run(port, &FACTORY),
            Self::TklGen3 => session::run(port, 0x1642, CALIBRATION_INTERVAL),
            Self::MiniUsb => session::run(port, 0x1626, CALIBRATION_INTERVAL),
            Self::MiniRadio => session::run(port, 0x1624, CALIBRATION_INTERVAL),
        };
        result.and(publisher.clear())
    }
}

fn exchange(io: &mut impl Transport, command: Report) -> io::Result<Option<Report>> {
    exchange_filtered(io, command, FRAME_TIMEOUT, |_| false)
}

fn exchange_filtered(
    io: &mut impl Transport,
    command: Report,
    timeout: Duration,
    late: impl Fn(&Report) -> bool,
) -> io::Result<Option<Report>> {
    if io.cancelled() {
        return Ok(None);
    }
    let deadline = io.now() + timeout;
    io.write(&command[1..], Output::Interrupt)?;
    let mut reply = [0; PAYLOAD + 1];
    for index in 0..2 {
        let length = io.read(&mut reply[1..], deadline)?;
        if io.cancelled() {
            return Ok(None);
        }
        match length {
            Some(PAYLOAD) if index == 0 && late(&reply) => continue,
            Some(PAYLOAD) => return Ok(Some(reply)),
            Some(_) => return Err(error(io::ErrorKind::InvalidData, "short Apex HID reply")),
            None => break,
        }
    }
    Err(error(io::ErrorKind::TimedOut, "Apex HID reply timed out"))
}

struct Adapter<'a, T, F> {
    io: &'a mut T,
    publisher: &'a mut Publisher<F>,
    model: Model,
    first: bool,
    aliases: Option<[session::Mapping; SLOTS]>,
    physical: bool,
}
impl<T: Transport, F: FnMut(&Depths) -> io::Result<()>> legacy::Port for Adapter<'_, T, F> {
    fn exchange(&mut self, command: Report) -> io::Result<Option<Report>> {
        exchange(self.io, command)
    }
    fn now(&self) -> Duration {
        self.io.now()
    }
    fn wait(&self, delay: Duration) {
        self.io.wait(delay)
    }
    fn publish(&mut self, keys: &[u16; SLOTS], values: &[f32; SLOTS]) -> io::Result<bool> {
        if self.io.cancelled() {
            return Ok(false);
        }
        let inputs = keys
            .iter()
            .copied()
            .zip(values.iter().copied())
            .filter(|&(key, _)| key != 0 && key != 240);
        self.publisher.update(depth_frame(inputs))?;
        Ok(true)
    }
}
impl<T: Transport, F: FnMut(&Depths) -> io::Result<()>> session::Port for Adapter<'_, T, F> {
    fn exchange(
        &mut self,
        cmd: Report,
        timeout: Duration,
        filter: session::Filter,
    ) -> io::Result<Option<Report>> {
        exchange_filtered(self.io, cmd, timeout, |p| filter.late(p))
    }
    fn now(&self) -> Duration {
        self.io.now()
    }
    fn wait(&self, delay: Duration) {
        self.io.wait(delay)
    }
    fn cancelled(&self) -> bool {
        self.io.cancelled()
    }
    fn publish(&mut self, frame: session::Frame<'_>) -> io::Result<bool> {
        if self.io.cancelled() {
            return Ok(false);
        }
        if self.first || frame.aliases != self.aliases.as_ref() {
            let product = match (self.model, frame.layout) {
                (Model::TklGen3, 0) => "APEXPROTKLGEN3-1038-1642-ANSI",
                (Model::TklGen3, 1) => "APEXPROTKLGEN3-1038-1642-ISO",
                (Model::TklGen3, 2) => "APEXPROTKLGEN3-1038-1642-JIS",
                (Model::MiniUsb | Model::MiniRadio, 0) => "APEXPROMINIWIRELESS-1038-1626-ANSI",
                _ => "",
            };
            if let Some(preset) = crate::verified_layout::find("steelseries-apex", product) {
                let mut pairs = [(0, 0); SLOTS];
                let mut n = 0;
                for (i, &key) in frame.keys.iter().enumerate() {
                    if key != 0 {
                        pairs[n] = (key, frame.aliases.map_or(key, |map| map[i].assigned));
                        n += 1;
                    }
                }
                self.physical = self.io.stage_layout(preset, &pairs[..n]);
                // A rebind changes the host output even if the key hasn't moved.
                self.publisher.previous = None;
            }
            self.aliases = frame.aliases.copied();
            self.first = false;
        }
        let values = frame.depths();
        let inputs = frame
            .keys
            .iter()
            .enumerate()
            .flat_map(|(i, &key)| {
                let alias = if self.physical { 0 } else { frame.aliases.map_or(0, |map| map[i].assigned) };
                [(key, values[i]), (alias, values[i])]
            })
            .filter(|&(key, _)| key != 0);
        self.publisher.update(depth_frame(inputs))?;
        Ok(true)
    }
}
