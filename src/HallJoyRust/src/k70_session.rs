//! The host owns the USB handle, publication and route claim. All K70 proof,
//! calibration and complete-snapshot decisions are identical on both hosts.
use crate::corsair;
use std::io;

pub const USB: (u16, u16) = (0x1b1c, 0x2b14);
const FIRMWARE: u32 = 0x0036_0c01;
const CAPACITY: usize = 67;
type Samples = [u16; CAPACITY];
type Reply = [u8; 257];
pub const SNAPSHOT: u8 = 0xc7;
struct Layout {
    region: u32,
    keys: &'static [u16],
    curves: &'static [u16],
}
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/k70_catalog.rs"));

pub(super) fn run(
    mut query: impl FnMut(u8, u8) -> io::Result<Option<Reply>>,
    mut log: impl FnMut(&'static std::ffi::CStr, u32, u32),
    mut submit: impl FnMut(u32, &[u16], &Samples, &[f32; CAPACITY]) -> io::Result<()>,
) -> io::Result<()> {
    use io::ErrorKind::{InvalidData, Unsupported};
    let mut read = |id, sub| {
        let reply = query(id, sub)?;
        if reply.as_ref().is_some_and(|r| r[..4] != [0, 0, 2, 0]) {
            return Err(io::Error::new(InvalidData, "invalid K70 property reply"));
        }
        Ok(reply)
    };
    macro_rules! get {
        ($id:expr,$sub:expr) => {
            match read($id, $sub)? {
                Some(r) => r,
                None => return Ok(()),
            }
        };
    }
    let value = |r: Reply| u32::from_le_bytes(r[4..8].try_into().unwrap());
    let vid = value(get!(0x11, 0));
    let pid = value(get!(0x12, 0));
    log(c"identity", vid, pid);
    if (vid, pid) != (USB.0.into(), USB.1.into()) {
        return Err(io::Error::new(InvalidData, "unexpected K70 HID identity"));
    }
    let firmware = value(get!(0x13, 0));
    let region = value(get!(0x41, 0));
    log(c"firmware_region", firmware, region);
    let Some(layout) = LAYOUTS
        .iter()
        .find(|l| l.region == region && firmware == FIRMWARE)
    else {
        log(
            if firmware != FIRMWARE {
                c"firmware_rejected"
            } else {
                c"region_rejected"
            },
            firmware,
            region,
        );
        return Err(io::Error::new(
            Unsupported,
            "unreviewed K70 firmware or region",
        ));
    };
    let n = layout.keys.len();
    let mut calibration = |sub, reply: Reply| {
        let mut words = [0; CAPACITY];
        if !corsair::halljoy_corsair_k70_words(&reply, n, &mut words) {
            log(c"calibration_tail", sub, n as u32);
            return Err(io::Error::new(InvalidData, "invalid K70 calibration tail"));
        }
        Ok(words)
    };
    let rest = calibration(3, get!(0xc6, 3))?;
    let bottom = calibration(2, get!(0xc6, 2))?;
    let verify = calibration(3, get!(0xc6, 3))?;
    if rest != verify {
        log(c"calibration_changed", 0, 0);
        return Err(io::Error::new(
            InvalidData,
            "K70 calibration changed during proof",
        ));
    }
    let mut scale = [0; CAPACITY];
    let mut invalid = 0;
    let active = layout.keys.iter().enumerate().filter(|&(_, &key)| key != 0);
    for (i, _) in active.clone() {
        scale[i] = bottom[i].saturating_sub(rest[i]) / 500;
        invalid += u32::from(rest[i] == 0 || bottom[i] >= 0x4000 || scale[i] == 0);
    }
    log(c"calibration", invalid, (n - 2) as u32);
    if invalid != 0 {
        return Err(io::Error::new(
            InvalidData,
            "K70 calibration outside factory range",
        ));
    }
    let mut raw = [0; CAPACITY];
    let mut depths = [0.; CAPACITY];
    while let Some(reply) = read(SNAPSHOT, 0)? {
        if !corsair::halljoy_corsair_k70_words(&reply, n, &mut raw) {
            log(c"snapshot_tail", region, n as u32);
            return Err(io::Error::new(InvalidData, "invalid K70 snapshot tail"));
        }
        let (mut zero, mut high) = (0, 0);
        for (i, _) in active.clone() {
            zero += u32::from(raw[i] == 0);
            high += u32::from(raw[i] >= 0x4000);
            depths[i] = corsair::halljoy_corsair_depth(
                raw[i].saturating_sub(rest[i]),
                scale[i],
                1,
                &CURVES[usize::from(layout.curves[i])],
            );
        }
        if zero + high != 0 {
            log(c"snapshot_invalid", zero, high);
            return Err(io::Error::new(
                InvalidData,
                "K70 snapshot outside ADC range",
            ));
        }
        submit(region, layout.keys, &raw, &depths)?;
    }
    Ok(())
}

type Context = *mut std::ffi::c_void;
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_k70_run_v1(
    ctx: Context,
    read: extern "C" fn(Context, u8, u8, *mut u8) -> bool,
    log: extern "C" fn(*const std::ffi::c_char, u32, u32),
    submit: extern "C" fn(Context, u32, *const u16, *const f32, usize) -> bool,
) -> u8 {
    // All callbacks are synchronous. Buffers belong to this invocation.
    let mut rejected = false;
    let result = run(
        |id, sub| {
            let mut reply = [0; 257];
            Ok(read(ctx, id, sub, reply.as_mut_ptr()).then_some(reply))
        },
        |stage, a, b| {
            if stage == c"identity" && (a, b) != (USB.0.into(), USB.1.into()) {
                rejected = true;
            }
            log(stage.as_ptr(), a, b)
        },
        |region, keys, words, depths| {
            submit(ctx, region, words.as_ptr(), depths.as_ptr(), keys.len())
                .then_some(())
                .ok_or(io::ErrorKind::Unsupported.into())
        },
    );
    u8::from(rejected || result.is_err_and(|e| e.kind() == io::ErrorKind::Unsupported))
}
