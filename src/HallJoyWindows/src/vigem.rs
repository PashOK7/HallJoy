//! Windows driver boundary. The wire layout and interface GUID are from
//! ViGEmClient/include/ViGEm/km/BusShared.h (MIT), shipped with the project.
//! Only the isolated output child owns bus handles and target serials.
use crate::os::interfaces;
use std::sync::atomic::{AtomicU32, Ordering::Release};
use windows_sys::Win32::Foundation::ERROR_INVALID_PARAMETER;
use halljoy_mapping::windows_hid_io::Request;
use std::{fs,io,os::windows::fs::OpenOptionsExt,sync::Arc};
use windows_sys::{core::GUID,Win32::Storage::FileSystem::{FILE_FLAG_OVERLAPPED,FILE_SHARE_READ,FILE_SHARE_WRITE}};

const BUS: GUID=GUID::from_u128(0x96e42b22_f5e9_42f8_b043_ed0f932f014f);
const fn ioctl(offset:u32)->u32{
    // CTL_CODE(FILE_DEVICE_BUS_EXTENDER, 0x801 + offset, METHOD_BUFFERED, FILE_WRITE_DATA)
    (0x2a<<16)|(2<<14)|((0x801+offset)<<2)
}
const PLUG:u32=ioctl(0);
const UNPLUG:u32=ioctl(1);
const CHECK:u32=ioctl(2);
const READY:u32=ioctl(3);
const SUBMIT:u32=ioctl(0x201);

pub(in crate::platform) fn present()->bool{interfaces(&BUS).is_ok_and(|v|!v.is_empty())}

fn command<const N:usize>(serial:u32)->[u8;N]{
    let mut out=[0;N];
    out[..4].copy_from_slice(&(N as u32).to_le_bytes());
    out[4..8].copy_from_slice(&serial.to_le_bytes());
    out
}

pub(super) struct Target {
    request:Request,
    serial:u32,
}

// The child's last attach step is copied out before the failed session is
// dropped. Only fixed stage IDs cross IPC, never a path or a device serial.
pub(super) const ENUMERATE:u32 = 1;
const OPEN:u32 = 2;
const REQUEST:u32 = 3;
const VERSION:u32 = 4;
const CLAIM:u32 = 5;
const WAIT:u32 = 6;
const NEUTRAL:u32 = 7;
const LEGACY_NEUTRAL:u32 = 8;

pub(super) fn stage_name(stage:u32) -> &'static str {
    match stage {
        ENUMERATE => "enumerate", OPEN => "open", REQUEST => "request",
        VERSION => "check_version", CLAIM => "plug", WAIT => "wait_ready",
        NEUTRAL => "neutral", LEGACY_NEUTRAL => "neutral_after_ready_87",
        _ => "ipc",
    }
}

fn attach(stage:&AtomicU32, mut transfer:impl FnMut(u32,&[u8],u32)->io::Result<()>)
    -> io::Result<u32> {
    stage.store(VERSION, Release);
    transfer(CHECK, &command::<8>(1), 250)?;
    stage.store(CLAIM, Release);
    for serial in 1..=16 {
        let mut cmd=command::<16>(serial);
        // Xbox360Wired = 0, USB identity of the standard XUSB pad.
        cmd[12..].copy_from_slice(&[0x5e,0x04,0x8e,0x02]);
        match transfer(PLUG, &cmd, 350) {
            Err(e) if matches!(e.raw_os_error(),Some(87|183|80|170)) => continue,
            Err(e) => return Err(e),
            Ok(()) => {}
        }
        // ViGEmClient b66d02d, vigem_target_add: pre-1.17 drivers reject
        // WAIT_DEVICE_READY with ERROR_INVALID_PARAMETER. Accept this only
        // on our owned target and still require an actual neutral XUSB write.
        stage.store(WAIT, Release);
        let id = command::<8>(serial);
        let probe = match transfer(READY, &id, 2500) {
            Ok(()) => Ok(NEUTRAL),
            Err(e) if e.raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32) => Ok(LEGACY_NEUTRAL),
            Err(e) => Err(e),
        }.and_then(|step| {
            stage.store(step, Release);
            transfer(SUBMIT, &command::<20>(serial), 100)
        });
        if let Err(error) = probe {
            // PLUG granted ownership. Never remove another client's target
            // or replace the original failure with a cleanup error.
            let _ = transfer(UNPLUG, &id, 250);
            return Err(error);
        }
        return Ok(serial);
    }
    Err(io::ErrorKind::AddrInUse.into())
}

impl Target{
    pub(super) fn new(stage:&AtomicU32)->io::Result<Self>{
        stage.store(ENUMERATE, Release);
        let (path,_)=interfaces(&BUS)?.into_iter().next().ok_or(io::ErrorKind::NotFound)?;
        stage.store(OPEN, Release);
        let file=fs::OpenOptions::new().read(true).write(true)
            .share_mode(FILE_SHARE_READ|FILE_SHARE_WRITE).custom_flags(FILE_FLAG_OVERLAPPED).open(path)?;
        stage.store(REQUEST, Release);
        let mut request=Request::new(Arc::new(file),20)?;
        let serial = attach(stage, |code, data, ms| request.transfer(Some(code),data,false,ms).map(|_| ()))?;
        Ok(Self{request,serial})
    }

    pub(super) fn send(&mut self,frame:[u8;12])->io::Result<()>{
        let mut report=command::<20>(self.serial);
        report[8..].copy_from_slice(&frame);
        self.request.transfer(Some(SUBMIT),&report,false,100)?;
        Ok(())
    }
}
impl Drop for Target{
    fn drop(&mut self){
        let _=self.send([0;12]);
        let _=self.request.transfer(Some(UNPLUG),&command::<8>(self.serial),false,250);
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    #[ignore = "requires the installed bus and one free XUSB slot"]
    fn neutral_target_round_trip() -> io::Result<()> {
        assert!(present());
        let mut target=Target::new(&AtomicU32::new(0))?;
        target.send([0;12])?;
        drop(target);
        Ok(())
    }
    #[test]
    fn attach_requires_a_neutral_report_even_on_old_drivers() {
        for legacy in [false,true] {
            let stage = AtomicU32::new(0);
            let mut calls = Vec::new();
            let serial = attach(&stage, |code, data, _| {
                calls.push(code);
                if code == PLUG && calls.len() == 2 { return Err(io::Error::from_raw_os_error(87)); }
                if code == READY {
                    assert_eq!(data,command::<8>(2));
                    if legacy { return Err(io::Error::from_raw_os_error(87)); }
                }
                if code == SUBMIT { assert_eq!(data,command::<20>(2)); }
                Ok(())
            }).unwrap();
            assert_eq!(serial,2);
            assert_eq!(calls,[CHECK,PLUG,PLUG,READY,SUBMIT]);
            assert_eq!(stage.into_inner(),if legacy { LEGACY_NEUTRAL } else { NEUTRAL });
        }
    }

    #[test]
    fn attach_keeps_failures_and_only_unplugs_owned_targets() {
        for (fail,code,step,legacy) in [
            (CHECK,87,VERSION,false), (PLUG,5,CLAIM,false), (READY,5,WAIT,false),
            (READY,1460,WAIT,false), (SUBMIT,87,NEUTRAL,false), (SUBMIT,87,LEGACY_NEUTRAL,true)
        ] {
            let stage = AtomicU32::new(0);
            let mut calls = vec![];
            let error = attach(&stage, |op, data, _| {
                calls.push(op);
                if op == fail { return Err(io::Error::from_raw_os_error(code)); }
                if op == READY && legacy { return Err(io::Error::from_raw_os_error(87)); }
                if op == UNPLUG {
                    assert_eq!(data,command::<8>(1));
                    return Err(io::Error::from_raw_os_error(6));
                }
                Ok(())
            }).unwrap_err();
            assert_eq!(error.raw_os_error(),Some(code));
            assert_eq!(stage.into_inner(),step);
            assert_eq!(calls.iter().filter(|&&op| op==UNPLUG).count(),usize::from(matches!(fail,READY|SUBMIT)));
            assert_eq!(calls.contains(&SUBMIT), fail==SUBMIT);
        }
    }

    #[test]
    fn occupied_slots_never_receive_reports_or_unplug() {
        let stage = AtomicU32::new(0);
        let mut count=0;
        let error=attach(&stage,|op,_,_| match op {
            CHECK => Ok(()),
            PLUG => { count+=1; Err(io::Error::from_raw_os_error(87)) }
            _ => panic!("no owned target")
        }).unwrap_err();
        assert_eq!(error.kind(),io::ErrorKind::AddrInUse);
        assert_eq!(count,16);
        assert_eq!(stage_name(stage.into_inner()),"plug");
    }

    #[test]
    fn documented_control_codes_and_header_sizes(){
        assert_eq!(CHECK,0x2aa00c);
        assert_eq!(PLUG,0x2aa004);
        assert_eq!(SUBMIT,0x2aa808);
        assert_eq!(command::<8>(1),[8,0,0,0,1,0,0,0]);
        assert_eq!(&command::<20>(2)[..8],&[20,0,0,0,2,0,0,0]);
    }
}
