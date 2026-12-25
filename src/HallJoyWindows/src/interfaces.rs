//! Passive SetupAPI enumeration. Keep interface paths in memory only.
use std::{ffi::OsString, io, os::windows::ffi::OsStringExt,path::PathBuf,ptr};
use windows_sys::{core::GUID, Win32::{Devices::DeviceAndDriverInstallation::*,
    Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_NO_MORE_ITEMS, GetLastError}}};

struct Set(HDEVINFO);
impl Drop for Set {
    fn drop(&mut self) {
        // SAFETY: the device set is owned by this enumeration.
        unsafe { SetupDiDestroyDeviceInfoList(self.0); }
    }
}

pub(crate) fn device_id(dev:u32) -> Option<String> {
    let mut id=[0u16;256];
    // SAFETY: the length is expressed in wide characters.
    if unsafe { CM_Get_Device_IDW(dev,id.as_mut_ptr(),id.len() as u32,0) } != CR_SUCCESS {
        return None;
    }
    String::from_utf16(&id[..id.iter().position(|&u|u==0)?]).ok()
}

pub(crate) fn interfaces(guid:&GUID)->io::Result<Vec<(PathBuf,u32)>>{
    // SAFETY: the GUID remains live and the set has no UI.
    let list=unsafe {SetupDiGetClassDevsW(guid,ptr::null(),ptr::null_mut(),DIGCF_PRESENT|DIGCF_DEVICEINTERFACE)};
    if list == -1 {return Err(io::Error::last_os_error());}
    let set=Set(list);
    let mut interfaces=Vec::new();
    let mut detail=Vec::<usize>::new();
    for index in 0.. {
        let mut entry=SP_DEVICE_INTERFACE_DATA { cbSize:size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,..Default::default()};
        // SAFETY: entry is sized for this architecture. No path from a
        // disconnected or truncated entry is handed to an active transport.
        if unsafe {SetupDiEnumDeviceInterfaces(set.0,ptr::null(),guid,index,&mut entry)}==0{
            if unsafe{GetLastError()} == ERROR_NO_MORE_ITEMS {break;}
            return Err(io::Error::last_os_error());
        }
        let mut size=0;
        unsafe {
            SetupDiGetDeviceInterfaceDetailW(set.0,&entry,ptr::null_mut(),0,&mut size,ptr::null_mut());
            if GetLastError()!=ERROR_INSUFFICIENT_BUFFER || size<8 || size>131072 {continue;}
        }
        detail.resize((size as usize).div_ceil(size_of::<usize>()),0);
        let d=detail.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
        let mut info=SP_DEVINFO_DATA {cbSize:size_of::<SP_DEVINFO_DATA>() as u32,..Default::default()};
        // SAFETY: usize storage supplies alignment and at least size bytes.
        // DevicePath is a trailing NUL-terminated array, not a fixed MAX_PATH.
        let path=unsafe{
            (*d).cbSize=size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(set.0,&entry,d,size,ptr::null_mut(),&mut info)==0 {continue;}
            let start=std::mem::offset_of!(SP_DEVICE_INTERFACE_DETAIL_DATA_W,DevicePath);
            let text=std::slice::from_raw_parts(d.cast::<u8>().add(start).cast::<u16>(),(size as usize-start)/2);
            let Some(end)=text.iter().position(|&n|n==0) else{continue;};
            if end==0{continue;}
            PathBuf::from(OsString::from_wide(&text[..end]))
        };
        interfaces.push((path,info.DevInst));
    }
    Ok(interfaces)
}
