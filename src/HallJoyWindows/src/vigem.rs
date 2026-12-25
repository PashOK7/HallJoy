//! Windows driver boundary. The wire layout and interface GUID are from
//! ViGEmClient/include/ViGEm/km/BusShared.h (MIT), shipped with the project.
//! Only the isolated output child owns bus handles and target serials.
use crate::os::interfaces;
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

impl Target{
    pub(super) fn new()->io::Result<Self>{
        let (path,_)=interfaces(&BUS)?.into_iter().next().ok_or(io::ErrorKind::NotFound)?;
        let file=fs::OpenOptions::new().read(true).write(true)
            .share_mode(FILE_SHARE_READ|FILE_SHARE_WRITE).custom_flags(FILE_FLAG_OVERLAPPED).open(path)?;
        let mut request=Request::new(Arc::new(file),20)?;
        request.transfer(Some(CHECK),&command::<8>(1),false,250)?;
        // Serial numbers are shared by bus clients. Claim only a free slot.
        // Never detach or reset a target if PLUG did not grant ownership.
        for serial in 1..=16 {
            let mut cmd=command::<16>(serial);
            // Xbox360Wired = 0, USB identity of the standard XUSB pad.
            cmd[12..].copy_from_slice(&[0x5e,0x04,0x8e,0x02]);
            match request.transfer(Some(PLUG),&cmd,false,350){
                Err(e) if matches!(e.raw_os_error(),Some(87|183|80|170))=>continue,
                Err(e)=>return Err(e),
                Ok(_)=>{}
            }
            let mut target=Self{request,serial};
            target.request.transfer(Some(READY),&command::<8>(serial),false,2500)?;
            target.send([0;12])?;
            return Ok(target);
        }
        Err(io::ErrorKind::AddrInUse.into())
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
        let mut target=Target::new()?;
        target.send([0;12])?;
        drop(target);
        Ok(())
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
