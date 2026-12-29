//! One session-local activation signal per user. No profile path or data
//! crosses the process boundary. The tray worker owns all native resources.
#[path="profile_notice.rs"]
mod profile_notice;
use super::{Dispatch,Event};
use crate::os::icons::TrayIcons;
use crate::os::{wide,Handle,raw};
use halljoy_mapping::windows_host::Instance;
use std::{io,path::Path,ptr,sync::{Arc,Mutex,atomic::{AtomicBool,Ordering}},thread};
use windows_sys::{core::w,Win32::{Foundation::{HWND,POINT,WAIT_OBJECT_0},System::{LibraryLoader::GetModuleHandleW,Threading::*},UI::{Shell::*,WindowsAndMessaging::*}}};

fn name()->io::Result<Vec<u16>>{
    let base=Instance::user_name()?;
    wide(format!("Local\\{}.wake",base.rsplit('\\').next().unwrap_or(&base)))
}
pub(in crate::desktop) struct Listener(Arc<Handle>);
pub(in crate::desktop) fn listen(_: &Path)->io::Result<Listener>{
    let name=name()?;
    let h=unsafe{Handle::take(CreateEventW(ptr::null(),0,0,name.as_ptr()))}?;
    Ok(Listener(Arc::new(h)))
}
pub(in crate::desktop) fn activate_existing(_: &Path)->bool{
    let Ok(id)=name() else{return false;};
    let Ok(h)=(unsafe{Handle::take(OpenEventW(EVENT_MODIFY_STATE,0,id.as_ptr()))}) else{return false;};
    unsafe{SetEvent(h.get())!=0}
}
pub(super) struct Activation{
    stop:Arc<AtomicBool>,event:Arc<Handle>,thread:Option<thread::JoinHandle<()>>,
}
impl Activation{
    pub(super) fn start(listener:Listener,dispatch:Dispatch)->io::Result<Self>{
        let event=listener.0;
        let stop=Arc::new(AtomicBool::new(false));
        let (done,wake)=(stop.clone(),event.clone());
        let worker=thread::Builder::new().name("window activation listener".into()).spawn(move||{
            while unsafe{WaitForSingleObject(wake.get(),INFINITE)}==WAIT_OBJECT_0{
                if done.load(Ordering::Acquire){break;}
                dispatch.send(Event::Open);
            }
        })?;
        Ok(Self{stop,event,thread:Some(worker)})
    }
}
impl Drop for Activation{
    fn drop(&mut self){
        self.stop.store(true,Ordering::Release);
        unsafe{SetEvent(self.event.get());}
        if let Some(t)=self.thread.take(){let _=t.join();}
    }
}

const NIN_KEYSELECT:u32=NIN_SELECT|1;
const CALLBACK:u32=WM_APP+32;
const ACTION:u32=WM_APP+33;
const RELOAD:u32=WM_APP+34;
const METRICS:u32=WM_APP+35;
thread_local!{static TASKBAR:std::cell::Cell<u32>=const{std::cell::Cell::new(0)};}
unsafe extern "system" fn window(hwnd:HWND,message:u32,wparam:usize,lparam:isize)->isize{
    if message==CALLBACK{
        unsafe{PostMessageW(hwnd,ACTION,wparam,lparam);}
        return 0;
    }
    if message>=0xc000 && message==TASKBAR.get(){
        unsafe{PostMessageW(hwnd,RELOAD,0,0);}
        return 0;
    }
    if matches!(message, WM_DPICHANGED | WM_SETTINGCHANGE | WM_DISPLAYCHANGE) {
        unsafe { PostMessageW(hwnd, METRICS, 0, 0); }
    }
    unsafe{DefWindowProcW(hwnd,message,wparam,lparam)}
}
struct Native{
    info:NOTIFYICONDATAW,
    icons: TrayIcons,
    paused: bool,
}
impl Native{
    fn create()->Option<Self>{
        let mut icons = TrayIcons::load(unsafe { GetSystemMetrics(SM_CXSMICON) })?;
        let icon = icons.handle(false);
        let instance=unsafe{GetModuleHandleW(ptr::null())};
        let class=w!("HallJoy.Rust.Tray");
        let wc=WNDCLASSW{lpfnWndProc:Some(window),hInstance:instance,lpszClassName:class,..Default::default()};
        // One hidden unowned top-level window receives TaskbarCreated when
        // Explorer restarts. A message-only window would miss broadcasts.
        unsafe{ RegisterClassW(&wc); }
        TASKBAR.set(unsafe{RegisterWindowMessageW(w!("TaskbarCreated"))});
        let hwnd=unsafe{CreateWindowExW(WS_EX_TOOLWINDOW,class,w!("HallJoy tray"),WS_POPUP,0,0,0,0,
            ptr::null_mut(),ptr::null_mut(),instance,ptr::null())};
        if hwnd.is_null(){return None;}
        let mut tip=[0u16;128];
        for (a,b) in tip.iter_mut().zip("HallJoy".encode_utf16()){*a=b;}
        let info=NOTIFYICONDATAW{cbSize:size_of::<NOTIFYICONDATAW>() as u32,hWnd:hwnd,uID:1,
            uFlags:NIF_ICON|NIF_MESSAGE|NIF_TIP|NIF_SHOWTIP,uCallbackMessage:CALLBACK,hIcon:icon,
            szTip:tip,..Default::default()};
        Some(Self{info, icons, paused:false})
    }
    fn resize_icon(&mut self) -> bool {
        if !self.icons.resize(unsafe { GetSystemMetrics(SM_CXSMICON) }) { return false; }
        self.info.hIcon = self.icons.handle(self.paused);
        true
    }
    fn status(&mut self, paused: bool, tip: &str) {
        self.paused = paused;
        self.info.hIcon = self.icons.handle(paused);
        let mut text = [0; 128];
        for (dst, src) in text.iter_mut().take(127).zip(tip.encode_utf16()) { *dst = src; }
        self.info.szTip = text;
    }
    fn add(&mut self)->bool{
        if unsafe{Shell_NotifyIconW(NIM_ADD,&self.info)}==0{return false;}
        self.info.Anonymous.uVersion=NOTIFYICON_VERSION_4;
        unsafe{Shell_NotifyIconW(NIM_SETVERSION,&self.info);}
        true
    }
    fn select(&self,labels:[String;4],actionable:bool)->Option<Event>{
        let _guard=crate::os::prompts::MouseOnly::enter().ok()?;
        let menu=unsafe{CreatePopupMenu()};
        if menu.is_null(){return None;}
        for (i,text) in labels.iter().enumerate(){
            if i==1 || i==3 {unsafe {AppendMenuW(menu,MF_SEPARATOR,0,ptr::null());}}
            let Ok(title)=wide(text.replace('&',"&&")) else{continue;};
            let flags = if i == 1 && !actionable { MF_STRING | MF_GRAYED } else { MF_STRING };
            unsafe{AppendMenuW(menu,flags,i+1,title.as_ptr());}
        }
        let mut at=POINT::default();
        let cmd=unsafe{
            SetMenuDefaultItem(menu,1,0);
            GetCursorPos(&mut at);
            SetForegroundWindow(self.info.hWnd);
            let cmd=TrackPopupMenu(menu,TPM_RETURNCMD|TPM_RIGHTBUTTON,at.x,at.y,0,self.info.hWnd,ptr::null());
            PostMessageW(self.info.hWnd,WM_NULL,0,0);
            DestroyMenu(menu);
            cmd
        };
        match cmd{1=>Some(Event::Open),2=>Some(Event::Pause),3=>Some(Event::Overlay),4=>Some(Event::Exit),_=>None}
    }
}
impl Drop for Native{
    fn drop(&mut self){
        unsafe{
            Shell_NotifyIconW(NIM_DELETE,&self.info);
            DestroyWindow(self.info.hWnd);
        }
    }
}
struct State{
    hwnd:std::sync::atomic::AtomicUsize,
    status: Mutex<Option<(bool, bool, String)>>,
    message: Mutex<Option<String>>,
    online:AtomicBool,stop:AtomicBool,labels:Mutex<[String;4]>,wake:raw::Wake,
}
pub(super) struct Tray{state:Arc<State>,thread:Option<thread::JoinHandle<()>>}
impl Tray{
    pub(super) fn attach(dispatch:Dispatch,labels:[String;4],_:super::egui::IconData)->Option<Self>{
        // Online is announced by the worker only after NIM_ADD.
        Self::new(dispatch,labels)
    }
    fn new(dispatch:Dispatch,labels:[String;4])->Option<Self>{
        let state=Arc::new(State{hwnd:0.into(),status:Mutex::new(None),message:Mutex::new(None),online:false.into(),stop:false.into(),labels:Mutex::new(labels),wake:raw::Wake::new().ok()?});
        let s=state.clone();
        let worker=thread::Builder::new().name("notification area".into()).spawn(move||{
            let Some(mut tray)=Native::create() else{ dispatch.send(Event::Online(false));return;};
            s.hwnd.store(tray.info.hWnd as usize,Ordering::Release);
            let mut popup=profile_notice::Popup::new();
            let mut refresh=true;
            let mut first=true;
        let mut actionable=true;
            while !s.stop.load(Ordering::Acquire){
                let status=s.status.lock().unwrap_or_else(|e|e.into_inner()).take();
                if let Some((paused,ready,tip))=status {
                actionable=ready;
                    tray.status(paused,&tip);
                    if !refresh && unsafe{Shell_NotifyIconW(NIM_MODIFY,&tray.info)}==0 {
                        refresh=true;
                    }
                }
                let message=s.message.lock().unwrap_or_else(|e|e.into_inner()).take();
                if let Some(text)=message { popup.show(&text); }
                if refresh{
                    let online=tray.add();
                    if s.online.swap(online,Ordering::AcqRel)!=online||first{dispatch.send(Event::Online(online));}
                    first=false;
                    refresh=!online;
                }
                raw::drain(|m|{
                    if m.hwnd!=tray.info.hWnd{return;}
                    match m.message{
                        RELOAD => {
                            tray.resize_icon();
                            refresh = true;
                            s.wake.notify();
                        }
                        METRICS => {
                            if tray.resize_icon() && !refresh && unsafe { Shell_NotifyIconW(NIM_MODIFY, &tray.info) } == 0 {
                                refresh = true;
                                s.wake.notify();
                            }
                        }
                        ACTION=>match (m.lParam as u32)&0xffff{
                            NIN_SELECT|NIN_KEYSELECT|WM_LBUTTONDBLCLK|WM_LBUTTONUP=>dispatch.send(Event::Open),
                            WM_CONTEXTMENU|WM_RBUTTONUP=>{
                                let labels=s.labels.lock().unwrap_or_else(|e|e.into_inner()).clone();
                                if let Some(action)=tray.select(labels,actionable){dispatch.send(action);}
                            }
                            _=>{}
                        }
                        _=>{}
                    }
                });
                if !s.stop.load(Ordering::Acquire){s.wake.wait(if refresh{2000}else{INFINITE});}
            }
            s.hwnd.store(0,Ordering::Release);
            s.online.store(false,Ordering::Release);
        }).ok()?;
        Some(Self{state,thread:Some(worker)})
    }
    pub(super) fn update(&self,labels:[String;4]){
        *self.state.labels.lock().unwrap_or_else(|e|e.into_inner())=labels;
    }
    pub(super) fn status(&self, paused:bool, actionable:bool, tip:&str) {
        *self.state.status.lock().unwrap_or_else(|e|e.into_inner())=Some((paused,actionable,tip.into()));
        self.state.wake.notify();
    }
    pub(super) fn notice(&self, message:&str)->bool {
        if !self.state.online.load(Ordering::Acquire) { return false; }
        *self.state.message.lock().unwrap_or_else(|e|e.into_inner())=Some(message.into());
        self.state.wake.notify();
        true
    }
}
impl Drop for Tray{
    fn drop(&mut self){
        self.state.stop.store(true,Ordering::Release);
        self.state.wake.notify();
        let hwnd=self.state.hwnd.load(Ordering::Acquire) as HWND;
        if !hwnd.is_null(){unsafe{PostMessageW(hwnd,WM_CANCELMODE,0,0);}}
        if let Some(t)=self.thread.take(){let _=t.join();}
    }
}
