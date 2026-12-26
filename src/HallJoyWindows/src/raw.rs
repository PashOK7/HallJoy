//! Per-usage Raw Input sink on a worker queue. Keyboard and mouse do not
//! share registration, and neither one suppresses ordinary desktop input.
use super::Handle;
use std::{io,ptr,sync::Arc};
use windows_sys::{core::w,Win32::{Foundation::{HANDLE,HWND},System::Threading::SetEvent,UI::{
    Input::*,WindowsAndMessaging::*}}};

#[derive(Clone)]
pub(crate) struct Wake(Arc<Handle>);
impl Wake {
    pub(crate) fn new()->io::Result<Self>{Ok(Self(Arc::new(Handle::event(false)?)))}
    pub(crate) fn notify(&self){unsafe{SetEvent(self.0.get());}}
    pub(crate) fn wait(&self,millis:u32){
        let event=self.0.get();
        unsafe {MsgWaitForMultipleObjectsEx(1,&event,millis,QS_ALLINPUT,MWMO_INPUTAVAILABLE);}
    }
}

pub(crate) fn drain(mut accept:impl FnMut(&MSG)) {
    // Keep the worker responsive to pause and shutdown at 8 kHz.
    for _ in 0..256 {
        let mut msg=MSG::default();
        if unsafe{PeekMessageW(&mut msg,ptr::null_mut(),0,0,PM_REMOVE)}==0 {break;}
        accept(&msg);
        unsafe{DispatchMessageW(&msg);}
    }
}

#[derive(Clone,Copy)]
pub(crate) enum Usage {Keyboard=6,Mouse=2}
pub(crate) enum Input{
    Keyboard(usize,RAWKEYBOARD,u32),
    Mouse(usize,RAWMOUSE),
    Removed(usize,u32),
}

pub(crate) struct Sink {
    window:HWND,usage:Usage,
}
impl Sink {
    pub(crate) fn new(usage:Usage)->io::Result<Self>{
        // SAFETY: system class, message-only window with no user data.
        let window=unsafe{CreateWindowExW(0,w!("STATIC"),ptr::null(),0,0,0,0,0,
            HWND_MESSAGE,ptr::null_mut(),ptr::null_mut(),ptr::null())};
        if window.is_null(){return Err(io::Error::last_os_error());}
        let sink=Self{window,usage};
        sink.register()?;
        Ok(sink)
    }
    fn register(&self)->io::Result<()>{
        let device=RAWINPUTDEVICE{usUsagePage:1,usUsage:self.usage as u16,
            dwFlags:RIDEV_INPUTSINK|RIDEV_DEVNOTIFY,hwndTarget:self.window};
        if unsafe{RegisterRawInputDevices(&device,1,size_of::<RAWINPUTDEVICE>() as u32)}==0{
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    fn owns(&self)->bool{
        let mut list=[RAWINPUTDEVICE::default();16];
        let mut size=list.len() as u32;
        let n=unsafe{GetRegisteredRawInputDevices(list.as_mut_ptr(),&mut size,size_of::<RAWINPUTDEVICE>() as u32)};
        list.get(..n as usize).is_some_and(|all|all.iter().any(|r|r.usUsagePage==1 && r.usUsage==self.usage as u16 && r.hwndTarget==self.window))
    }
    // True means registration was restored after a possible gap in delivery.
    pub(crate) fn maintain(&self)->io::Result<bool>{
        if self.owns(){return Ok(false);}
        self.register()?;
        Ok(true)
    }
    pub(crate) fn drain(&self,mut on:impl FnMut(Input)){
        drain(|msg|{
            if msg.hwnd!=self.window{return;}
            if msg.message==WM_INPUT_DEVICE_CHANGE && msg.wParam==GIDC_REMOVAL as usize{
                on(Input::Removed(msg.lParam as usize,msg.time));
            }else if msg.message==WM_INPUT{
                let mut data=RAWINPUT::default();
                let mut size=size_of::<RAWINPUT>() as u32;
                let count=unsafe{GetRawInputData(msg.lParam as _,RID_INPUT,(&mut data as *mut RAWINPUT).cast(),&mut size,size_of::<RAWINPUTHEADER>() as u32)};
                if count==u32::MAX || count<size_of::<RAWINPUTHEADER>() as u32 || count<data.header.dwSize {return;}
                let available=(data.header.dwSize as usize).saturating_sub(std::mem::offset_of!(RAWINPUT,data));
                let device=data.header.hDevice as usize;
                // SAFETY: the returned data size and discriminant both match
                // the union member. No pointer survives DispatchMessage.
                match (self.usage,data.header.dwType) {
                    (Usage::Keyboard,RIM_TYPEKEYBOARD) if available>=size_of::<RAWKEYBOARD>() => on(Input::Keyboard(device,unsafe{data.data.keyboard},msg.time)),
                    (Usage::Mouse,RIM_TYPEMOUSE) if available>=size_of::<RAWMOUSE>() => on(Input::Mouse(device,unsafe{data.data.mouse})),
                    _=>{}
                }
            }
        })
    }
}
impl Drop for Sink{
    fn drop(&mut self){
        if self.owns(){
            let device=RAWINPUTDEVICE{usUsagePage:1,usUsage:self.usage as u16,dwFlags:RIDEV_REMOVE,hwndTarget:ptr::null_mut()};
            unsafe{RegisterRawInputDevices(&device,1,size_of::<RAWINPUTDEVICE>() as u32);}
        }
        unsafe{DestroyWindow(self.window);}
    }
}

/// Device interface GUIDs differ between the keyboard class and HID class.
/// Include the entire instance and collection suffix in comparisons.
pub(crate) fn instance(path:&str)->Option<String>{
    let id=path.strip_prefix(r"\\?\").or_else(||path.strip_prefix(r"\??\"))?;
    let name=id.split_once("#{")?.0;
    if name.is_empty(){return None;}
    Some(name.to_ascii_uppercase())
}
pub(crate) fn device_name(id:usize)->Option<String>{
    let mut text=[0u16;1024];let mut size=text.len() as u32;
    let n=unsafe{GetRawInputDeviceInfoW(id as HANDLE,RIDI_DEVICENAME,text.as_mut_ptr().cast(),&mut size)};
    if n==u32::MAX||n==0{return None;}
    instance(&String::from_utf16(&text[..text.iter().position(|&b|b==0)?]).ok()?)
}

pub(crate) fn hid(scan:u32,extended:bool,vk:u32)->Option<u16>{
    use halljoy_mapping::system_input::*;
    if vk==255 || halljoy_keyboard_synthetic_shift_v1(scan,extended){return None;}
    let key=halljoy_keyboard_scan_hid_v1(scan,extended,vk);
    (key!=0 && key<256).then_some(key)
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn paths_include_the_physical_instance_and_collection(){
        let a=instance(r"\\?\HID#VID_0001&MI_00&Col01#ABC#{HID}");
        assert!(a.is_some());
        assert_eq!(a,instance(r"\??\hid#vid_0001&mi_00&col01#abc#{KBD}"));
        assert_ne!(a,instance(r"\\?\HID#VID_0001&MI_00&Col01#ABD#{HID}"));
        assert_ne!(a,instance(r"\\?\HID#VID_0001&MI_00&Col02#ABC#{HID}"));
        assert_eq!(hid(0x1c,true,0x0d),Some(88));
        assert_eq!(hid(0x2a,true,0x10),None);
    }
}
