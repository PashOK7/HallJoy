//! Read-only Apex TKL Gen 3 and Mini transactions. No OS handles cross into the decoders.
use super::{PHYSICAL, Range, Report, ResultCode, SLOTS, halljoy_apex_ranges};
use std::{
    ffi::{CStr, c_char, c_void},
    io,
    time::Duration,
};

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/apex_factory.rs"));
#[path = "steelseries_gen3_hid.rs"]
mod gen3;
#[path = "steelseries_mini_hid.rs"]
mod mini;
const FRAME_TIMEOUT: Duration = Duration::from_millis(100);
fn error(kind: io::ErrorKind, message: &'static str) -> io::Error {
    io::Error::new(kind, message)
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Mapping {
    pub assigned: u16,
    pub kind: u8,
}
pub(crate) struct Frame<'a> {
    pub keys: &'a [u16],
    pub aliases: Option<&'a [Mapping; SLOTS]>,
    pub ranges: &'a [Range; SLOTS],
    pub samples: &'a [u16; SLOTS],
    pub layout: u8,
}
impl Frame<'_> {
    pub fn depths(&self) -> [f32; SLOTS] {
        std::array::from_fn(|i| self.ranges[i].normalize(self.samples[i]))
    }
}
#[derive(Clone, Copy)]
#[repr(u32)]
pub(crate) enum Filter {
    None,
    Metadata,
    Layout,
}
impl Filter {
    pub(crate) fn late(self, p: &Report) -> bool {
        match self {
            Self::None => false,
            Self::Metadata => matches!(p[1], 0xf5 | 0xb6),
            Self::Layout => p[1] != 0xb1,
        }
    }
}
pub(crate) trait Port {
    fn exchange(
        &mut self,
        cmd: Report,
        timeout: Duration,
        filter: Filter,
    ) -> io::Result<Option<Report>>;
    fn cancelled(&self) -> bool;
    fn now(&self) -> Duration;
    fn wait(&self, delay: Duration);
    fn event(&self, _name: &'static CStr, _value: u64, _detail: u64) {}
    fn publish(&mut self, frame: Frame<'_>) -> io::Result<bool>;
}
pub(crate) fn run(port: &mut impl Port, product: u16, refresh: Duration) -> io::Result<()> {
    match product {
        0x1642 => gen3::poll(port, refresh),
        0x1624 | 0x1626 => mini::poll(port, product == 0x1624),
        _ => Err(io::ErrorKind::Unsupported.into()),
    }
}

type Context = *mut c_void;
#[repr(C)]
struct Host {
    ctx: Context,
    exchange: extern "C" fn(Context, *const u8, *mut u8, u32) -> i32,
    clock: extern "C" fn(Context) -> u64,
    stopped: extern "C" fn() -> bool,
    wait: extern "C" fn(u32),
    event: extern "C" fn(*const c_char, u64, u64),
    publish: extern "C" fn(
        Context,
        u8,
        *const u16,
        *const Mapping,
        *const Range,
        *const u16,
        *const f32,
    ) -> bool,
}
impl Port for Host {
    fn exchange(&mut self, cmd: Report, _: Duration, filter: Filter) -> io::Result<Option<Report>> {
        if self.cancelled() {
            return Ok(None);
        }
        let mut rx = [0; 65];
        let code = (self.exchange)(self.ctx, cmd.as_ptr(), rx.as_mut_ptr(), filter as u32);
        if self.cancelled() {
            return Ok(None);
        }
        match code {
            0 => Ok(Some(rx)),
            1 => Err(io::ErrorKind::TimedOut.into()),
            2 => Err(io::ErrorKind::InvalidData.into()),
            _ => Err(io::ErrorKind::BrokenPipe.into()),
        }
    }
    fn now(&self) -> Duration {
        Duration::from_millis((self.clock)(self.ctx))
    }
    fn cancelled(&self) -> bool {
        (self.stopped)()
    }
    fn wait(&self, delay: Duration) {
        (self.wait)(delay.as_millis() as u32)
    }
    fn event(&self, name: &'static CStr, value: u64, detail: u64) {
        (self.event)(name.as_ptr(), value, detail)
    }
    fn publish(&mut self, frame: Frame<'_>) -> io::Result<bool> {
        let values = frame.depths();
        Ok(!self.cancelled()
            && (self.publish)(
                self.ctx,
                frame.layout,
                frame.keys.as_ptr(),
                frame.aliases.map_or(std::ptr::null(), |a| a.as_ptr()),
                frame.ranges.as_ptr(),
                frame.samples.as_ptr(),
                values.as_ptr(),
            ))
    }
}
#[unsafe(no_mangle)]
extern "C" fn halljoy_apex_run_v1(host: &mut Host, product: u16, refresh_ms: u32) -> u32 {
    match run(host, product, Duration::from_millis(refresh_ms.into())) {
        Ok(()) => 0,
        Err(e) if product == 0x1624 && e.kind() == io::ErrorKind::TimedOut => 2,
        Err(_) => 1,
    }
}
#[unsafe(no_mangle)]
extern "C" fn halljoy_apex_late_v1(filter: u32, report: &Report) -> bool {
    match filter {
        1 => Filter::Metadata,
        2 => Filter::Layout,
        _ => Filter::None,
    }
    .late(report)
}
