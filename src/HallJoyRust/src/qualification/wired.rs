//! Simulate paired FFFF feature and interrupt collections with deterministic
//! disconnects, races and an independent virtual clock. No real device I/O.
use super::*;
use crate::qualification::{Trace,Receipt,ensure};
use crate::descriptor::{reports,HATOR_CONTROL,HATOR_TRAVEL};
use womier::{Evidence,Source};

#[derive(Clone,Copy,Debug,PartialEq)]
enum Case{
    Factory,DefaultScale,Missing,Sparse,Duplicate,Unbound,Malformed,Unknown,Remap,
    FullMatrix,UnusedSlot,TmrLegacy,TmrUsb,TmrRecovery,Extra,Mixed,Partial,Canonical,Short,Padded,LostDeltas,Fallback,ReleaseTrace,
    OtherBoard,Identity,Scale,NoScale,Control,InputOpen,Denied,ControlClaim,
    InputClaim,Enable,Cancel,BadTravel,PagesOnly,PagesLost,PagesInvalid,
}
use Case::*;
const BASE:[Case;7]=[Factory,DefaultScale,Missing,Sparse,Duplicate,Unbound,Malformed];
const FAIL:[Case;9]=[OtherBoard,Identity,Scale,Control,InputOpen,ControlClaim,InputClaim,Enable,Cancel];

fn model(board:u32)->io::Result<&'static WiredProfile>{
    let usb=match board{
        2494|3098=>(0x046a,0x012d),
        2306|2387|4226|2247|2536|2679|2949=>(0x3151,0x5030),
        4158|4088|3779|3800|3951|3964|4060=>(0x38ee,1),
        4211|4212=>(0x38ee,0x40),
        4175|4248|4325=>(0x39ab,0x9016),
        2729=>(0x3151,0x502c),2807=>(0x3151,0x502f),
        2381|2782=>(0x3151,0x502d),3669|3934|3719=>(0x3151,0x5029),
        2853|2856|2876|2919|2920=>(0x379a,0x1803),
        _=>return Err(io::ErrorKind::NotFound.into())
    };
    let p=wired_profile(board,usb.0,usb.1).ok_or(io::ErrorKind::NotFound)?;
    ensure(p.board==board&&p.layout.is_some()&&p.keys[14]==26&&p.keys[9]==4,"wired factory proof")?;
    Ok(p)
}
struct Replay{
    p:&'static WiredProfile,c:Case,wire:Wire,
    time:Duration,ticks:usize,stop:bool,
    proof:bool,controls:Vec<u8>,finished:bool,
    page:Option<u8>,requests:usize,first_pages:usize,newer:bool,
    observations:Vec<Evidence>,
    events:Vec<WiredEvent>, queried_enum:bool,
}
impl Replay{
    fn new(p:&'static WiredProfile,c:Case)->Self{
        let mut wire=Wire{vendor:p.vendor as u16,product:p.product as u16,
            alternate_input:matches!(c,Short|Padded)};
        if p.board==3719&&c!=Canonical{wire.vendor=0x39ab;wire.product=0x9016;}
        if matches!(p.board,2853|2856){wire.product=0x1809;}
        Self{p,c,wire,time:Duration::ZERO,ticks:0,stop:false,proof:false,controls:vec![],
            finished:false,page:None,requests:0,first_pages:0,newer:false,observations:vec![],events:vec![],queried_enum:false}
    }
    fn version(&self)->u16{
        match self.c{
            Scale if self.p.board==3800=>0xffff,
            _ if matches!(self.p.board,2494|3098) && self.c!=Scale=>
                if self.c==DefaultScale {0x0500} else {0x0321},
            DefaultScale if self.p.board==3800=>0x0300,
            TmrLegacy=>0x02ff,
            Scale=>0,
            DefaultScale if self.p.vendor==0x39ab=>0x0200,
            _ if self.p.board==2782 && self.c!=DefaultScale=>0x0504,
            _ if self.p.board==4226=>0x0400,
            _=>0x0502
        }
    }
    fn units(&self)->u32{
        if matches!(self.p.board,2494|3098) && self.c!=DefaultScale{return 100;}
        if self.c==TmrLegacy{return 10;}
        if self.c==DefaultScale{
            if self.p.vendor==0x39ab{10}
            else if self.p.board==4226||(self.p.vendor==0x38ee&&self.p.product==1&&self.p.board!=4158){100}
            else{200}
        }else{200}
    }
    fn max(&self)->u16{(self.units()*self.p.range_um/1000) as u16}
    fn assignment(&self,key:u16)->u16{
        match self.c{
            Extra if key==0=>132,
            Duplicate|Padded=>4,
            Unbound|Unknown=>0,
            Sparse if key!=26=>0,
            Remap|Sparse if key==26=>16,
            Mixed if key==26=>0,
            _=>key
        }
    }
    fn delta(&self,slot:u8,value:u16)->Input{
        let mut packet=[0;MAX_TRAVEL];
        packet[..2].copy_from_slice(&[5,0x1b]);
        packet[2..4].copy_from_slice(&value.to_le_bytes());
        packet[4]=slot;
        Input::Travel(packet,match self.c{Short=>5,Padded=>65,_=>32})
    }
}
impl Transport for Replay{
    fn has_interrupt(&self) -> bool { !matches!(self.c, PagesOnly | PagesLost | PagesInvalid) }
    fn wired(&mut self, event:WiredEvent){self.events.push(event);}
    fn wire(&self)->Wire{self.wire}
    fn exchange(&mut self,r:Report)->io::Result<Report>{
        ensure(r[0]==0&&r[1..9].iter().fold(0u8,|a,&b|a.wrapping_add(b))==255&&self.controls.is_empty(),"wired query framing")?;
        let mut a=[0;65];
        a[1]=r[1];
        match r[1]{
            0x8f=>{
                let board=if self.c==OtherBoard{0xfefe0000}else{self.p.board};
                a[2..6].copy_from_slice(&board.to_le_bytes());
                let usb=if self.p.board==3800 && self.c==DefaultScale {0x0500} else {self.version()};
                a[8..10].copy_from_slice(&usb.to_le_bytes());
                if self.c==Identity{a[1]=0;}
                if self.c==Cancel{self.stop=true;}
                self.proof=true;
            }
            0xe5 if !self.has_interrupt() => {
                let step = self.requests;
                self.requests += 1;
                ensure(self.proof && r[2..5] == [0xfe, 1, (step % 4) as u8] &&
                    r[9..].iter().all(|&b| b == 0xff), "MX 8.2 E5 order")?;
                if step == 4 && self.c == PagesLost { return Err(io::ErrorKind::BrokenPipe.into()); }
                if self.c == PagesInvalid { return Ok([0xff; 65]); }
                a.fill(0);
                // One full neutral sweep on a valid device must select its layout
                // without waiting for the user to physically press a key.
                let start = if self.c == PagesOnly { 4 } else { 0 };
                if step == start { a[29..31].copy_from_slice(&150u16.to_le_bytes()); }
                if step == start + 3 { a[11..13].copy_from_slice(&300u16.to_le_bytes()); }
                if step == start + 8 { self.stop = true; }
            }
            0x80 if !self.has_interrupt() => {} // v321 uses the revision in 8F
            0x80 if self.c==TmrUsb=>return Err(io::ErrorKind::TimedOut.into()),
            0x80=>a[2..4].copy_from_slice(&self.version().to_le_bytes()),
            0xe6=>{
                self.queried_enum=true;
                if matches!(self.c,DefaultScale|NoScale){return Err(io::ErrorKind::TimedOut.into());}
                // Tester 0504: no E6 precision marker. Use version scaling.
                if self.p.board==2782 && self.c!=Scale {return Ok(a);}
                a[2]=0xaa;a[3]=if self.c==Scale{10}else{1};
            }
            0x84=>{
                if matches!(self.c,Missing|Short){return Err(io::ErrorKind::TimedOut.into());}
                a[2]=2;
            }
            0x8a=>{
                a[1]=0; // raw assignment matrix, no command prefix
                ensure(r[2]==2&&r[4]<8,"wired map bank")?;
                if r[4]==5&&self.c==Partial{return Err(io::ErrorKind::TimedOut.into());}
                for (i,s) in a[1..].chunks_exact_mut(4).enumerate(){
                    let key=self.p.keys[16*r[4] as usize+i];
                    let assigned=self.assignment(key);
                    if self.c==Unknown||(self.c==Mixed&&key==26){s[0]=18;}
                    else if assigned==0x409{s[..2].copy_from_slice(&[10,1]);}
                    else if assigned==0x403{s.copy_from_slice(&[3,0,0x92,1]);}
                    else{s[2]=assigned as u8;}
                }
                if self.c==Malformed&&r[4]==6{a[1]=255;}
            }
            _=>return Err(io::ErrorKind::Unsupported.into())
        }
        Ok(a)
    }
    fn send(&mut self,r:Report)->io::Result<()>{
        let v=u8::from(self.controls.is_empty());
        ensure(self.proof&&r[..9]==[0,0x1b,v,0,0,0,0,0,0xe4-v]&&(v==1||self.finished),"wired start/stop order")?;
        self.controls.push(v);
        if self.c==Enable&&v==1{return Err(io::ErrorKind::TimedOut.into());}
        Ok(())
    }
    fn read(&mut self,wait:bool)->io::Result<Input>{
        if !wait{
            if std::mem::take(&mut self.newer){return Ok(self.delta(14,300));}
            return Ok(Input::Idle);
        }
        self.ticks+=1;
        self.time+=Duration::from_millis(10);
        if self.c==UnusedSlot {
            self.stop=self.ticks>2;
            let slot=if self.p.board==3098 {80} else if self.ticks==1 {10} else {75};
            return Ok(self.delta(slot, self.max()));
        }
        if self.c==BadTravel{
            self.stop=self.ticks>2;
            return Ok(self.delta(14,u16::MAX));
        }
        if matches!(self.c,ReleaseTrace|LostDeltas){
            self.stop=self.ticks>48;
            return Ok(Input::Idle);
        }
        if self.c==Fallback&&self.ticks<85{return Ok(Input::Idle);}
        let n=if self.c==Fallback{self.ticks-84}else{self.ticks};
        Ok(match n{
            1=>self.delta(14,0),
            2=>self.delta(14,self.max()/2),
            3=>self.delta(9,self.max()),
            4 if self.c==TmrRecovery=>Input::Idle,
            4=>self.delta(14,0),
            5=>self.delta(9,0),
            _ if self.c==FullMatrix=>{
                let Some((slot,_))=self.p.keys.iter().enumerate()
                    .filter(|&(_,key)|*key!=0).nth((n-6)/2) else {
                    self.stop=true;
                    return Ok(Input::Idle);
                };
                self.delta(slot as u8,if n%2==0 {self.max()} else {0})
            }
            _=>{self.stop=true;Input::Idle}
        })
    }
    fn elapsed(&self)->Duration{self.time}
    fn cancelled(&self)->bool{self.stop}
    fn request_depth_page(&mut self,r:Report)->io::Result<()>{
        ensure(self.page.is_none()&&r[..4]==[0,0xe5,0xfe,1]&&r[4]<4,"wired parallel page")?;
        self.page=Some(r[4]);self.requests+=1;
        Ok(())
    }
    fn take_depth_page(&mut self)->Option<io::Result<Report>>{
        if self.c==TmrRecovery && self.ticks==4 {
            if self.page.take()!=Some(0){return None;}
            // Page taken before A went down. Its newer event must win.
            return Some(Ok([0;65]));
        }
        if !matches!(self.c,LostDeltas|Fallback|ReleaseTrace){return None;}
        let page=self.page.take()?;
        if self.c==Fallback{return Some(Ok(self.wire.request(0xe5,0xfe,1,page)));}
        let mut reply=[0;65];
        if page==0{
            self.first_pages+=1;
            if self.first_pages>1&&self.ticks<29{
                reply[29..31].copy_from_slice(&400u16.to_le_bytes());
                reply[19..21].copy_from_slice(&800u16.to_le_bytes());
            }else if self.ticks>=29&&!self.newer&&self.first_pages<=11&&self.c==ReleaseTrace{
                self.newer=true;
            }
        }
        Some(Ok(reply))
    }
    fn finish_depth_reads(&mut self)->io::Result<()>{self.page=None;self.finished=true;Ok(())}
    fn reference(&mut self,d:&mut[bool;KEY_COUNT])->bool{
        d[26]=self.ticks<10;
        true
    }
    fn womier(&mut self,e:Evidence){self.observations.push(e);}
}

fn mx82_control_cases(r: &mut Receipt, board: u32) -> io::Result<()> {
    for case in [PagesOnly, PagesLost, PagesInvalid] {
        let p = model(board)?;
        let mut io = Replay::new(p, case);
        let mut trace = Trace::default();
        let mut selected = None;
        let mut points = Vec::new();
        let _pair = open_pair(|| false, || Ok(()), |_| Ok(()), |_| Ok(None),
            |_| Err(io::Error::other("no input collection")))?;
        let result = drive_with_layout(&mut io, |name, b| selected = Some((name, b)),
            |_| true, |d| {
                points.push((d[26], d[79]));
                trace.frame(d)
            });
        ensure(io.proof && io.controls.is_empty() && io.finished && !io.queried_enum
            && matches!(io.events.first(), Some(WiredEvent::ControlPages { .. })),
            "control-only MX 8.2 must not start or stop an interrupt stream")?;
        if case == PagesInvalid {
            r.refused(result.is_err() && points.is_empty() && selected.is_none(),
                "invalid E5 cannot establish input")?;
            continue;
        }
        ensure(selected == p.layout.map(|n| (n, board)) && trace.final_neutral,
            "MX 8.2 control-only automatic layout and neutral")?;
        if case == PagesOnly {
            result?;
            ensure(points == [(0., 0.), (0.5, 0.), (0.5, 1.), (0., 1.), (0., 0.)]
                && io.events.iter().filter(|&&e| e == WiredEvent::FirstSample).count() == 1
                && io.events.contains(&WiredEvent::Release),
                "publish the first valid E5 neutral once, then independent changes")?;
        } else {
            ensure(result.is_err() && points == [(0.5, 0.), (0.5, 1.), (0., 0.)],
                "lost E5 must clear both held keys")?;
            ensure(io.events.contains(&WiredEvent::ControlPageFailed {
                page: 0, kind: io::ErrorKind::BrokenPipe,
            }), "E5 transfer failure stage")?;
        }
        r.sample(&trace)?;
    }
    Ok(())
}

fn exercise(board:u32,c:Case,positive:bool,r:&mut Receipt)->io::Result<()>{
    use std::{cell::Cell,rc::Rc};
    let p=model(board)?;
    let mut wire=Replay::new(p,c);
    // Execute the same fail-closed paired open as the platform adapter.
    let lease=Rc::new(());
    let phase=Cell::new(0);
    let pair=open_pair(||false,||{
        phase.set(1);
        match c{Control=>Err(io::ErrorKind::NotFound.into()),Denied=>Err(io::ErrorKind::PermissionDenied.into()),_=>Ok(lease.clone())}
    },|_|{
        phase.set(2);if c==ControlClaim{Err(io::ErrorKind::WouldBlock.into())}else{Ok(())}
    },|_|{
        phase.set(3);if c==InputOpen{Err(io::ErrorKind::NotFound.into())}else{Ok(Some(lease.clone()))}
    },|_|{
        phase.set(4);if c==InputClaim{Err(io::ErrorKind::WouldBlock.into())}else{Ok(())}
    });
    let wanted=match c{Control|Denied=>1,ControlClaim=>2,InputOpen=>3,InputClaim=>4,_=>0};
    if wanted!=0{
        let err=pair.unwrap_err();
        let busy=matches!(c,ControlClaim|InputClaim|Denied);
        return r.refused(!positive&&phase.get()==wanted&&Rc::strong_count(&lease)==1&&
            busy==super::busy(&err)&&!wire.proof,"wired collection ownership");
    }
    let _keep=pair?;
    let mut tr=Trace::default();
    let mut chosen=None;
    let mut map=None;
    let mut independent=false;
    let mut corrected=false;
    let mut held=None;
    let mut matrix_frames=0;
    let mut pad=crate::Configuration {
        sides: [[0; crate::SIDE_CAPACITY]; crate::SIDE_COUNT],
        button_masks: [[0; crate::MASK_CHUNKS]; crate::BUTTON_COUNT],
        snappy_joystick: 0, last_key_priority: 0, sensitivity: 1.,
    };
    pad.sides[9][0]=26; // Tester profile: W on RT.
    let mut state=crate::State::default();
    let half=f32::from(wire.max()/2)/f32::from(wire.max());
    let result=drive_with_diagnostics(&mut wire,|name,board|chosen=Some((name,board)),
        |pairs|{map=Some(pairs.to_vec());true},
        |keys,classes|for (&k,class) in keys.iter().zip(classes){*class=u8::from(k==26)},
        |d|{
            if d[26]==0.&&d[4]==1.&&tr.peak>1{independent=true;}
            if held.is_none()&&d[26]==half&&d[4]==1.{held=Some(*d);}
            if c==FullMatrix {
                let frame=crate::build_frame(&pad,&crate::Input {
                    filtered:d, action_filtered:[None;crate::ACTION_COUNT],
                    button_thresholds:&[crate::DEFAULT_BUTTON_THRESHOLD;KEY_COUNT], mouse:None,
                },&mut state);
                let want=match tr.frames {
                    1|2=>128,
                    _ if tr.frames>=5 && d[26]==1.=>255,
                    _=>0,
                };
                ensure(frame.triggers[1]==want, "wired W to RT including chord and release")?;
            }
            if c==FullMatrix && tr.frames>=5 {
                let key=p.keys.iter().filter(|&&key|key!=0).nth(matrix_frames/2)
                    .ok_or(io::ErrorKind::InvalidData)?;
                ensure(d.iter().enumerate().all(|(i,&v)|
                    v==if matrix_frames%2==0 && i==*key as usize {1.} else {0.}),
                    "wired isolated switch and release")?;
                matrix_frames+=1;
            }
            if d[26]==0.375{corrected=true;}
            tr.frame(d)
        });
    if matches!(board,3800|2782|2494|3098) {
        if board!=2782 {ensure(!wire.queried_enum, "version scaling without E6")?;}
        if board==2782 && positive {ensure(wire.queried_enum,"TAC75 E6 and version fallback")?;}
        if c==FullMatrix {ensure(matrix_frames==2*p.keys.iter().filter(|&&key|key!=0).count(),"all switches and releases")?;}
        if positive {
            let expected = [
                WiredEvent::Subscribe { board, version:wire.version().into(),
                    units_per_mm:wire.units(), assignments:!matches!(c,Missing|Malformed|Partial) },
                WiredEvent::FirstSample, WiredEvent::Chord, WiredEvent::Release,
                WiredEvent::Cleanup { enabled:true, read_ok:true, stopped:true },
            ];
            ensure(wire.events==expected, "wired diagnostics and release")?;
        } else {
            ensure(match c {
                OtherBoard|Identity|Short=>matches!(wire.events[..],[WiredEvent::IdentityRejected{..}]),
                Scale=>matches!(wire.events[..],[WiredEvent::ScaleRejected{..}]),
                BadTravel|UnusedSlot=>matches!(wire.events[..],[WiredEvent::Subscribe{..},WiredEvent::InvalidSample{..},WiredEvent::Cleanup{stopped:true,..}]),
                Enable=>matches!(wire.events[..],[WiredEvent::Subscribe{..},WiredEvent::Cleanup{enabled:false,stopped:true,..}]),
                Cancel=>wire.events.is_empty(),
                _=>false,
            }, "wired refusal evidence")?;
        }
    }
    if !positive{
        return r.refused(chosen.is_none()&&tr.frames==0&&match c{
            BadTravel|UnusedSlot=>wire.finished&&wire.controls==[1,0]&&result.is_ok(),
            Enable=>wire.finished&&wire.controls==[1,0]&&result.is_err(),
            Cancel=>wire.stop&&wire.controls.is_empty(),
            _=>wire.controls.is_empty()&&result.is_err()
        },"wired refused before publication");
    }
    result?;
    ensure(wire.controls==[1,0]&&wire.finished&&wire.page.is_none()&&wire.stop,"wired cleanup")?;
    ensure(chosen==p.layout.map(|name|(name,board))&&tr.first_neutral,"wired auto layout")?;
    let chord=held.ok_or(io::ErrorKind::InvalidData)?;
    if !matches!(c,LostDeltas|ReleaseTrace){ensure(independent,"wired separate release")?;}
    let no_map=matches!(c,Missing|Short|Malformed|Partial);
    ensure(map.is_none()==no_map,"wired partial map escaped")?;
    if let Some(pairs)=map{
        ensure(pairs.len()==p.keys.iter().filter(|&&k|k!=0).count()&&pairs.iter().all(|&(k,v)|v==wire.assignment(k)),
            "wired active assignments")?;
        let out=crate::verified_layout::remap_depths(&chord,&pairs);
        ensure(match c{
            Padded|Duplicate=>out[4]==1.&&out[26]==0.,
            Unbound|Unknown=>out.iter().all(|&v|v==0.),
            Mixed=>out[26]==0.&&out[4]==1.,
            Remap|Sparse=>out[16]==half&&out[26]==0.,
            _=>out==chord
        },"wired mapped value")?;
    }
    if c==Fallback{
        ensure(wire.requests==3&&wire.observations.contains(&Evidence::StreamOnly)
            &&!wire.observations.contains(&Evidence::Online),"M68 failed table fallback")?;
    }
    if matches!(c,LostDeltas|ReleaseTrace){
        ensure(wire.observations.contains(&Evidence::Online)&&wire.observations.iter().any(|e|
            matches!(e,Evidence::Summary{presses:2,releases:2,..})),"M68 recovered chord")?;
        if c==ReleaseTrace{
            ensure(corrected&&wire.observations.iter().any(|e|matches!(e,
                Evidence::Release{hid:26,source:Source::Pending,age_us:120000..,at_up:400,..}))
                &&wire.observations.iter().any(|e|matches!(e,
                Evidence::Release{hid:26,source:Source::Table,raw:0,at_up:400,nonzero:1..,superseded:1..,zeros:2..,..})),
                "M68 pending and superseded release")?;
        }
    }
    r.sample(&tr)
}
fn reject_usb(r:&mut Receipt,board:u32,v:u32,p:u32)->io::Result<()>{
    r.refused(wired_profile(board,v,p).is_none(),"unexpected USB alias")
}
fn collection(r:&mut Receipt,jedel:bool)->io::Result<()>{
    let mut bad=HATOR_TRAVEL.to_vec();
    bad[4]=2;
    let wrong=reports(&bad).ok_or(io::ErrorKind::InvalidData)?;
    let ok=reports(HATOR_TRAVEL).ok_or(io::ErrorKind::InvalidData)?;
    r.refused(ok.rongyuan_input().is_some()&&wrong.rongyuan_input().is_none()
        &&(!jedel||wrong.jedel_input().is_none())&&reports(HATOR_CONTROL).is_some_and(|h|h.rongyuan_control(true)),
        "wrong wired stream collection")?;
    if jedel{
        let mut short=HATOR_TRAVEL.to_vec();
        let i=short.iter().position(|&v|v==0x95).unwrap()+1;
        for bytes in [4,64,3,65]{
            short[i]=bytes;
            ensure(reports(&short).and_then(|d|d.jedel_input()).is_some()==matches!(bytes,4|64),"KL166 report length")?;
        }
        r.refused(ok.jedel_input().is_some()&&crate::rongyuan::stream_sample(&[5,27,0,0],true).is_none(),"short alternate report")?;
    }
    Ok(())
}
fn cases(r:&mut Receipt,b:u32,good:&[Case],bad:&[Case])->io::Result<()>{
    for (list,success) in [(good,true),(bad,false)]{
        for &c in list{
            exercise(b,c,success,r).map_err(|e|io::Error::other(format!("wired {b} {c:?} {e}")))?;
        }
    }
    Ok(())
}
pub(crate) fn qualify(set:u32)->io::Result<Receipt>{
    let mut r=Receipt::default();
    match set{
        2247=>{
            for b in [2247,2536,2679,2949,4158,4211,4212]{cases(&mut r,b,&BASE,&FAIL)?;}
            reject_usb(&mut r,4211,0x3151,0x5030)?;
            r.record("revisions",7);
        }
        4226=>{
            cases(&mut r,set,&BASE,&FAIL)?;
            for (b,p) in [(4226,0x5029),(3591,0x5029),(4226,0x5038)]{reject_usb(&mut r,b,0x3151,p)?;}
        }
        2381=>{
            for b in [2381,2387]{cases(&mut r,b,&BASE,&FAIL)?;}
            for (b,v,p) in [(2381,0x3151,0x5030),(2387,0x3151,0x502d),(2381,0x30fa,0x502d),(2387,0x3151,0x5038)]{reject_usb(&mut r,b,v,p)?;}
            r.record("revisions",2);
        }
        3669=>{
            for b in [3669,3934]{
                cases(&mut r,b,&BASE,&FAIL)?;
                ensure(model(b)?.keys.iter().filter(|&&k|k!=0).count()==66,"HS65 geometry")?;
                for (v,p) in [(0x3151,0x5030),(0x30fa,0x5029),(0x3151,0x5038)]{reject_usb(&mut r,b,v,p)?;}
            }
            r.record("revisions",2);r.record("keys",66);
        }
        2494=>{
            use crate::rongyuan::{MX82_USB, MX82_ANSI, MX82_ISO, wired_usb_candidate};
            ensure(wired_usb_candidate(MX82_USB.0, MX82_USB.1)
                && !wired_usb_candidate(0x046a, 0x012f), "MX8.2 direct USB only")?;
            for (board,preset,count) in [(2494,MX82_ANSI,87),(3098,MX82_ISO,88)] {
                let p=model(board)?;
                let de=board==3098;
                ensure(p.layout==Some(preset) && p.range_um==3000
                    && p.keys.iter().filter(|&&key|key!=0).count()==count
                    && p.keys[10]==if de {100} else {0}
                    && p.keys[75]==if de {50} else {0}
                    && p.keys[80]==if de {0} else {49}
                    && p.keys[71]==0x409 && p.keys[81]==40 && p.keys[101]==79,
                    "MX8.2 factory matrix and preset")?;
                cases(&mut r,board,&BASE,&FAIL)?;
                cases(&mut r,board,&[FullMatrix,TmrUsb,TmrRecovery,Remap,Mixed,Unknown,Extra,Partial],
                    &[BadTravel,UnusedSlot,Short,Denied])?;
                mx82_control_cases(&mut r,board)?;
                reject_usb(&mut r,board,0x046a,0x012f)?;
                reject_usb(&mut r,board,0x3151,0x5030)?;
            }
            collection(&mut r,false)?;
            r.record("control_only",1);
            r.record("neutral_first",1);
            r.record("ansi_keys",87);
            r.record("iso_keys",88);
            r.record("rt_binding",1);
            r.record("page_recovery",1);
        }
        2782=>{
            let p=model(set)?;
            let common=wired_profile(2335,0x3151,0x502d).ok_or(io::ErrorKind::NotFound)?;
            ensure(crate::rongyuan::wired_usb_candidate(0x3151,0x502d)
                && p.layout==Some("Akko TAC75 HE RongYuan ANSI") && p.range_um==4000
                && p.keys.iter().filter(|&&k|k!=0).count()==83
                && p.keys==common.keys && p.layout!=common.layout
                && p.keys[65]==0x409 && p.keys[10]==0 && p.keys[75]==0,
                "TAC75 Common83_SG9015 and board-specific preset")?;
            cases(&mut r,set,&BASE,&FAIL)?;
            cases(&mut r,set,&[FullMatrix,Remap,Mixed,Unknown,Extra,Partial],
                &[BadTravel,UnusedSlot,Short,Denied])?;
            collection(&mut r,false)?;
            reject_usb(&mut r,set,0x3151,0x5030)?;
            reject_usb(&mut r,set,0x38ee,0x0016)?;
            r.record("keys",83);
            r.record("rt_binding",1);
            r.record("versions",2);
        }
        3800=>{
            let p=model(set)?;
            ensure(crate::rongyuan::wired_usb_candidate(0x38ee,1)
                && p.layout==Some("Akko 5075 V5 TMR ANSI") && p.range_um==3400
                && p.keys.iter().filter(|&&k|k!=0).count()==82
                && p.keys==model(3951)?.keys && p.layout!=model(3951)?.layout,
                "TMR matrix and preset")?;
            cases(&mut r,set,&BASE,&FAIL)?;
            cases(&mut r,set,&[TmrUsb,TmrLegacy,TmrRecovery,Remap,Mixed,Unknown,Extra,Partial],
                &[BadTravel,Short,Denied])?;
            collection(&mut r,false)?;
            reject_usb(&mut r,set,0x3151,0x5030)?;
            reject_usb(&mut r,3785,0x38ee,1)?;
            r.record("keys",82);
            r.record("version_scales",3);
            r.record("page_recovery",1);
        }
        2807|3779=>{
            cases(&mut r,set,&BASE,&FAIL)?;
            if set==3779{for b in [3951,3964,4060]{cases(&mut r,b,&[Factory],&[])?;}}
        }
        2306|4088|4175=>{
            for b in if set==4175{&[4248,4325][..]}else{&[]}{cases(&mut r,*b,&[Factory],&[])?;}
            cases(&mut r,set,&[Factory,DefaultScale,Missing,Partial,Duplicate,Unbound,if set==4175{Mixed}else{Remap}],&FAIL)?;
            cases(&mut r,set,&[],if set==4175{&[NoScale,BadTravel]}else{&[BadTravel]})?;
            reject_usb(&mut r,set,0x3151,0x5038)?;collection(&mut r,false)?;
        }
        2729=>{
            cases(&mut r,set,&[Factory,Short,Padded],&[OtherBoard,InputOpen,BadTravel])?;
            collection(&mut r,true)?;
        }
        2876=>{
            cases(&mut r,set,&[Factory,Missing],&[OtherBoard,InputOpen,BadTravel,Enable])?;
            for b in [2919,2920,2853,2856]{cases(&mut r,b,&[Factory],&[])?;}
            cases(&mut r,2856,&[Missing,Unbound,Duplicate,Remap],&[])?;
            collection(&mut r,false)?;
            reject_usb(&mut r,2876,0x3151,0x5030)?;reject_usb(&mut r,2856,0x379a,0x1804)?;
            r.record("uncertain_subscribe_cleanup",1);r.record("shared_catalog_parity",1);r.record("ultra_ansi",1);
        }
        3719=>{
            cases(&mut r,set,&[Factory,Canonical,Duplicate,Unbound,Sparse,Remap,Extra,Unknown,Missing,
                Partial,DefaultScale,LostDeltas,Fallback,ReleaseTrace],&FAIL)?;
            cases(&mut r,set,&[],&[Denied])?;
            collection(&mut r,false)?;
            for k in ["busy_telemetry","release_trace","table_zero_timing","depth_recovery",
                "stale_page_rejected","idle_restart","stream_fallback"]{r.record(k,1);}
            r.record("physical_channels",model(set)?.keys.iter().filter(|&&k|k!=0).count());
        }
        _=>return Err(io::ErrorKind::NotFound.into())
    }
    r.record("layout_auto",1);r.record("proof_to_subscribe",1);
    Ok(r)
}
#[test]fn wired_qualification(){
    let failures:Vec<_>=[2306,4088,4175,2729,2876,3719,2247,4226,2381,3669,2807,3779,3800,2782,2494]
        .into_iter().filter_map(|b|qualify(b).err()).collect();
    assert!(failures.is_empty(),"{failures:?}");
}
