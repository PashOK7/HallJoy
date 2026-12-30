//! Only IPC lives here. The common mixer computes every logical pad frame.
//! One isolated copy of this image owns up to four driver targets. The HID
//! path never waits for device arrival, driver I/O, acknowledgments or exit.
#[path="vigem.rs"]
mod vigem;
pub(super) use vigem::present;
use crate::os::Handle;
use halljoy_mapping::{Frame,xusb_buttons};
use std::{io::{self,Read,Write},os::windows::{io::AsRawHandle,process::CommandExt},
    process::{Child,Command,Stdio},ptr,sync::{Arc,LazyLock,Mutex,Weak,
    atomic::{AtomicU32,Ordering::{Acquire,Release,Relaxed}}},time::{Duration,Instant}};
use windows_sys::Win32::{
    Foundation::*,System::{JobObjects::*,Memory::*,Threading::*}
};
const SIZE:usize=256;
const ATTACH:u32=1;
const DETACH:u32=2;
const UPDATE:u32=3;
const READY:u32=u32::MAX;
const MAGIC:u32=0x484a_0205;
const STARTUP_MS:u32=4200;

fn encode(frame:&Frame)->[u8;12]{
    let mut bytes=[0;12];
    bytes[..2].copy_from_slice(&xusb_buttons(frame.buttons).to_le_bytes());
    bytes[2..4].copy_from_slice(&frame.triggers);
    for (out,value) in bytes[4..].chunks_exact_mut(2).zip(frame.axes){
        out.copy_from_slice(&value.to_le_bytes());
    }
    bytes
}

// Shared, boot-relative clock, excluding sleep. Only subtract short queue
// intervals modulo 2^32 (microseconds). No wall clock or IPC clock sync.
fn now_us() -> u32 {
    let mut ticks = 0;
    unsafe { windows_sys::Win32::System::WindowsProgramming::QueryUnbiasedInterruptTimePrecise(&mut ticks); }
    (ticks / 10) as u32
}

const LATE_US: u32 = 8_000;

#[repr(C)]
#[derive(Default)]
struct Delivery {
    scheduling: AtomicU32,
    peak_pending: AtomicU32,
    queue_us: AtomicU32,
    driver_us: AtomicU32,
    late_queue: AtomicU32,
    late_driver: AtomicU32,
    skipped: AtomicU32,
    input_us: AtomicU32,
    timed: AtomicU32,
    late_input: AtomicU32,
}

fn peak(counter: &AtomicU32, value: u32) {
    // All Delivery counters have one writer, the pad child.
    if value > counter.load(Relaxed) { counter.store(value, Relaxed); }
}

// Only discard an interior sample on one straight, monotonic axis or trigger.
// Retain button edges, the first and last sample, neutral, peaks, reversals
// and every turn in a multi-axis path. Reports are packed XUSB bytes.
fn interior(a: &[u8;12], b: &[u8;12], c: &[u8;12]) -> bool {
    if a[..2] != b[..2] || b[..2] != c[..2] { return false; }
    let mut moving = false;
    for i in [2,3,4,6,8,10] {
        let value = |p: &[u8;12]| if i < 4 { i16::from(p[i]) }
            else { i16::from_le_bytes([p[i],p[i+1]]) };
        let (x,y,z) = (value(a),value(b),value(c));
        if x == y && y == z { continue; }
        if moving || x == 0 || y == 0 || x.signum() != y.signum()
            || (z != 0 && z.signum() != y.signum())
            || !((x <= y && y <= z) || (x >= y && y >= z)) { return false; }
        moving = true;
    }
    moving
}

// Addresses and Rust-owned types never cross this boundary. One producer
// at a time and one consumer. Independent monotonic cursors also preserve
// short button pulses between two analog frames.
#[repr(C,align(64))]
struct Ring {
    version:AtomicU32,
    stop:AtomicU32,
    status:[AtomicU32;4],
    attach_stage:[AtomicU32;4],
    control_done:AtomicU32,
    #[cfg(test)]
    hold_control:AtomicU32,
    #[cfg(test)]
    delivered:[AtomicU32;4],
    write:AtomicU32,
    read:AtomicU32,
    delivery:Delivery,
    slots:[[AtomicU32;6];SIZE],
}

impl Ring {
    #[cfg(test)]
    fn push(&self,slot:usize,op:u32,report:[u8;12])->io::Result<u32>{
        self.push_at(slot, op, report, None)
    }
    fn push_at(&self,slot:usize,op:u32,report:[u8;12],sample:Option<Instant>)->io::Result<u32>{
        if slot>=4 || self.stop.load(Acquire)!=0{return Err(io::ErrorKind::BrokenPipe.into());}
        let n=self.write.load(Relaxed);
        if n.wrapping_sub(self.read.load(Acquire))>=SIZE as u32{
            // Never recover a full queue by dropping a release or by blocking a sensor worker.
            self.stop.store(1,Release);
            return Err(io::Error::new(io::ErrorKind::WouldBlock,"ViGEm output stalled"));
        }
        let row=&self.slots[n as usize%SIZE];
        row[0].store((slot as u32)<<8|op,Relaxed);
        for (cell,part) in row[1..].iter().zip(report.chunks_exact(4)){
            cell.store(u32::from_le_bytes(part.try_into().unwrap()),Relaxed);
        }
        // Zero marks updates without a sensor clock (profile changes, reset, mouse).
        let age = sample.map_or(0, |at| 1 + at.elapsed().as_micros().min(u32::MAX as u128 - 1) as u32);
        row[4].store(now_us(), Relaxed);
        row[5].store(age, Relaxed);
        let next=n.wrapping_add(1);
        self.write.store(next,Release);
        Ok(next)
    }

    fn report(&self, n: u32) -> [u8;12] {
        let row = &self.slots[n as usize % SIZE];
        let mut bytes = [0;12];
        for (part,cell) in bytes.chunks_exact_mut(4).zip(&row[1..4]) {
            part.copy_from_slice(&cell.load(Relaxed).to_le_bytes());
        }
        bytes
    }

    fn publish_status(&self, slot:usize, result:io::Result<bool>) {
        let status=match result{
            Ok(true)=>READY,
            Ok(false)=>0,
            Err(e)=>e.raw_os_error().unwrap_or(ERROR_GEN_FAILURE as i32).max(1) as u32,
        };
        self.status[slot].store(status,Release);
    }

    fn consume(&self, deliver:impl FnMut(usize,u32,[u8;12])->io::Result<bool>)->io::Result<()>{
        self.consume_at(now_us, deliver)
    }

    fn consume_at(&self, clock: impl Fn() -> u32,
        mut deliver:impl FnMut(usize,u32,[u8;12])->io::Result<bool>)->io::Result<()>{
        let mut n=self.read.load(Relaxed);
        let mut previous = None;
        loop{
            if self.stop.load(Acquire)!=0{return Ok(());}
            let end=self.write.load(Acquire);
            if n==end{return Ok(());}
            if end.wrapping_sub(n)>SIZE as u32{return Err(io::ErrorKind::InvalidData.into());}
            let row=&self.slots[n as usize%SIZE];
            let header=row[0].load(Relaxed);
            let slot=(header>>8) as usize;
            let op=header&255;
            if slot>=4 || !matches!(op,ATTACH|DETACH|UPDATE){return Err(io::ErrorKind::InvalidData.into());}
            let mut report = self.report(n);
            let d = &self.delivery;
            let start = clock();
            if op == UPDATE {
                peak(&d.peak_pending, end.wrapping_sub(n));
                let age = start.wrapping_sub(row[4].load(Relaxed));
                peak(&d.queue_us, age);
                if age >= LATE_US {
                    d.late_queue.fetch_add(1, Relaxed);
                    // Scan only already published rows, never wait for another
                    // sample. Stop at the first fresh update, even after a stall.
                    if let Some((last, before)) = &previous && *last == header {
                        let first = n;
                        while n.wrapping_add(1) != end {
                            if start.wrapping_sub(self.slots[n as usize % SIZE][4].load(Relaxed)) < LATE_US { break; }
                            let next = n.wrapping_add(1);
                            if self.slots[next as usize % SIZE][0].load(Relaxed) != header { break; }
                            let after = self.report(next);
                            if !interior(before, &report, &after) { break; }
                            report = after;
                            n = next;
                        }
                        if n != first {
                            d.skipped.fetch_add(n.wrapping_sub(first), Relaxed);
                            // Return skipped capacity before calling the driver. Keep
                            // the selected row reserved until it is acknowledged.
                            self.read.store(n, Release);
                        }
                    }
                }
            }
            let result=deliver(slot,op,report);
            previous = if op == UPDATE {
                let done = clock();
                let elapsed = done.wrapping_sub(start);
                let selected = &self.slots[n as usize % SIZE];
                let age = selected[5].load(Relaxed);
                if age != 0 && matches!(&result, Ok(true)) {
                    let total = (age - 1).saturating_add(done.wrapping_sub(selected[4].load(Relaxed)));
                    peak(&d.input_us, total);
                    d.timed.fetch_add(1, Relaxed);
                    if total >= LATE_US { d.late_input.fetch_add(1, Relaxed); }
                }
                peak(&d.driver_us, elapsed);
                if elapsed >= LATE_US { d.late_driver.fetch_add(1, Relaxed); }
                result.as_ref().is_ok_and(|ready| *ready).then_some((header, report))
            } else { None };
            if op==UPDATE {
                self.publish_status(slot,result);
            } else {
                // A control row frees FIFO capacity once dispatched. Only
                // the control worker can acknowledge actual driver completion.
                result?;
            }
            n=n.wrapping_add(1);
            self.read.store(n,Release);
        }
    }
}

struct View(MEMORY_MAPPED_VIEW_ADDRESS);
// SAFETY: only atomic integers in the view. The kernel keeps the shared
// allocation alive until the final mapped view has been released.
unsafe impl Send for View{}
unsafe impl Sync for View{}
impl View{
    fn open(section:&Handle)->io::Result<Self>{
        let view=unsafe{MapViewOfFile(section.get(),FILE_MAP_ALL_ACCESS,0,0,size_of::<Ring>())};
        if view.Value.is_null(){return Err(io::Error::last_os_error());}
        Ok(Self(view))
    }
    fn ring(&self)->&Ring{
        // SAFETY: page-aligned, zero-filled, correctly sized in open, all bit
        // patterns are valid for AtomicU32. Only shared references escape.
        unsafe{&*self.0.Value.cast::<Ring>()}
    }
}
impl Drop for View{fn drop(&mut self){unsafe{UnmapViewOfFile(self.0);}}}

fn container()->io::Result<Handle>{
    // A crash or forced shutdown of HallJoy closes the last job handle and
    // releases driver clients even if an output operation is stuck.
    unsafe{
        let job=Handle::take(CreateJobObjectW(ptr::null(),ptr::null()))?;
        let mut limits=JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags=JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(job.get(),JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),size_of_val(&limits) as u32)==0{
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }
}

struct Session{
    process:Child,
    _job:Handle,
    view:View,
    pending:Handle,
    done:Handle,
    submit:Mutex<()>,
    control:Mutex<()>,
}
impl Session {
    fn start()->io::Result<Self>{
        let job=container()?;
        let section=unsafe{Handle::take(CreateFileMappingW(INVALID_HANDLE_VALUE,ptr::null(),PAGE_READWRITE,
            0,size_of::<Ring>() as u32,ptr::null()))?};
        let view=View::open(&section)?;
        view.ring().version.store(MAGIC,Release);
        let pending=Handle::event(false)?;
        let done=Handle::event(false)?;
        let mut cmd=Command::new(std::env::current_exe()?);
        #[cfg(not(test))]
        cmd.arg("--halljoy-pad-output");
        #[cfg(test)]
        cmd.args(["--exact","platform::uinput::tests::child_process","--ignored","--test-threads=1"]);
        let mut child=cmd.creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
        let mut init=||->io::Result<()>{
            let mut pipe=child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
            // No global names, inherited device handles or user-selected process IDs.
            // Duplicate only these three capabilities into our newly created child.
            if unsafe{AssignProcessToJobObject(job.get(),child.as_raw_handle())}==0{
                return Err(io::Error::last_os_error());
            }
            pipe.write_all(&MAGIC.to_le_bytes())?;
            for handle in [&section,&pending,&done]{
                let mut out=ptr::null_mut();
                if unsafe{DuplicateHandle(GetCurrentProcess(),handle.get(),child.as_raw_handle(),
                        &mut out,0,0,DUPLICATE_SAME_ACCESS)}==0{return Err(io::Error::last_os_error());}
                pipe.write_all(&(out as usize).to_le_bytes())?;
            }
            Ok(())
        };
        if let Err(err)=init(){let _=child.kill();let _=child.wait();return Err(err);}
        #[cfg(feature="desktop")]
        crate::desktop::host::processors::follow(&child);
        Ok(Self{process:child,_job:job,view,pending,done,submit:Mutex::new(()),control:Mutex::new(())})
    }

    fn alive(&self)->bool{
        self.view.ring().stop.load(Acquire)==0 &&
            unsafe{WaitForSingleObject(self.process.as_raw_handle(),0)}==WAIT_TIMEOUT
    }
    fn push_at(&self,slot:usize,op:u32,report:[u8;12],sample:Option<Instant>)->io::Result<u32>{
        let _writer=self.submit.lock().map_err(|_|io::ErrorKind::Other)?;
        let next=self.view.ring().push_at(slot,op,report,sample)?;
        if unsafe{SetEvent(self.pending.get())}==0{return Err(io::Error::last_os_error());}
        Ok(next)
    }
    fn transact(&self,slot:usize,op:u32)->io::Result<()>{
        let _control=self.control.lock().map_err(|_|io::ErrorKind::Other)?;
        // control serializes the four slots. An old signalled event cannot
        // acknowledge a new operation, nor can the queue cursor advancing.
        let ring=self.view.ring();
        ring.control_done.store(0,Release);
        self.push_at(slot,op,[0;12],None)?;
        let wait=[self.done.get(),self.process.as_raw_handle()];
        let deadline=Instant::now()+Duration::from_millis(if op==ATTACH{STARTUP_MS as u64}else{500});
        loop{
            if ring.control_done.load(Acquire)!=0{
                return match ring.status[slot].load(Acquire){
                    READY if op==ATTACH=>Ok(()),
                    0 if op==DETACH=>Ok(()),
                    0|READY=>Err(io::ErrorKind::BrokenPipe.into()),
                    code=>Err(io::Error::from_raw_os_error(code as i32))
                };
            }
            let ms=deadline.saturating_duration_since(Instant::now()).as_millis() as u32;
            let status=unsafe{WaitForMultipleObjects(2,wait.as_ptr(),0,ms)};
            if status==WAIT_OBJECT_0{continue;}
            ring.stop.store(1,Release);
            unsafe{SetEvent(self.pending.get());}
            return Err(if status==WAIT_TIMEOUT{io::ErrorKind::TimedOut}else{io::ErrorKind::BrokenPipe}.into());
        }
    }
}
impl Drop for Session {
    fn drop(&mut self){
        self.view.ring().stop.store(1,Release);
        unsafe{SetEvent(self.pending.get());}
        if unsafe{WaitForSingleObject(self.process.as_raw_handle(),600)}!=WAIT_OBJECT_0{
            let _=self.process.kill();
        }
        let _=self.process.wait();
    }
}

static BUS:LazyLock<Mutex<Weak<Session>>>=LazyLock::new(||Mutex::new(Weak::new()));

/// Let the settings reach the running output process. A new one asks for them itself.
#[cfg(feature="desktop")]
pub(crate) fn with_pad_process(change: impl FnOnce(&Child)) {
    let session = BUS.lock().ok().and_then(|bus| bus.upgrade());
    if let Some(session) = session { change(&session.process); }
}

#[cfg(feature="desktop")]
pub(super) fn write_timing(out: &mut Vec<u8>, time: u128) {
    if let Ok(last) = LAST_ATTACH.try_lock() {
        for (index, attempt) in last.iter().enumerate() {
            if let Some(attempt) = attempt { attempt.write(out, time, index); }
        }
    }
    let Some(bus) = BUS.try_lock().ok().and_then(|b| b.upgrade()) else { return; };
    let ring = bus.view.ring();
    let d = &ring.delivery;
    let flags = d.scheduling.load(Relaxed);
    let read = ring.read.load(Acquire);
    let pending = ring.write.load(Acquire).wrapping_sub(read).min(SIZE as u32);
    writeln!(out, "uptime_ms={time} output.vigem priority={} high_qos={} pending={pending} peak_pending={} max_queue_us={} max_delivery_us={} late_queue={} late_delivery={} coalesced={} late_us={LATE_US} sensor_updates={} max_sensor_to_driver_us={} late_sensor={}",
        flags & 1, (flags >> 1) & 1, d.peak_pending.load(Relaxed),
        d.queue_us.load(Relaxed), d.driver_us.load(Relaxed), d.late_queue.load(Relaxed),
        d.late_driver.load(Relaxed), d.skipped.load(Relaxed), d.timed.load(Relaxed),
        d.input_us.load(Relaxed), d.late_input.load(Relaxed)).unwrap();
}

// Unlike the session, this bounded record survives a failed first attach.
// No work is added to frame submission. Only the last attempt per pad is kept.
#[derive(Clone, Copy)]
struct AttachResult {
    stage: u32,
    error: Option<io::ErrorKind>,
    code: i32,
}
impl AttachResult {
    fn new(stage:u32, error:Option<&io::Error>) -> Self {
        Self { stage, error:error.map(io::Error::kind), code:error.and_then(io::Error::raw_os_error).unwrap_or(0) }
    }
    #[cfg(feature="desktop")]
    fn write(self, out:&mut Vec<u8>, time:u128, index:usize) {
        writeln!(out,"uptime_ms={time} output.vigem_attach pad={} stage={} success={} error={} kind={:?}",
            index+1, vigem::stage_name(self.stage), u8::from(self.error.is_none()), self.code, self.error).unwrap();
    }
}
static LAST_ATTACH:Mutex<[Option<AttachResult>;4]>=Mutex::new([None;4]);

pub struct Pad{session:Arc<Session>,slot:usize}
impl Pad {
    pub fn new(slot:usize)->io::Result<Self>{
        if slot>=4{return Err(io::ErrorKind::InvalidInput.into());}
        let mut stage=0;
        let result=Self::open(slot,&mut stage);
        if let Ok(mut last)=LAST_ATTACH.lock() {
            last[slot]=Some(AttachResult::new(stage,result.as_ref().err()));
        }
        result
    }
    fn open(slot:usize,stage:&mut u32)->io::Result<Self>{
        let mut latest=BUS.lock().map_err(|_|io::ErrorKind::Other)?;
        let session=if let Some(current)=latest.upgrade().filter(|s|s.alive()){current}
        else{
            #[cfg(not(test))]
            if !present(){*stage=vigem::ENUMERATE;return Err(io::ErrorKind::NotFound.into());}
            let current=Arc::new(Session::start()?);
            *latest=Arc::downgrade(&current);
            current
        };
        let progress = &session.view.ring().attach_stage[slot];
        progress.store(0,Release);
        let result = session.transact(slot,ATTACH);
        *stage = progress.load(Acquire);
        result?;
        Ok(Self{session,slot})
    }
    pub fn submit_at(&mut self,frame:&Frame,sample:Option<Instant>)->io::Result<()>{
        if self.session.view.ring().status[self.slot].load(Acquire)!=READY{return Err(io::ErrorKind::NotConnected.into());}
        self.session.push_at(self.slot,UPDATE,encode(frame),sample)?;
        Ok(())
    }
    #[cfg(feature="desktop")]
    pub(super) fn healthy(&self)->bool{
        self.session.alive() && self.session.view.ring().status[self.slot].load(Acquire)==READY
    }
}
impl Drop for Pad{
    fn drop(&mut self){
        if self.session.alive(){let _=self.session.transact(self.slot,DETACH);}
    }
}

pub(crate) fn pad_child()->io::Result<()>{
    let mut pipe=io::stdin().lock();
    let mut word=[0;4];
    pipe.read_exact(&mut word)?;
    if u32::from_le_bytes(word)!=MAGIC{return Err(io::ErrorKind::InvalidData.into());}
    let mut handle=||{
        let mut bytes=[0;size_of::<usize>()];
        pipe.read_exact(&mut bytes)?;
        // SAFETY: the only parent protocol supplies three owned duplicates
        // in this process. An invalid handle cannot open a driver.
        unsafe{Handle::take(usize::from_le_bytes(bytes) as HANDLE)}
    };
    let (section,pending,done)=(handle()?,handle()?,handle()?);
    drop(pipe);
    let view=View::open(&section)?;
    let ring=view.ring();
    if ring.version.load(Acquire)!=MAGIC{return Err(io::ErrorKind::InvalidData.into());}
    // Plug and unplug can block on PnP. They must never serialize input
    // for the pads already in use. The parent holds the control lock until
    // the driver finishes, and cannot submit for a slot until ATTACH returns.
    #[cfg(not(test))]
    type Target=vigem::Target;
    #[cfg(test)]
    struct Target;
    let pads:[Mutex<Option<Target>>;4]=std::array::from_fn(|_|Mutex::new(None));
    enum Work {
        Request(u32),
        Retire(Target),
    }
    // One serialized parent request plus at most one failed target per
    // slot. Reattaching the slot goes through this same ordered queue.
    let (control, jobs) = std::sync::mpsc::sync_channel::<(usize, Work)>(1 + pads.len());
    ring.delivery.scheduling.store(crate::os::prioritize_input(), Release);
    std::thread::scope(|scope| {
        let slots=&pads;
        let done=&done;
        std::thread::Builder::new().name("halljoy-pad-control".into()).spawn_scoped(scope, move || {
            for (index,job) in jobs {
                let op = match job {
                    Work::Request(op) => op,
                    Work::Retire(_failed) => {
                        // Only the destructor sends the final neutral/unplug.
                        // Do not touch the status or signal a parent request.
                        #[cfg(test)]
                        hold_test_control(ring,index);
                        continue;
                    }
                };
                let result = (|| {
                    let mut pad=slots[index].lock().map_err(|_|io::ErrorKind::Other)?;
                    #[cfg(test)]
                    hold_test_control(ring,index);
                    match op {
                        ATTACH if pad.is_none() => {
                            #[cfg(not(test))]
                            let target=vigem::Target::new(&ring.attach_stage[index])?;
                            #[cfg(test)]
                            let target=Target;
                            *pad=Some(target);
                        }
                        DETACH=>*pad=None,
                        _=>return Err(io::ErrorKind::InvalidInput.into()),
                    }
                    Ok(pad.is_some())
                })();
                ring.publish_status(index,result);
                ring.control_done.store(1,Release);
                unsafe{SetEvent(done.get());}
            }
        })?;
        // Drop the sender before the scoped join, including on an error.
        let control=control;
        while ring.stop.load(Acquire)==0 {
            if unsafe{WaitForSingleObject(pending.get(),INFINITE)}!=WAIT_OBJECT_0{return Err(io::Error::last_os_error());}
            ring.consume(|index,op,frame|{
                if op!=UPDATE {
                    control.try_send((index,Work::Request(op))).map_err(|_|io::ErrorKind::BrokenPipe)?;
                    return Ok(false);
                }
                // A slot cannot be attached/detached during its own update.
                // Never wait on driver lifecycle work in the update path.
                let mut pad=pads[index].try_lock().map_err(|_|io::ErrorKind::WouldBlock)?;
                let target=pad.as_mut().ok_or(io::ErrorKind::NotConnected)?;
                #[cfg(not(test))]
                let result = target.send(frame);
                #[cfg(test)]
                let result = {
                    let _=target;
                    if frame[0] == 0xff {
                        Err(io::Error::from_raw_os_error(ERROR_GEN_FAILURE as i32))
                    } else {
                        assert!(frame[0]==0x10 || frame==[0;12]);
                        ring.delivered[index].fetch_add(1,Release);
                        Ok(())
                    }
                };
                if let Err(error) = result {
                    let failed = pad.take().ok_or(io::ErrorKind::NotConnected)?;
                    // Dropping here would run up to two more driver waits
                    // in the delivery path for all four virtual gamepads.
                    control.try_send((index, Work::Retire(failed)))
                        .map_err(|_| io::ErrorKind::BrokenPipe)?;
                    return Err(error);
                }
                Ok(true)
            })?;
        }
        Ok(())
    })
}

#[cfg(test)]
fn hold_test_control(ring:&Ring,index:usize) {
    if ring.hold_control.compare_exchange(index as u32+1, 100, Release, Relaxed).is_ok() {
        let until = Instant::now()+Duration::from_secs(3);
        while ring.hold_control.load(Acquire)==100 && Instant::now()<until {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

#[cfg(test)]
mod tests{
    use super::*;

    fn wait_for(value:&AtomicU32, expected:u32) -> bool {
        let until = Instant::now()+Duration::from_secs(1);
        while Instant::now()<until && value.load(Acquire)!=expected {
            std::thread::sleep(Duration::from_millis(1));
        }
        value.load(Acquire)==expected
    }

    #[test]
    fn failed_pad_cleanup_cannot_hold_another_stick() -> io::Result<()> {
        let session = Session::start()?;
        let ring = session.view.ring();
        session.transact(0, ATTACH)?;
        session.transact(1, ATTACH)?;
        let mut active = [0;12];
        active[0] = 0x10;
        session.push_at(0, UPDATE, active, None)?;
        assert!(wait_for(&ring.delivered[0], 1));
        ring.hold_control.store(2, Release);
        session.push_at(1, UPDATE, [0xff;12], None)?;
        assert!(wait_for(&ring.hold_control, 100));
        session.push_at(0, UPDATE, [0;12], None)?;
        let released = wait_for(&ring.delivered[0], 2);
        let failed = ring.status[1].load(Acquire);
        ring.hold_control.store(0, Release);
        assert!(released, "neutral update waited for the other target destructor");
        assert_eq!(failed, ERROR_GEN_FAILURE);
        // Detach remains a barrier before the next attach of this same slot.
        session.transact(1, DETACH)?;
        session.transact(1, ATTACH)?;
        session.push_at(1, UPDATE, active, None)?;
        assert!(wait_for(&ring.delivered[1], 1));
        session.transact(1, DETACH)?;
        session.transact(0, DETACH)
    }

    #[test]
    fn another_pad_waiting_on_the_driver_cannot_delay_a_release() -> io::Result<()> {
        let session=Session::start()?;
        let ring=session.view.ring();
        session.transact(0,ATTACH)?;
        for (i,op) in [ATTACH,DETACH].into_iter().enumerate() {
            let mut active=[0u8;12];active[0]=0x10;
            session.push_at(0,UPDATE,active,None)?;
            let count=i as u32*2+1;
            assert!(wait_for(&ring.delivered[0],count));
            ring.hold_control.store(2,Release);
            std::thread::scope(|scope| -> io::Result<()> {
                let pending = scope.spawn(||session.transact(1,op));
                assert!(wait_for(&ring.hold_control,100));
                session.push_at(0,UPDATE,[0;12],None)?;
                let released=wait_for(&ring.delivered[0],count+1);
                let still_waiting=!pending.is_finished();
                ring.hold_control.store(0,Release);
                assert!(released,"release queued behind control {op}");
                assert!(still_waiting,"control returned before driver completion");
                pending.join().unwrap()
            })?;
        }
        session.transact(0,DETACH)?;
        Ok(())
    }

    #[test]
    #[ignore="invoked by ipc_uses_one_child_for_four_pads"]
    fn child_process(){pad_child().unwrap();}
    #[cfg(feature="desktop")]
    #[test]
    fn attach_error_record_is_independent_of_the_session() {
        let error=io::Error::from_raw_os_error(87);
        let mut out=Vec::new();
        AttachResult::new(0,Some(&error)).write(&mut out,7442,0);
        let line=String::from_utf8(out).unwrap();
        assert!(line.contains("output.vigem_attach pad=1 stage=ipc success=0 error=87"));
        assert!(!line.contains("serial"));
    }
    #[test]
    fn ipc_uses_one_child_for_four_pads()->io::Result<()>{
        let mut pads=(0..4).map(Pad::new).collect::<io::Result<Vec<_>>>()?;
        for pad in &mut pads{
            let mut frame=Frame::default();frame.buttons=1<<7;
            pad.submit_at(&frame,Some(Instant::now()))?;
        }
        let session=pads[0].session.clone();
        assert!(pads.iter().all(|p|Arc::ptr_eq(&session,&p.session)));
        drop(pads);
        assert!(session.alive());
        let priority = session.view.ring().delivery.scheduling.load(Acquire) & 1;
        if std::env::var_os("HALLJOY_BUILD_CPU_JOB").is_none() { assert_eq!(priority, 1); }
        #[cfg(feature="desktop")]
        {
            let mut log = Vec::new();
            write_timing(&mut log, 17);
            let log = String::from_utf8(log).unwrap();
            assert!(log.contains(&format!("output.vigem priority={priority}")));
            for index in 1..=4 {
                assert!(log.contains(&format!("output.vigem_attach pad={index} stage=ipc success=1 error=0")));
            }
        }
        assert!(session.view.ring().status.iter().all(|v|v.load(Acquire)==0));
        Ok(())
    }
    #[test]
    fn xusb_report_uses_asymmetric_axes_and_trigger_endpoints(){
        let frame=Frame{buttons:1|4,axes:[i16::MIN,i16::MAX,-1,1],triggers:[0,255]};
        assert_eq!(encode(&frame),[0,0x50,0,255,0,128,255,127,255,255,1,0]);
    }
    #[test]
    fn stalled_queue_returns_capacity_and_retains_every_fresh_sample() {
        for slot in 0..4 {
            let q: Ring = unsafe { std::mem::zeroed() };
            for i in 0..SIZE {
                let frame = Frame { axes:[(i+1) as i16,0,0,0], ..Default::default() };
                q.push(slot,UPDATE,encode(&frame)).unwrap();
                let old = i < SIZE - 3;
                q.slots[i][4].store(5u32.wrapping_sub(if old { LATE_US } else { 2 }), Relaxed);
                q.slots[i][5].store(if old { 0 } else { 11 }, Relaxed);
            }
            let mut seen = Vec::new();
            q.consume_at(|| 5, |id,_,f| {
                assert_eq!(id,slot);
                seen.push(i16::from_le_bytes([f[4],f[5]]));
                if seen.len() == 2 {
                    assert_eq!(q.read.load(Acquire), SIZE as u32 - 3);
                    q.push(slot,UPDATE,[0;12]).unwrap();
                    q.push(slot,UPDATE,[0;12]).unwrap();
                }
                Ok(true)
            }).unwrap();
            let last = SIZE as i16;
            assert_eq!(seen, [1,last-2,last-1,last,0,0]);
            assert_eq!(q.delivery.timed.load(Relaxed), 3);
            assert_eq!(q.delivery.input_us.load(Relaxed), 12);
        }
    }

    #[test]
    fn delayed_stick_preserves_extrema_releases_and_short_taps() {
        let q: Ring = unsafe { std::mem::zeroed() };
        for age in [0u32, LATE_US - 1, LATE_US, 80_000] {
            q.read.store(u32::MAX - 2, Relaxed);
            q.write.store(u32::MAX - 2, Relaxed);
            let input = [1,100,200,300,120,0,-1,-50,-100,0,500,0];
            for x in input {
                let frame = Frame { axes:[x,0,0,0], ..Default::default() };
                let n = q.push(0,UPDATE,encode(&frame)).unwrap().wrapping_sub(1);
                q.slots[n as usize % SIZE][4].store(3u32.wrapping_sub(age),Relaxed);
            }
            let mut seen = Vec::new();
            q.consume_at(|| 3, |_,_,f| {
                seen.push(i16::from_le_bytes([f[4],f[5]]));
                Ok(true)
            }).unwrap();
            if age < LATE_US { assert_eq!(seen, input); }
            else { assert_eq!(seen, [1,300,0,-1,-100,0,500,0]); }
            assert_eq!(q.delivery.queue_us.load(Relaxed), age);
        }
        assert_eq!(q.delivery.skipped.load(Relaxed), 8);
    }

    #[test]
    fn delayed_writer_respects_control_barriers_and_pad_boundaries() {
        let q: Ring = unsafe { std::mem::zeroed() };
        let rows = [(0,UPDATE,1),(0,UPDATE,2),(0,UPDATE,3),(1,UPDATE,4),
                    (1,UPDATE,5),(1,DETACH,0),(1,ATTACH,0),(1,UPDATE,6),(1,UPDATE,0)];
        for (i,(slot,op,x)) in rows.into_iter().enumerate() {
            let mut f = [0;12]; f[2] = x;
            q.push(slot,op,f).unwrap();
            q.slots[i][4].store(0, Relaxed);
        }
        let mut seen = Vec::new();
        let mut dispatched = 0;
        let time = std::cell::Cell::new(0u32);
        q.consume_at(|| time.get(), |slot,op,f| {
            if op!=UPDATE { dispatched+=1; }
            seen.push((slot,op,f[2]));
            if seen.len() == 1 { time.set(32_000); }
            Ok(true)
        }).unwrap();
        let mut expected = rows.to_vec();
        expected.remove(1);
        assert_eq!(seen, expected);
        assert_eq!(dispatched, 2);
        assert_eq!(q.delivery.driver_us.load(Relaxed), 32_000);
        assert_eq!(q.delivery.late_driver.load(Relaxed), 1);
        assert_eq!(q.delivery.peak_pending.load(Relaxed), rows.len() as u32);
    }

    #[test]
    fn a_turn_button_or_sign_change_is_never_an_interior_sample() {
        let f = |x,y,b| encode(&Frame { axes:[x,y,0,0], buttons:b, ..Default::default() });
        let (a,c) = (f(1,0,0), f(3,0,0));
        assert!(interior(&a,&f(2,0,0),&c));
        assert!(!interior(&a,&f(2,1,0),&c));
        assert!(!interior(&a,&f(2,0,1),&c));
        assert!(!interior(&f(-20,0,0),&a,&c));
        assert!(!interior(&f(-20,0,0),&f(0,0,0),&c));
    }

    #[test]
    fn bounded_queue_retains_edges_and_fails_closed_on_overflow(){
        let q:Ring=unsafe{std::mem::zeroed()};
        q.write.store(u32::MAX-1,Relaxed);q.read.store(u32::MAX-1,Relaxed);
        for n in 0..SIZE{q.push(0,UPDATE,[n as u8;12]).unwrap();}
        let mut seen=0;
        q.consume(|_,_,frame|{assert_eq!(frame,[seen as u8;12]);seen+=1;Ok(true)}).unwrap();
        assert_eq!(seen,SIZE);
        for n in 0..SIZE{q.push(0,UPDATE,[n as u8;12]).unwrap();}
        assert_eq!(q.push(0,UPDATE,[0;12]).unwrap_err().kind(),io::ErrorKind::WouldBlock);
        assert_ne!(q.stop.load(Acquire),0);
    }
}
