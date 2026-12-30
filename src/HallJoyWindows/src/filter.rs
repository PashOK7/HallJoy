//! Apply the same live-output and binding policy as the other desktop hosts.
//! The hook is owned and pumped by a dedicated worker. Modal UI and pause
//! must never split a down/up pair across the two routes.
use super::*;
use crate::os::{hooks::{self,Handler,Tap},raw};
use halljoy_mapping::system_input::{PressRoutes,halljoy_block_should_block_v1};
use std::{cell::RefCell,thread::LocalKey};
use windows_sys::Win32::UI::{Input::KeyboardAndMouse::GetAsyncKeyState,WindowsAndMessaging::*};
include!("../../HallJoyApp/src/platform/filter_policy.rs");
#[path = "shortcuts.rs"]
mod shortcuts;

struct Gate{
    policy:Policy,routes:PressRoutes,
    commands: Arc<commands::Commands>,
    wake: input_wake::Wake,
    pending: bool,
    digital: Option<Arc<midi::controls::Digital>>,
}
impl Gate{
    fn new(policy:Policy, commands:Arc<commands::Commands>, wake:input_wake::Wake)->Self{
        let mut routes=PressRoutes::default();
        // A button already held at activation must be released normally.
        for vk in 8..255 {
            if unsafe{GetAsyncKeyState(vk)}<0{
                if matches!(vk, 0x10..=0x12) { continue; }
                if let Some(hid)=shortcuts::hid(0,false,vk as u32){
                    routes.filter(hid as usize,true,false);
                    commands.seed(hid);
                }
            }
        }
        Self{policy,routes,commands,wake,pending:false,digital:None}
    }
}
impl Handler for Gate{
    const KIND:WINDOWS_HOOK_ID=WH_KEYBOARD_LL;
    fn slot()->&'static LocalKey<hooks::Slot<Self>>{
        thread_local!{static GATE:hooks::Slot<Gate>=const{RefCell::new(None)};}
        &GATE
    }
    unsafe fn suppress(&mut self,message:u32,data:isize)->bool{
        let down=match message{
            WM_KEYDOWN|WM_SYSKEYDOWN=>true,
            WM_KEYUP|WM_SYSKEYUP=>false,
            _=>return false,
        };
        let event=unsafe{&*(data as *const KBDLLHOOKSTRUCT)};
        let Some(hid)=shortcuts::hid(event.scanCode,event.flags&LLKHF_EXTENDED!=0,event.vkCode) else{return false;};
        let own = hooks::own_foreground();
        let (command, fired) = if self.commands.enabled() || !down {
            self.commands.digital(hid, down, own == Some(true))
        } else { (false, false) };
        if fired {
            // Defer all UI notification until the callback has returned.
            self.pending=true;
            self.wake.notify();
        }
        if event.flags&LLKHF_INJECTED!=0 { return command; }
        if !PAUSE.load(Relaxed) && !STOP.load(Relaxed)
            && let Some(d) = &self.digital && d.push(hid, down, event.time, false) {
            self.wake.notify();
        }
        let bound=self.policy.blocked(hid as usize);
        let block=down && bound && halljoy_block_should_block_v1(PAUSE.load(Relaxed)||STOP.load(Relaxed),
            true,own.is_none_or(|focused| self.policy.passthrough(focused)),false,false,bound);
        self.routes.filter(hid as usize,down,command || block)
    }
}
pub(super) fn run(output: Output,wake:input_wake::Wake){
    let source=wake.install();
    let Ok(commands) = with_mixer(&output, |m| Ok(Arc::clone(&m.desktop.as_ref().unwrap().commands))) else { return };
    let mut tap:Option<Tap<Gate>>=None;
    let mut retry=Instant::now();
    let mut raw_retry = retry;
    let mut reader: Option<hid_host::ControlReader> = None;
    let mut attached: Option<Arc<midi::controls::Digital>> = None;
    while !STOP.load(Relaxed){
        let Ok((policy,previous,digital))=with_mixer(&output,|m|{
            let state=m.desktop.as_ref().unwrap();
            // Focus is decided per edge in the hook. Waiting for the next
            // desktop repaint can leak the first keys after Alt+Tab.
            let policy=if state.pending.is_some()||!m.inputs.values().any(Option::is_some){
                Policy::default()
            }else{Policy::active(m)};
            let digital = if state.depths.is_some() && !PAUSE.load(Relaxed) {
                state.midi.as_ref().and_then(|s| s.digital.clone())
            } else { None };
            Ok((policy,state.filter_error,digital))
        })else{break;};
        let active=policy.keyboard_enabled() || commands.enabled() || digital.is_some();
        let same = matches!((&attached, &digital), (Some(old), Some(new)) if Arc::ptr_eq(old, new));
        if let Some(d) = &digital {
            if d.rearm() {
                for vk in 8..255 {
                    if !matches!(vk, 0x10..=0x12) && unsafe { GetAsyncKeyState(vk) } < 0
                        && let Some(hid) = shortcuts::hid(0, false, vk as u32) { d.seed(hid); }
                }
            }
            if reader.as_ref().is_some_and(|r| r.finished()) { reader = None; }
            if reader.is_none() && Instant::now() >= raw_retry {
                reader = hid_host::ControlReader::start().ok();
                raw_retry = Instant::now() + Duration::from_secs(2);
                if let Some(r) = &reader { r.assign(d, wake.clone()); }
            } else if !same && let Some(r) = &reader { r.assign(d, wake.clone()); }
        } else {
            reader = None;
            raw_retry = Instant::now();
        }
        attached = digital;
        if active && tap.is_none() && Instant::now()>=retry{
            tap=Tap::install(Gate::new(policy, commands.clone(), wake.clone())).ok();
            retry=Instant::now()+Duration::from_secs(2);
        }
        if let Some(t)=&tap{
            t.state().policy=policy;
            if !same || t.state().digital.is_none() { t.state().digital = attached.clone(); }
            if !active && t.state().routes.idle(){
                tap=None;
                retry=Instant::now();
            }
        }
        let installed = tap.is_some();
        if commands.installed.swap(installed, std::sync::atomic::Ordering::AcqRel) != installed {
            commands.notify();
        }
        let failed=policy.keyboard_enabled() && !installed;
        if previous!=failed{
            let _=with_mixer(&output,|m|{
                m.desktop.as_mut().unwrap().relay_state(failed,false);
                Ok(())
            });
        }
        raw::drain(|_|{});
        if let Some(t) = &tap && std::mem::take(&mut t.state().pending) { commands.notify(); }
        if let Some(d) = &attached && d.ready() {
            let _ = with_mixer(&output, |m| {
                if !PAUSE.load(Relaxed) && !STOP.load(Relaxed)
                    && let Some(session) = &mut m.desktop.as_mut().unwrap().midi
                    && session.digital.as_ref().is_some_and(|current| Arc::ptr_eq(current, d)) {
                    session.flush_controls();
                }
                Ok(())
            });
        }
        source.wait(Duration::from_millis(if active{250}else{500}));
    }
    commands.installed.store(false, std::sync::atomic::Ordering::Release);
}
