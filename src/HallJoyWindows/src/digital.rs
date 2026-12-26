//! One keyboard sink serves the desktop preview and verified digital side channels.
//! Use the exact Raw Input collection, never a global keyboard snapshot for
//! position learning. A digital event cannot produce an analog frame by itself.
use super::registry;
use crate::os::raw::{self,Input,Sink,Usage,Wake};
use halljoy_mapping::KEY_COUNT;
use std::{collections::BTreeMap,io,path::Path,sync::{Arc,Mutex,Weak,LazyLock,
    atomic::{AtomicBool,Ordering},mpsc},thread,time::{Duration,Instant}};

#[derive(Default)]
struct State {
    held:[u64;4],
    press:bool,
    edges:BTreeMap<u16,Instant>,
    learn:bool,
    lost:bool,
}
impl State {
    fn key(&mut self,usage:u16,down:bool){
        let bit=1u64<<(usage%64);
        let word=&mut self.held[usage as usize/64];
        if down && *word&bit==0 {
            self.press=true;
            if self.learn{self.edges.insert(usage,Instant::now());}
            *word|=bit;
        }else if !down{*word&=!bit;}
    }
    fn lost(&mut self){ self.lost=true; self.edges.clear(); self.held=[0;4]; }
}
type Targets=Arc<Mutex<BTreeMap<String,Vec<Weak<Mutex<State>>>>>>;
// Windows permits only one Raw Input target per usage in the process.
// A keyboard proving its own physical state and the optional pedal observer
// must share this worker. No arbitrary key or device identity goes to MIDI.
#[cfg(feature = "desktop")]
use crate::platform::{input_wake, midi::controls::Digital, PAUSE, STOP};
#[cfg(feature = "desktop")]
#[derive(Default)]
struct Listener {
    active: AtomicBool,
    target: Mutex<Option<(Weak<Digital>, input_wake::Wake)>>,
}
#[cfg(feature = "desktop")]
impl Listener {
    fn edge(&self, action: impl FnOnce(&Digital) -> bool) {
        if !self.active.load(Ordering::Acquire) || PAUSE.load(Ordering::Relaxed) || STOP.load(Ordering::Relaxed) { return; }
        let target = self.target.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((weak, wake)) = target.as_ref() && let Some(d) = weak.upgrade() && action(&d) {
            wake.notify();
        }
    }
}

#[cfg(feature = "desktop")]
pub(in crate::platform) struct ControlReader(Arc<Worker>);
#[cfg(feature = "desktop")]
impl ControlReader {
    pub(in crate::platform) fn start() -> io::Result<Self> { worker().map(Self) }
    pub(in crate::platform) fn finished(&self) -> bool { self.0.task.as_ref().is_none_or(|t| t.is_finished()) }
    pub(in crate::platform) fn assign(&self, d: &Arc<Digital>, wake: input_wake::Wake) {
        *self.0.listener.target.lock().unwrap_or_else(|e| e.into_inner()) = Some((Arc::downgrade(d), wake));
        self.0.listener.active.store(true, Ordering::Release);
    }
}
#[cfg(feature = "desktop")]
impl Drop for ControlReader {
    fn drop(&mut self) {
        self.0.listener.active.store(false, Ordering::Release);
        self.0.listener.target.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
}

#[cfg(feature = "desktop")]
#[path = "preview.rs"]
mod preview;
#[cfg(feature = "desktop")]
pub(in crate::platform) use preview::PreviewReader;
#[cfg(feature = "desktop")]
use crate::platform::digital_preview::{Owners, Preview};

struct Worker{
    #[cfg(feature = "desktop")]
    preview: Arc<Preview>,
    #[cfg(feature = "desktop")]
    listener: Arc<Listener>,
    targets:Targets,stop:Arc<AtomicBool>,wake:Wake,task:Option<thread::JoinHandle<()>>,
}
impl Drop for Worker{
    fn drop(&mut self){
        self.stop.store(true,Ordering::Release);self.wake.notify();
        if let Some(task)=self.task.take(){let _=task.join();}
    }
}

fn dispatch(targets:&Targets,name:&str,mut call:impl FnMut(&mut State)){
    let Ok(mut all)=targets.lock() else{return;};
    if let Some(group)=all.get_mut(name){
        group.retain(|state|{
            let Some(state)=state.upgrade() else{return false;};
            if let Ok(mut data)=state.lock(){call(&mut data);}
            true
        });
        if group.is_empty(){all.remove(name);}
    }
}

fn worker()->io::Result<Arc<Worker>>{
    static SHARED:LazyLock<Mutex<Weak<Worker>>>=LazyLock::new(||Mutex::new(Weak::new()));
    let mut current=SHARED.lock().map_err(|_|io::ErrorKind::Other)?;
    if let Some(active)=current.upgrade() && active.task.as_ref().is_some_and(|t| !t.is_finished()) {return Ok(active);}
    #[cfg(feature = "desktop")]
    let listener=Arc::new(Listener::default());
    #[cfg(feature = "desktop")]
    let observer=listener.clone();
    #[cfg(feature = "desktop")]
    let preview=Arc::new(Preview::default());
    #[cfg(feature = "desktop")]
    let mut owners=Owners::new(preview.clone());
    let targets=Targets::default();
    let wake=Wake::new()?;
    let stop=Arc::new(AtomicBool::new(false));
    let (control,subscriptions,exit)=(wake.clone(),targets.clone(),stop.clone());
    let (tx,rx)=mpsc::sync_channel(1);
    let task=thread::Builder::new().name("halljoy-sideband".into()).spawn(move||{
        let sink=match Sink::new(Usage::Keyboard){
            Ok(value)=>value,
            Err(e)=>{let _=tx.send(Err(e));return;}
        };
        if tx.send(Ok(())).is_err(){return;}
        let mut known=BTreeMap::<usize,String>::new();
        let mut last=Instant::now();
        while !exit.load(Ordering::Acquire) {
            sink.drain(|event|match event{
                Input::Keyboard(device,packet,_stamp)=>{
                    if device==0{return;}
                    let Some(usage)=raw::hid(packet.MakeCode.into(),packet.Flags&2!=0,packet.VKey.into()) else{return;};
                    #[cfg(feature = "desktop")]
                    {
                        if owners.key(device, usage, packet.Flags & 1 == 0, Instant::now()) {
                            observer.edge(|d| d.push(usage, packet.Flags & 1 == 0, _stamp, true));
                        }
                    }
                    if subscriptions.lock().is_ok_and(|all| all.is_empty()) { return; }
                    let name=known.entry(device).or_insert_with(||raw::device_name(device).unwrap_or_default());
                    if !name.is_empty(){dispatch(&subscriptions,name,|s|s.key(usage,packet.Flags&1==0));}
                }
                Input::Removed(device,_stamp)=>{
                    #[cfg(feature = "desktop")]
                    {
                        owners.removed(device);
                        observer.edge(|d| d.removed(_stamp));
                    }
                    if let Some(name)=known.remove(&device){dispatch(&subscriptions,&name,State::lost);}
                }
                _=>{}
            });
            if last.elapsed()>=Duration::from_millis(500){
                let registration = sink.maintain();
                #[cfg(feature = "desktop")]
                if matches!(registration, Ok(true)) { owners.reset(); }
                if registration.is_err(){
                    #[cfg(feature = "desktop")]
                    observer.edge(|d| d.removed(unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount() }));
                    if let Ok(all)=subscriptions.lock(){
                        for slot in all.values().flatten().filter_map(Weak::upgrade){
                            if let Ok(mut data)=slot.lock(){data.lost();}
                        }
                    }
                    return;
                }
                last=Instant::now();
            }
            #[cfg(feature = "desktop")]
            let delay = owners.flush(Instant::now());
            #[cfg(not(feature = "desktop"))]
            let delay = 500;
            control.wait(delay);
        }
    })?;
    rx.recv().map_err(|_|io::ErrorKind::BrokenPipe)??;
    let active=Arc::new(Worker{
        #[cfg(feature = "desktop")]
        listener,
        #[cfg(feature = "desktop")]
        preview,
        targets,wake,stop,task:Some(task)});
    *current=Arc::downgrade(&active);
    Ok(active)
}

pub(in crate::platform) struct DigitalDevice {
    _lifetime:Arc<Worker>,
    data:Arc<Mutex<State>>,
}
impl DigitalDevice {
    fn state(&self)->io::Result<std::sync::MutexGuard<'_,State>>{
        let s=self.data.lock().map_err(|_|io::ErrorKind::Other)?;
        if s.lost{return Err(io::ErrorKind::NotConnected.into());}
        Ok(s)
    }
    pub(in crate::platform) fn press_seen(&self)->bool{
        self.state().is_ok_and(|mut s|std::mem::take(&mut s.press))
    }
    pub(in crate::platform) fn drain(&mut self,now:Duration,emit:&mut dyn FnMut(u16,Duration))->io::Result<()>{
        let edges=std::mem::take(&mut self.state()?.edges);
        for (key,stamp) in edges{
            if let Some(when)=now.checked_sub(stamp.elapsed()){emit(key,when);}
        }
        Ok(())
    }
}

fn subscribe(usb:&Path,accept:impl Fn(Option<u16>)->bool,learn:bool)->io::Result<Vec<DigitalDevice>>{
    let mut result=Vec::new();
    for device in registry::existing(usb)?{
        if !accept(device.number()) || !device.descriptor().and_then(crate::descriptor::reports)
            .is_some_and(|r|r.input_usage(0x00010006)) {continue;}
        let Some(name)=device.node.path.to_str().and_then(raw::instance) else {continue;};
        let worker=worker()?;
        let data=Arc::new(Mutex::new(State{learn,..Default::default()}));
        let mut targets=worker.targets.lock().map_err(|_|io::ErrorKind::Other)?;
        targets.retain(|_,v|{v.retain(|s|s.strong_count()>0);!v.is_empty()});
        targets.entry(name).or_default().push(Arc::downgrade(&data));
        drop(targets);
        result.push(DigitalDevice{_lifetime:worker,data});
    }
    Ok(result)
}
pub(in crate::platform) fn digital_keyboards(usb:&Path)->io::Result<Vec<DigitalDevice>>{subscribe(usb,|_|true,true)}
pub(in crate::platform) fn digital_keyboards_on(usb:&Path,accept:impl Fn(Option<u16>)->bool)->io::Result<Vec<DigitalDevice>>{
    subscribe(usb,accept,false)
}

pub(in crate::platform) struct DigitalScans(DigitalDevice);
impl DigitalScans{
    pub(in crate::platform) fn open(usb:&Path)->Vec<Self>{
        subscribe(usb,|_|true,false).unwrap_or_default().into_iter().map(Self).collect()
    }
    pub(in crate::platform) fn released(&self)->io::Result<bool>{
        if self.0.state()?.held!=[0;4]{return Ok(false);}
        // A key may already be held when Raw Input registration starts.
        // Veto the mode transition on any held key, never attribute it.
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
        Ok(!(8..=254).any(|vk| unsafe{GetAsyncKeyState(vk)}<0))
    }
    pub(in crate::platform) fn collect(&mut self,out:&mut[bool;KEY_COUNT]){let _=self.collect_checked(out);}
    pub(in crate::platform) fn collect_checked(&mut self,out:&mut [bool;KEY_COUNT])->io::Result<()>{
        for (i,mut word) in self.0.state()?.held.into_iter().enumerate(){
            while word!=0{
                out[i*64+word.trailing_zeros() as usize]=true;
                word&=word-1;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn one_device_cannot_supply_the_other_keyboard_or_keep_stale_state(){
        let targets=Targets::default();
        let data=Arc::new(Mutex::new(State::default()));
        targets.lock().unwrap().insert("first".into(),vec![Arc::downgrade(&data)]);
        dispatch(&targets,"second",|s|s.key(4,true));
        assert_eq!(data.lock().unwrap().held,[0;4]);
        dispatch(&targets,"first",|s|s.key(4,true));
        assert!(data.lock().unwrap().edges.is_empty());
        assert_eq!(data.lock().unwrap().held,[16,0,0,0]);
        dispatch(&targets,"first",State::lost);
        assert_eq!(data.lock().unwrap().held,[0;4]);
    }
}
