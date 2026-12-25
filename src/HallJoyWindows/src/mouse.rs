//! Motion always comes from relative Raw Input counts. When filtering is
//! requested Windows can suppress the raw button event with its legacy
//! counterpart. Use one source for all button/wheel edges during that time.
use super::*;
use crate::os::{hooks::{self,Handler,Tap},raw};
use std::{cell::RefCell,thread::LocalKey};
use windows_sys::Win32::UI::{Input::MOUSE_MOVE_ABSOLUTE,WindowsAndMessaging::*};
include!("../../HallJoyApp/src/platform/mouse_pipeline.rs");

struct Pointer{
    sink:raw::Sink,
    devices:BTreeMap<usize,u8>,
    check:Instant,
    last:u8,
}
impl Pointer{
    fn open()->io::Result<Self>{
        Ok(Self{sink:raw::Sink::new(raw::Usage::Mouse)?,devices:BTreeMap::new(),check:Instant::now(),last:0})
    }
    fn receiving(&mut self)->bool{!self.devices.is_empty()}
    fn drain(&mut self, reports:&mut Vec<(u8,i32)>)->io::Result<([i32;2],bool)>{
        if self.check.elapsed()>=Duration::from_millis(400){
            self.sink.maintain()?;
            self.check=Instant::now();
        }
        let filtered=hooks::with_handler::<Buttons>(|_|{});
        let mut motion=[0i32;2];
        let mut removed=false;
        self.sink.drain(|input|match input{
            raw::Input::Removed(device,_)=>{
                removed|=self.devices.remove(&device).is_some();
            }
            raw::Input::Mouse(device,m)=>{
                if device==0{return;}
                let slots=self.devices.entry(device).or_default();
                if m.usFlags&MOUSE_MOVE_ABSOLUTE==0{
                    motion[0]=motion[0].saturating_add(m.lLastX);
                    motion[1]=motion[1].saturating_add(m.lLastY);
                }
                // SAFETY: the raw reader has validated a full RAWMOUSE.
                let b=unsafe{m.Anonymous.Anonymous};
                let flags=b.usButtonFlags;
                if flags==0{return;}
                let scroll=if flags&0x400!=0{b.usButtonData as i16 as i32}else{0};
                for i in 0..5 {
                    if flags&(1<<(2*i))!=0{*slots|=1<<i;}
                    if flags&(2<<(2*i))!=0{*slots&=!(1<<i);}
                }
                if !filtered{
                    let mask=self.devices.values().fold(0,|a,b|a|b);
                    if mask!=self.last||scroll!=0{
                        reports.push((mask,scroll));
                        self.last=mask;
                    }
                }
            }
            _=>{}
        });
        if filtered{
            hooks::with_handler::<Buttons>(|b|{
                reports.append(&mut b.queue);
                self.last=b.down;
                if removed{b.down=0;b.held=0;b.passed=0;}
            });
        }
        if removed{
            // An unplugged mouse cannot deliver a matching release.
            if filtered{self.devices.values_mut().for_each(|b|*b=0);}
            self.last=self.devices.values().fold(0,|a,b|a|b);
            reports.clear();
            reports.push((self.last,0));
        }
        Ok((motion,removed))
    }
}

struct Buttons{
    mask:u8,held:u8,down:u8,queue:Vec<(u8,i32)>,
    passed:u8,
    wake:Option<input_wake::Wake>,
}
impl Buttons{
    fn new(mask:u8,down:u8)->Self{
        Self{mask,held:0,down,passed:down,wake:None,queue:Vec::with_capacity(512)}
    }
    fn arm(&mut self, wake:input_wake::Wake) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState,VK_LBUTTON,VK_RBUTTON,VK_MBUTTON,VK_XBUTTON1,VK_XBUTTON2,
        };
        // One snapshot at installation. An earlier down belongs to Windows.
        // Seeding the route alone must not create a virtual button press.
        for (i,key) in [VK_LBUTTON,VK_RBUTTON,VK_MBUTTON,VK_XBUTTON1,VK_XBUTTON2].into_iter().enumerate(){
            if unsafe{GetAsyncKeyState(key.into())} < 0 { self.passed |= 1 << i; }
        }
        self.wake=Some(wake);
    }
    fn discard(&mut self) {
        self.queue.clear();
        // Keep only pairing state across a pause. A later unrelated event
        // must never replay a button that was pressed while paused.
        self.passed |= self.down & !self.held;
        self.down=0;
    }
    fn action(&mut self,message:u32,data:u16,active:bool)->bool{
        let (i,pressed)=match message{
            WM_LBUTTONDOWN|WM_LBUTTONDBLCLK|WM_LBUTTONUP=>(0,message!=WM_LBUTTONUP),
            WM_RBUTTONDOWN|WM_RBUTTONDBLCLK|WM_RBUTTONUP=>(1,message!=WM_RBUTTONUP),
            WM_MBUTTONDOWN|WM_MBUTTONDBLCLK|WM_MBUTTONUP=>(2,message!=WM_MBUTTONUP),
            WM_XBUTTONDOWN|WM_XBUTTONDBLCLK|WM_XBUTTONUP if matches!(data,1|2)=>(2+data as u8,message!=WM_XBUTTONUP),
            WM_MOUSEWHEEL=>{
                let delta=data as i16 as i32;
                if delta==0{return false;}
                self.push(delta);
                return active && self.mask&(if delta>0{32}else{64})!=0;
            }
            _=>return false,
        };
        let bit=1<<i;
        let block=if pressed{
            if (self.held | self.passed) & bit == 0 {
                if active && self.mask & bit != 0 { self.held |= bit; }
                else { self.passed |= bit; }
            }
            self.down|=bit;
            self.held&bit!=0
        }else{
            let blocked=self.held&bit!=0;
            self.held&=!bit;
            self.passed&=!bit;
            self.down&=!bit;
            blocked
        };
        self.push(0);
        block
    }
    fn push(&mut self,delta:i32){
        if self.queue.len()<self.queue.capacity(){
            self.queue.push((self.down,delta));
        }else if let Some(last)=self.queue.last_mut(){
            *last=(self.down,last.1.saturating_add(delta));
        }
    }
}
impl Handler for Buttons{
    const KIND: WINDOWS_HOOK_ID=WH_MOUSE_LL;
    fn slot()->&'static LocalKey<hooks::Slot<Self>>{
        thread_local!{static BUTTONS:hooks::Slot<Buttons>=const{RefCell::new(None)};}
        &BUTTONS
    }
    unsafe fn suppress(&mut self,message:u32,data:isize)->bool{
        if matches!(message,WM_MOUSEMOVE|WM_MOUSEHWHEEL){return false;}
        let event=unsafe{&*(data as *const MSLLHOOKSTRUCT)};
        if event.flags&LLMHF_INJECTED!=0{return false;}
        let notify = self.queue.is_empty();
        let suppressed = self.action(message,(event.mouseData>>16) as u16,
            !PAUSE.load(Relaxed)&&!STOP.load(Relaxed)&&hooks::own_foreground()==Some(false));
        // A swallowed button may have no corresponding WM_INPUT. Wake the
        // worker once per batch, including a final release while paused.
        if notify && !self.queue.is_empty() && let Some(wake) = &self.wake { wake.notify(); }
        suppressed
    }
}

include!("../../HallJoyApp/src/platform/pointer_worker.rs");
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn held_buttons_keep_their_first_route_until_release(){
        let mut b=Buttons::new(0b11111,1);
        b.passed |= 2;
        assert!(!b.action(WM_LBUTTONDBLCLK,0,true));
        assert!(!b.action(WM_RBUTTONDOWN,0,true));
        assert!(!b.action(WM_LBUTTONUP,0,true));
        assert!(!b.action(WM_RBUTTONUP,0,true));
        assert!(b.action(WM_LBUTTONDOWN,0,true));
        b.mask=0;
        b.discard();
        assert_eq!((b.down,b.held,b.passed),(0,1,0));
        assert!(!b.action(WM_MBUTTONDOWN,0,false));
        b.discard();
        assert!(b.action(WM_LBUTTONUP,0,false));
        b.mask=0b11111;
        assert!(!b.action(WM_MBUTTONUP,0,true));
        assert_eq!(b.queue,[(0,0),(0,0)]);
        assert_eq!((b.down,b.held,b.passed),(0,0,0));
    }
    #[test] fn filtering_preserves_edges_and_raw_wheel_units(){
        let mut b=Buttons::new(0b0111110,0);
        assert!(!b.action(WM_LBUTTONDOWN,0,true));
        assert!(b.action(WM_XBUTTONDOWN,2,true));
        assert!(b.action(WM_MOUSEWHEEL,60,true));
        assert!(!b.action(WM_MOUSEWHEEL,(-60i16)as u16,true));
        b.mask=1;
        assert!(b.action(WM_XBUTTONUP,2,false));
        assert!(!b.action(WM_LBUTTONUP,0,true));
        assert_eq!(b.queue,[(1,0),(17,0),(17,60),(17,-60),(1,0),(0,0)]);
        assert_eq!(b.held,0);
        assert!(!b.action(WM_LBUTTONDOWN,0,false));
        assert!(!b.action(WM_LBUTTONUP,0,true));
    }
}
