//! A simulated receiver with one pending remote mailbox, separate local
//! response storage and a queue of interrupt deltas.
use super::*;
use crate::qualification::{Receipt,Trace,ensure};
use crate::rongyuan_stream::{Wire,MAX_TRAVEL};
use std::{cell::Cell,collections::VecDeque};

#[derive(Clone,Copy,PartialEq,Debug)]
enum Case{
    Standard,NoMark,Malformed,Delayed,Table,Optional,Full,Restart,
    Drain,Abandoned,Long,Unprimed,Foreign,Offline,Boot,BadStatus,Cancel,
    Early,Short,Invalid,Zero,Repair,Hold,Newer,SlowF7,SlowFc,
    SlowMark,Version,Precision,Identical,LikeF7,LikeF0,Blank,Late,
    Stale,NoEcho,Pending,Echo,ReadyZero,FcZero,NewerLate,AllLate,Mailbox,ProgressFields,
    LostPage,RacingPage,ChangedBoard,LostAgain,BusyPage,
    NoReady,Corrupt,NoFc,ControlIo,CancelSend,CancelLate,LateBad,MissingVersion,Legacy,
    SlowIdentity,IdentityInGap,RetryIdentity,SilentRadio,CancelRetry,BusyRadio,StaleRadio,
}
use Case::*;
struct Receiver{
    id:(u16,u16),model:&'static WiredProfile,board:u32,c:Case,now:Cell<Duration>,
    output:Report,inbox:Option<Report>,queued:Option<(usize,Report)>,
    input:VecDeque<Input>,progress:Vec<Progress>,history:Vec<u8>,next:Duration,
    reading:u8,stop:bool,reads:usize,gets:usize,first:bool,opened:bool,closed:bool,
    enabled_at:Option<usize>,delayed:bool,overwrite:bool,
    pending_status:usize,first_tags:Vec<u8>,pages:Vec<u8>,racing:Option<Report>
}
impl Receiver{
    fn new(b:u32,c:Case)->io::Result<Self>{
        let id=match b{2463|2600|2785=>(0x3151,0x5026),2306=>(0x3151,0x502b),2807|4226|3365|3793=>(0x3151,0x5038),_=>(0x379a,0x1804)};
        let model=profile(id,b).ok_or(io::ErrorKind::NotFound)?;
        let mut output=[0;65];
        if matches!(c,Stale|Abandoned|StaleRadio){output[1]=0xf0;output[8]=0x81;}
        let inbox = (c == StaleRadio).then(|| {
            let mut old = [0; 65];
            old[1] = 0x8f;
            old[2..6].copy_from_slice(&0x7fffu32.to_le_bytes());
            old
        });
        Ok(Self{id,model,c,now:Cell::new(Duration::ZERO),board:b,output,inbox,
           queued:None,input:Default::default(),progress:vec![],history:vec![],next:Duration::ZERO,reading:0,
           stop:c==Early,reads:0,gets:0,first:true,opened:false,closed:false,
           enabled_at:None,delayed:false,overwrite:false,pending_status:0,
           first_tags:vec![],pages:vec![],racing:None})
    }
    fn delta(&mut self,key:u8,depth:u16){
        let [l,h]=depth.to_le_bytes();
        let mut bytes=[0;MAX_TRAVEL];
        bytes[..5].copy_from_slice(&[5,0x1b,l,h,key]);
        self.input.push_back(Input::Travel(bytes,32));
    }
    fn table_only(&self)->bool{
        matches!(self.c,Table|Full|Invalid|Corrupt|NoReady|NoFc|LateBad|Identical|LikeF7|LikeF0|Blank|AllLate)
            ||self.id.0==0x379a
    }
    fn units(&self)->u16{
        if self.board==2807 {
            return match self.c { Legacy=>10, Optional|Version=>200, _=>100 };
        }
        if self.c==Precision{1000}else if self.c==Optional&&self.board!=4226{200}else{100}
    }
    fn maximum(&self)->u16{(self.model.range_um*self.units() as u32/1000) as u16}
    fn slow(&mut self,n:usize,answer:Report){
        if n==0{self.output=answer;}
        else{self.delayed=true;self.queued=Some((n,answer));}
    }
    fn table(&mut self,r:&Report)->io::Result<Report>{
        self.reads+=1;
        self.pages.push(r[4]);
        ensure(r[2..4]==[0xfe,1]&&r[4]<4,"RF page framing")?;
        let mut a=[0;65];
        let page=r[4] as usize;
        let m=self.maximum();
        
        if matches!(self.c,Malformed|Invalid|Corrupt|LateBad){a[1..].fill(255);return Ok(a);}
        if matches!(self.c,LikeF7|LikeF0|Blank)&&self.reads<=4{
            if self.c==LikeF7{a[1]=1;a[6]=1;a[7]=1;}
            if self.c==LikeF0{a[1]=0xf0;a[8]=2;}
            return Ok(a);
        }
        if self.table_only(){
            if self.reads<=4||matches!(self.c,LikeF7|LikeF0|Blank)&&self.reads<=8{
                for (slot,b) in a[1..].chunks_exact_mut(2).enumerate(){
                    let idx=slot+page*32;
                    if self.model.keys[idx]!=0||self.c==Identical{
                        b.copy_from_slice(&m.to_le_bytes());
                    }
                }
            }
        }else if self.opened{
            if matches!(self.c,Hold|Repair)&&self.reads<=8&&page==0{
                a[29..31].copy_from_slice(&(m/2).to_le_bytes());
                a[19..21].copy_from_slice(&m.to_le_bytes());
            }
            if matches!(self.c,Newer|NewerLate)&&self.reads==5{
                self.delta(14,m/4);
            }
        }
        if self.c==NoReady{self.pending_status=usize::MAX;}
        else if self.reads==5&&matches!(self.c,ReadyZero|ProgressFields){
            self.pending_status=215;
            self.delayed=true;
        }
        Ok(a)
    }
    fn dispatch(&mut self,r:Report)->io::Result<()>{
        let cmd=r[1];
        // No other SET may cross the 3151 command handoff or a pending FC.
        let too_soon=self.elapsed()<self.next||self.queued.is_some();
        if too_soon{self.overwrite=true;return Err(io::ErrorKind::WouldBlock.into());}
        if self.id.0==0x3151&&!matches!(cmd,0xf0|0xf7|0xfc){
            self.next=self.elapsed()+HANDOFF;
        }
        self.history.push(cmd);
        ensure(self.history.len()<12000,"RF runaway")?;
        let mut a=[0;65];
        match cmd{
            0xf0=>{
                let missing=matches!(self.c,NoMark|NoEcho|Echo);
                if self.first_tags.len()<2{self.first_tags.push(r[8]);}
                if missing{if self.c==Echo{self.output=r;}else if self.c==NoEcho{self.output=[0;65];self.output[1]=0xf0;}return Ok(());}
                a[1]=cmd;a[8]=r[8];
                let lag=if self.c==SlowMark&&!self.delayed{19}else{0};
                self.slow(lag,a);
            }
            0xf7=>{
                a[1]=u8::from(self.inbox.is_some());
                if self.pending_status!=0{
                    a[1]=0;self.pending_status-=1;
                    if self.c==NoReady&&self.elapsed()>=Duration::from_millis(400){self.stop=true;}
                }
                a[6]=u8::from(!(self.c==BusyPage&&self.reads==7)
                    && !(self.c==BusyRadio && self.reading==0x8f));
                a[7]=match self.c{Offline=>2,BadStatus=>7,_=>1};
                a[9]=u8::from(self.c==Boot);
                let lag=if matches!(self.c,Restart|SlowF7)&&!self.delayed{24}else{0};
                self.slow(lag,a);
                if self.c==Cancel&&self.reading==if self.board==2807{0x80}else{0xe6}{self.stop=true;}
            }
            0xf6=>ensure(r[2]==10,"RF link selection")?,
            0xfc=>{
                a=match self.racing.take() {
                    Some(late)=>late,
                    None=>self.inbox.take().ok_or(io::ErrorKind::InvalidData)?,
                };
                let lag=match (self.c,self.reading,self.reads){
                    (SlowFc,0x8f,_)=>12,(Delayed,0xe5,1)=>215,
                    (NewerLate,0xe5,5)=>620, // FC remains GET-only beyond recovery age.
                    (Late|FcZero|AllLate|CancelLate,0xe5,5)=>220,
                    (LateBad,0xe5,1)=>215,
                    (NoFc,0xe5,1)=>2300,
                    (Drain,0xe5,1)=>30,
                    _=>0
                };
                self.slow(lag,a);
                if self.reads>=13&&self.reading==0xe5{self.stop=true;}
                if matches!(self.c,Invalid|Corrupt|LateBad)&&self.reads>=4{self.stop=true;}
                if self.c==Malformed&&self.reads>=2{self.stop=true;}
            }
            0x1b=>{
                if r[2]==1{
                    ensure(!self.opened,"RF duplicate subscribe")?;
                    self.opened=true;self.enabled_at=Some(self.reads);
                    let m=self.maximum();
                    self.delta(14,0);self.delta(14,m/2);self.delta(9,m);
                    if !matches!(self.c,Repair|Hold|Newer|NewerLate|ReadyZero|FcZero|ProgressFields){
                        self.delta(14,0);self.delta(9,0);
                    }
                }else{self.closed=true;}
            }
            _=>{
                ensure(self.inbox.is_none(),"RF undrained remote reply")?;
                a[1]=cmd;
                match cmd{
                    0x8f=>{
                        if self.c==ControlIo{return Err(io::ErrorKind::BrokenPipe.into());}
                        if self.id.1 == 0x5026 {
                            ensure(r[8] == 0x70 && r[2..8] == [0; 6], "RF 8F checksum")?;
                            let sent = self.history.iter().filter(|&&op| op == 0x8f).count();
                            match self.c {
                                SlowIdentity => self.pending_status = 4,
                                IdentityInGap => self.pending_status = 7,
                                SilentRadio | BusyRadio | CancelRetry | RetryIdentity
                                    if self.c != RetryIdentity || sent < 3 => {
                                        self.reading = cmd;
                                        return Ok(());
                                    }
                                _ => {}
                            }
                        }
                        if self.opened && matches!(self.c,LostPage|RacingPage) {
                            // Newer stream value on page 2 must survive its reissue.
                            self.delta(66,self.maximum()/2);
                        }
                        if self.opened && self.c==RacingPage {
                            // Late page arrives just before the proof.
                            let mut stale=[0;65];
                            stale[1..3].copy_from_slice(&self.maximum().to_le_bytes());
                            self.racing=Some(stale);
                        }
                        let id=if self.c==Foreign || (self.opened && self.c==ChangedBoard){0x7fff}else{self.board};
                        a[2..6].copy_from_slice(&id.to_le_bytes());
                        if self.c!=MissingVersion {
                            a[8..10].copy_from_slice(&0x0501u16.to_le_bytes());
                        }
                        if self.c==CancelSend{self.stop=true;}
                    }
                    0x80=>if !matches!(self.c,Version|MissingVersion){
                        a[3]=if self.c==Legacy{2}else if self.board==2807&&self.c!=Optional{4}else{5};
                    },
                    0xe6=>{
                        if self.c!=Optional && !(self.board==2785 && self.c==MissingVersion){a[2]=0xaa;a[3]=if self.c==Precision{2}else{0};}
                    }
                    0x84=>{if self.c==Pending{a[2]=9;}else{a[2]=1;}}
                    0x8a=>{
                        a[1]=0;
                        for (i,k) in a[1..].chunks_exact_mut(4).enumerate(){
                            let key=self.model.keys[16*r[4] as usize+i];
                            if key==0x409{k[..2].copy_from_slice(&[10,1]);}else{k[2]=key as u8;}
                        }
                    }
                    0xe5=>{
                        a=self.table(&r)?;
                        if self.reads==7 && matches!(self.c,LostPage|RacingPage|ChangedBoard|LostAgain|BusyPage) {
                            ensure(r[4]==2&&self.opened,"expected page 2 during stream")?;
                            // Missing release on page 0 while page 2 is lost.
                            let m=self.maximum();
                            for slot in [9,14,15,21] { self.delta(slot,m); }
                            for slot in [9,14,15] { self.delta(slot,0); }
                            self.delta(21,65);
                            return Ok(());
                        }
                        if self.c==LostAgain&&self.reads==8{return Ok(());}
                        if matches!(self.c,LostPage|RacingPage) && self.reads==10 {
                            // A real held key in the same table reply distinguishes
                            // the repair from a synthetic neutral on shutdown.
                            a[19..21].copy_from_slice(&self.maximum().to_le_bytes());
                        }
                    }
                    _=>return Err(io::ErrorKind::Unsupported.into())
                }
                self.inbox=Some(a);self.reading=cmd;
            }
        }
        Ok(())
    }
}

impl Transport for Receiver{
    fn wire(&self)->Wire{Wire{vendor:self.id.0,product:self.id.1,alternate_input:false}}
    fn wireless(&mut self,event:Progress){
        if self.c == CancelRetry && matches!(event, Progress::Probe { stage: "late_reply", .. }) {
            self.stop = true;
        }
        self.progress.push(event);
    }
    fn exchange(&mut self,_:Report)->io::Result<Report>{Err(io::ErrorKind::Unsupported.into())}
    fn send(&mut self,r:Report)->io::Result<()>{self.dispatch(r)}
    fn read(&mut self,_:bool)->io::Result<Input>{Ok(self.input.pop_front().unwrap_or(Input::Idle))}
    fn receiver_get(&mut self)->io::Result<Report>{
        self.gets+=1;
        if self.gets>32000{return Err(io::ErrorKind::BrokenPipe.into());}
        if std::mem::take(&mut self.first)&&self.c==Unprimed{return Err(io::ErrorKind::NotConnected.into());}
        if let Some((remaining,data))=self.queued.as_mut(){
            *remaining-=1;
            if self.c==Drain&&*remaining==23||self.c==CancelLate&&*remaining==12{self.stop=true;}
            if *remaining==0{
                self.output=*data;self.queued=None;
            }
        }
        let n=if self.c==Short&&self.reading==0x8f{19}else if self.c==Long{65}else{64};
        Ok(*complete_feature(n,&self.output)?)
    }
    fn has_interrupt(&self)->bool{!self.table_only() && !(self.board==2785 && self.c==NoEcho)}
    fn receiver_wait(&self,t:Duration){self.now.set(self.now.get()+t);}
    fn elapsed(&self)->Duration{self.now.get()}
    fn request_depth_page(&mut self,_:Report)->io::Result<()>{Err(io::ErrorKind::Unsupported.into())}
    fn take_depth_page(&mut self)->Option<io::Result<Report>>{None}
    fn finish_depth_reads(&mut self)->io::Result<()>{Ok(())}
    fn cancelled(&self)->bool{
        self.stop||self.elapsed()>Duration::from_secs(5)||self.gets>30000||
        (self.opened&&self.input.is_empty()&&matches!(self.c,NoMark|NoEcho|Echo))
    }
}
fn session(io:&mut Receiver,positive:bool)->io::Result<Trace>{
    let c=io.c;
    let mut tr=Trace::default();
    let mut layout=None;
    let mut newer=false;
    let mut chord=false;
    let mut released_w=false;
    let mut residual=false;
    let mut corrected=false;
    let mut phantom=false;
    let result=super::super::drive_with_layout(io,|n,b|layout=Some((n,b)),|_|true,|frame|{
        newer|=frame[26]==0.25;
        residual|=frame[7]>0.16 && frame[7]<0.17;
        corrected|=residual && frame[7]==0.0 && frame[4]==1.0 && frame[68]==0.5;
        phantom|=frame[41]>0.0 || frame[55]>0.0;
        released_w|=chord && frame[26]==0.0 && frame[4]==1.0;
        chord|=frame[26]>0.0&&frame[4]>0.0;
        tr.frame(frame)
    });
    ensure(!io.overwrite&&io.gets<30000&&io.elapsed()<Duration::from_secs(5),"RF mailbox overwritten or stuck")?;
    let probes=io.history.iter().filter(|&&op|op==0x8f).count();
    if io.id.1 == 0x5026 {
        let late = io.progress.iter().any(|e| matches!(e, Progress::Probe { stage: "late_reply", .. }));
        match c {
            SlowIdentity => ensure(probes == 1 && !late && io.elapsed() > TIMEOUT, "slow RF reply")?,
            IdentityInGap => ensure(probes == 1 && late, "lost late RF reply")?,
            RetryIdentity | SilentRadio => ensure(probes == 3 && late &&
                io.history.iter().filter(|&&op| op == 0xf6).count() == probes, "RF retry bound")?,
            CancelRetry | BusyRadio => ensure(probes == 1 && late, "RF cancel or busy during retry")?,
            Boot | Offline | Early => ensure(probes == 0, "RF sent 8F on unavailable link")?,
            _ => ensure(probes == 1 && !late, "unexpected RF probe")?,
        }
    }
    if c==NewerLate {
        ensure(probes==1 && !io.progress.iter().any(|e|matches!(e,Progress::Resync{..})),
            "RF recovery crossed a dispatched FC")?;
    }
    if matches!(c,LostPage|RacingPage) {
        ensure(probes==2 && !io.overwrite && io.pages.starts_with(&[0,1,2,3,0,1,2,2,3,0]),
            "RF recovery must prove identity before repeating the original page")?;
        ensure(io.progress.iter().any(|e|matches!(e,Progress::Reissued{page:2,discarded} if *discarded==(c==RacingPage)))
            && !phantom && tr.peak==4 && corrected && io.elapsed()<FRESH,
            "RF four-key residual recovery")?;
    }
    if matches!(c,ChangedBoard|LostAgain|BusyPage) {
        ensure(result.is_err() && io.opened && tr.final_neutral && !io.overwrite
            && probes==if c==BusyPage{1}else{2},"RF bounded failure")?;
        // OFF is only possible on the original peer with a writable mailbox.
        ensure(io.closed==(c==LostAgain) && io.reads==if c==LostAgain{8}else{7}
            && io.progress.iter().any(|e|matches!(e,Progress::Stopped{restored,..} if *restored==(c==LostAgain))),
            "RF foreign or unavailable peer")?;
        if c!=ChangedBoard {
            ensure(io.progress.iter().any(|e|matches!(e,Progress::TableStalled{page:2,..})),
                "RF lost-page timeout missing")?;
        }
        return Ok(tr);
    }
    if !positive{
        ensure(!io.opened||matches!(c,CancelLate),"unverified RF stream")?;
        if c==Early{ensure(io.history.is_empty(),"RF cancellation before proof")?;}
        if io.id.1==0x5026 {
            ensure(!io.history.iter().any(|op| matches!(*op,0x1b|0xe5)), "FUN60 Pro rejected before analog")?;
            if c==Foreign {
                ensure(io.progress.iter().any(|p|matches!(p,Progress::Identity{board:0x7fff,recognized:false}))
                    && !io.history.iter().any(|op|matches!(*op,0x80|0xe6)), "foreign 5026 identity boundary")?;
            }
        }
        if c==CancelLate{
            ensure(io.closed&&io.queued.is_none()&&tr.final_neutral,"RF delayed cancellation")?;
        }else{
            ensure(layout.is_none()&&tr.frames==0&&(result.is_err()||io.stop),"RF unwarranted sample")?;
        }
        return Ok(tr)
    }
    result?;
    tr.chord()?;
    ensure(chord&&layout==io.model.layout.map(|n|(n,io.board)),"RF verified layout")?;
    ensure(if io.table_only(){!io.opened&&!io.closed}else{io.opened&&io.closed},"RF stream cleanup")?;
    if matches!(io.board,2807|2785|2463|2600) {
        let logged = |event:fn(&Progress)->bool| io.progress.iter().any(event);
        ensure(io.progress.iter().any(|p| matches!(p,Progress::Identity{board,recognized:true} if *board==io.board)), "missing RF identity")?;
        ensure(io.progress.iter().any(|p|matches!(p,Progress::Scale{units_per_mm,..} if *units_per_mm==u32::from(io.units()))), "RF scale evidence")?;
        if io.table_only() {
            ensure(logged(|p|matches!(p,Progress::FirstTable)), "RF table evidence")?;
        } else {
            let sent = io.progress.iter().position(|p|matches!(p,Progress::Subscribe{sent:true}));
            let first = io.progress.iter().position(|p|matches!(p,Progress::FirstInterrupt));
            ensure(sent.zip(first).is_some_and(|(s,f)|s<f), "RF subscription before first interrupt")?;
        }
        ensure(logged(|p|matches!(p,Progress::Stopped{restored:true,..})), "RF cleanup evidence")?;
        if io.board==2807 {
            ensure(!io.history.contains(&0xe6)&&!io.history.contains(&0x8a),"V3 requires only the physical map and version")?;
        } else {
            ensure(io.history.contains(&0xe6)&&!io.history.contains(&0x8a),"Pro RF precision and physical mapping")?;
        }
        if !io.table_only(){
            ensure(released_w && tr.intermediate && tr.full,"RF independent W/A release and scaling")?;
        }
    }
    if !io.table_only()&&stream_first(io.id,io.board){
        ensure(io.enabled_at==Some(0),"RF table before stream")?;
    }
    if io.id.0==0x3151{
        let sync=!matches!(c,NoMark|NoEcho|Echo);
        ensure(io.progress.iter().any(|s|matches!(s,Progress::Bootstrap{confirmed} if *confirmed==sync)),"RF bootstrap evidence")?;
        if !sync{ensure(io.reads==0,"unsafe unsynchronized RF page")?;}
        else{ensure(io.first_tags.len()==2&&io.first_tags[0]!=io.first_tags[1],"RF marker pair")?;}
    }
    if matches!(c,Full|AllLate){
        ensure(tr.peak==io.model.keys.iter().filter(|&&k|k!=0).count(),"RF incomplete matrix")?;
    }
    if matches!(c,Newer|NewerLate){ensure(newer,"RF newer sample")?;}
    if matches!(c,SlowF7|SlowFc|SlowMark|Restart){ensure(io.delayed,"RF delayed identity")?;}
    if matches!(c,Late|ReadyZero|FcZero|NewerLate|AllLate|ProgressFields|Delayed){
        let mut age=None;
        let mut resumed=false;
        for event in &io.progress{
            match *event{
                Progress::Pending{page,elapsed_ms,..} if elapsed_ms>=200=>age=Some((page,elapsed_ms)),
                Progress::Completed{page,elapsed_ms}=>resumed|=age.is_some_and(|(p,t)|p==page&&t<=elapsed_ms),
                _=>{}
            }
        }
        ensure(io.delayed&&resumed,"RF pending request was not resumed")?;
    }
    if c==Drain{
        ensure(io.queued.is_none()&&io.progress.iter().any(|e|matches!(e,Progress::Stopped{fetch_pending:true,restored:true})),"RF final GET not drained")?;
    }
    Ok(tr)
}
fn exercise(r:&mut Receipt,b:u32,c:Case,yes:bool)->io::Result<()>{
    let mut io=Receiver::new(b,c)?;
    let tr=session(&mut io,yes).map_err(|e|io::Error::other(format!("RF {b} {c:?} {e}")))?;
    if yes{r.sample(&tr)?;}else{r.refused(tr.frames==0||tr.final_neutral,"RF unexpected input")?;}
    if matches!(c,Restart|Drain|Abandoned){
        // Reopen the software client, retaining the receiver's last mailbox.
        let mut next=Receiver::new(b,Standard)?;
        next.output=io.output;next.inbox=io.inbox;next.queued=io.queued;
        if c==Abandoned{
            let mut old=[0;65];old[1]=0x8f;old[2..6].copy_from_slice(&0xfefeu32.to_le_bytes());
            next.inbox=Some(old);
        }
        session(&mut next,true)?;
    }
    Ok(())
}
fn bad_shape(r:&mut Receipt)->io::Result<()>{
    let mut descriptor=crate::descriptor::HATOR_CONTROL.to_vec();
    descriptor[4]=3;
    r.refused(crate::descriptor::reports(&descriptor).is_none_or(|d|!d.rongyuan_control(true)),"RF foreign collection")
}
fn run_suite(b:u32)->io::Result<Receipt>{
    let mut r=Receipt::default();
    if b==2800{
        for board in [2800,2857,2858,3627,3628,3629]{exercise(&mut r,board,Standard,true)?;}
        for c in [Foreign,Offline,Boot,BadStatus,Early,Invalid]{exercise(&mut r,b,c,false)?;}
        bad_shape(&mut r)?;
    }else if b==3793{
        for c in [Zero,Repair,Hold,Newer,Standard,SlowF7,SlowFc,SlowMark,Version,Precision,Identical,
            LikeF7,LikeF0,Blank,NoMark,Late,Stale,NoEcho,Pending,Echo,ReadyZero,FcZero,NewerLate,
            AllLate,Mailbox,ProgressFields,LostPage,RacingPage]{exercise(&mut r,b,c,true)?;}
        for c in [Foreign,NoReady,Invalid,Corrupt,NoFc,ControlIo,Early,CancelSend,CancelLate,LateBad,
            ChangedBoard,LostAgain,BusyPage]{
            exercise(&mut r,b,c,false)?;
        }
        let seq=Order::default();
        let proof=Ticket{page:0,units:100,sequence:seq.before(0),started:Duration::ZERO,reported:false};
        r.refused(proof.accept(0,200,&seq).is_err(),"RF in-flight scale changed")?;
        r.record("sync_scenarios",22);r.record("sync_negatives",8);
        r.record("lost_page_recovery",1);
        r.record("late_page_publication",1);r.record("mailbox_handoff",1);
    }else{
        for c in [Standard,NoMark,Malformed,Delayed,Table,Optional,Full]{exercise(&mut r,b,c,true)?;}
        for c in [Foreign,Offline,Cancel]{exercise(&mut r,b,c,false)?;}
        bad_shape(&mut r)?;
        let io=Receiver::new(b,Standard)?;
        if b==2807 {
            for c in [Version,Legacy,Restart,Unprimed,Long,NoEcho]{exercise(&mut r,b,c,true)?;}
            for c in [Boot,Short,MissingVersion,Early,ControlIo]{exercise(&mut r,b,c,false)?;}
            use crate::support_advisory::{flags,Proof,RongYuanStream};
            ensure(io.model.product==0x502f && io.model.layout==Some("Akko 5075 V3 HE ANSI"),"V3 physical profile")?;
            ensure(flags(22,io.id,io.model.layout,Proof::Stream(b))&RongYuanStream!=0,"V3 RF trial notice")?;
            ensure(flags(22,(0x3151,0x502f),io.model.layout,Proof::Stream(b))==0,"V3 USB confirmed")?;
            for key in ["version_scale","independent_release","transport_notices"]{r.record(key,1);}
        }
        if b==2785 {
            use crate::support_advisory::{flags,Proof,RongYuanStream};
            for c in [Restart,Unprimed,Long,Precision,SlowFc]{exercise(&mut r,b,c,true)?;}
            for c in [Boot,Short,MissingVersion,Early,ControlIo,NoEcho]{exercise(&mut r,b,c,false)?;}
            ensure(io.model.board==b && io.model.product==0x5030
                && io.model.layout==Some("MonsGeek FUN60 Pro ANSI"),"Pro physical profile")?;
            ensure(flags(22,io.id,io.model.layout,Proof::Stream(b))&RongYuanStream!=0,"Pro RF trial notice")?;
            ensure(flags(22,(0x3151,0x5030),io.model.layout,Proof::Stream(b))==0,"Pro USB confirmed")?;
            r.refused([2304,2305,2306,2464,3722].into_iter().all(|other|profile(io.id,other).is_none()),
                "other FUN60 variants on shared 5026")?;
            for board in [2463, 2600] {
                let remote = profile(io.id, board).ok_or(io::ErrorKind::NotFound)?;
                ensure(remote.board == board && remote.keys == io.model.keys
                    && remote.layout == crate::verified_layout::find("rongyuan-stream", &format!("RY1B-{board}"))
                    && flags(22, io.id, remote.layout, Proof::Stream(board)) == RongYuanStream,
                    "legacy Pro matrix or RF notice")?;
                for c in [Standard, Full] { exercise(&mut r, board, c, true)?; }
            }
            for c in [SlowIdentity, IdentityInGap, RetryIdentity, StaleRadio] {
                exercise(&mut r, b, c, true)?;
            }
            for c in [SilentRadio, CancelRetry, BusyRadio] {
                exercise(&mut r, b, c, false)?;
            }
            r.record("rf_boards", 3);
            r.record("late_identity", 1);
            for key in ["independent_release","transport_notices","remote_board_proof"]{r.record(key,1);}
        }
        if b==3365{
            for c in [Restart,Drain,Abandoned,Long,Unprimed]{exercise(&mut r,b,c,true)?;}
            for c in [Early,Short]{exercise(&mut r,b,c,false)?;}
            let flags=crate::support_advisory::flags(22,io.id,io.model.layout,crate::support_advisory::Proof::Stream(b));
            ensure(flags==0,"HE108 unsupported warning")?;
            for key in ["layout","pending_cleanup","supported_no_notice","bootstrap_sync","restart_without_reset",
                "pending_fc_cleanup","feature_report_widths","unprimed_get_recovery"]{r.record(key,1);}
        }else{
            let other=if b==2306{0x5038}else{0x502b};
            r.refused(profile((0x3151,other),b).is_none(),"RF wrong pair")?;
            r.record("layout_auto",1);
        }
        r.record("physical_channels",io.model.keys.iter().filter(|&&k|k!=0).count());
        r.record("stream_before_table",1);
    }
    r.record("proof_to_subscribe",1);
    Ok(r)
}
pub(crate) fn qualify(board:u32)->io::Result<Receipt>{run_suite(board)}
#[test]fn rf_qualification(){
    let failures:Vec<_>=[2807,3365,4226,2306,2785,2800,3793].into_iter().filter_map(|b|qualify(b).err()).collect();
    assert!(failures.is_empty(),"{failures:?}");
}
