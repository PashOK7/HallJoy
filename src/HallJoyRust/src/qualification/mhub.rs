//! Synthetic firmware, exercised via production activation, subscription,
//! sample, release, restore and shared-reader selection. No HID calls.
use super::*;
use crate::{qualification::{Receipt,Trace,ensure},verified_layout};
use std::{cell::Cell,collections::VecDeque};
use super::super::fury_m30;

const AIR:(u16,u16)=(0x3837,0x3003);
#[derive(Clone,Copy,PartialEq,Eq,Debug)]
pub(crate) enum Board {Nano,Fury,Ace60,Ace68,Gt75,AirIII}
use Board::*;
impl Board {
    fn id(self)->(u16,u16){match self{Nano=>NANO68_USB,Fury=>fury_m30::USB,Ace60=>ACE60_USB,
        Ace68=>ACE68GT_USB,Gt75=>GT75_USB,AirIII=>AIR}}
    fn keys(self)->Vec<u16> {
        let expand=|list:&[u8],added:bool|list.iter().copied().map(u16::from).chain(added.then_some(0x409)).collect();
        match self {
            Nano=>expand(NANO68_KEYS,true),Ace68=>expand(ACE68GT_KEYS,false),Ace60=>expand(ACE60_KEYS,true),
            Gt75=>GT75_KEYS.iter().copied().filter(|&k|k!=0).collect(),
            AirIII=>expand(model(AIR).unwrap().keys,false),
            Fury=>fury_m30::KEYS.to_vec(),
        }
    }
    fn layout(self)->&'static str {match self{
        Nano=>"MADLIONS NANO68 Pro ANSI",Fury=>"FuryCube M30HE Keypad",Ace60=>"MCHOSE Ace 60 ANSI",
        Ace68=>"MCHOSE Ace 68 GT ANSI",Gt75=>"MCHOSE GT75 ANSI",AirIII=>"MCHOSE Ace 68 ANSI",
    }}
}

#[derive(Clone,Copy,PartialEq,Eq,Debug)]
enum Trial{
    Factory,Enabled,Pre110,V110,Lighting,OtherVersion,OtherBuild,BadInfo,NoInfo,NoSettings,
    InvalidRecord,Reset,ProfileRace,Spent,Unverified,WrongId,BadInterface,BadSize,Boot,
    Closed,Busy,Cancel,BadSample,TransportLoss,UnknownPacket,ReadInterrupted,ShortPacket,
    ForeignProfile,OutOfTable,DuplicateFallback,CountIgnored,UnusedMagic,ProfileZero,Reordered,MissedAck,
    NewRange,QuietHold,MixedLimits,V116,NewGt,MissingBase,OverlayChanged,ReadOnly,ProfileTwo,
}
use Trial::*;

struct Hub {
    board:Board,trial:Trial,clock:Cell<Duration>,stopped:bool,
    pending:Option<Packet>,timeout:bool,
    base:[u8;8],settings:Vec<u8>,baseline:Vec<u8>,
    opened:bool,info:usize,bases:usize,reads:usize,commands:usize,
    writes:Vec<(usize,u8)>,travel:VecDeque<Packet>,polled:usize,quiet:usize,
    emitted:usize,scenario110:bool,dirty:bool,restoring:bool,
}

fn sample(key:u16,raw:u16,maximum:u16)->Packet{
    let mut p=[0;64];p[0]=0xa0;
    let code=match key {
        0x409=>[0xf0,0xff,1],
        0xe0..=0xe7=>[0x10,1u8<<(key-0xe0),0],
        _=>[0x10,0,key as u8],
    };
    p[1..4].copy_from_slice(&code);
    p[6..8].copy_from_slice(&raw.to_be_bytes());
    p[14..16].copy_from_slice(&maximum.to_be_bytes());
    p
}

impl Hub{
    fn new(board:Board,trial:Trial)->Self {
        let mut base=[0,4,0,1,2,3,0xaa,0xbb];
        if board==AirIII{base[0]=2;}
        match trial{
            ForeignProfile=>base[0]=1,
            OutOfTable=>{base[1]=8;base[0]=6;}
            ProfileZero=>{base[0]=8;base[2]=7;}
            DuplicateFallback=>base=[3,2,0,0,1,3,0xaa,0xbb],
            CountIgnored=>base[1]=0,
            UnusedMagic=>{base[6]=0;base[7]=0;}
            _=>{}
        }
        let mut settings=vec![0; if board==AirIII {8192}else{256}];
        for p in 0..4 {settings[p*64+2..p*64+4].copy_from_slice(&[0xaa,0xbb]);}
        if board==AirIII {settings[256..].fill(255);settings[136]=0x55;}
        let index=if board==AirIII {135}else{7};
        settings[index]=if matches!(trial,Enabled|Pre110|ReadOnly){12}else{4};
        if trial==Reset{settings[0]|=1;}
        if trial==InvalidRecord {settings[3]=0;}
        let mut travel=VecDeque::new();
        if trial==UnknownPacket{travel.push_back([0xde;64]);}
        let max=if trial==NewRange{1200}else if board==Fury{375}else{350};
        let keys=board.keys();
        for phase in 0..=3 {
            for (i,&key) in keys.iter().enumerate(){
                let limit=if board==Fury && trial==MixedLimits{[341,351,375][i%3]}else{max};
                let raw=match phase{0|3=>0,1=>limit/2,_=>limit};
                travel.push_back(sample(key,raw,limit));
            }
        }
        Self{board,trial,clock:Cell::new(Duration::ZERO),stopped:trial==Cancel,pending:None,timeout:false,
            base,baseline:settings.clone(),settings,opened:false,info:0,bases:0,reads:0,commands:0,
            writes:vec![],travel,polled:0,quiet:0,emitted:0,scenario110:matches!(trial,V110|Pre110),dirty:false,restoring:false}
    }

    fn admission(&mut self)->io::Result<()>{
        let id=match self.trial{WrongId=>(0xeeee,0xeeee),Boot=>(0x3837,0x0000),_=>self.board.id()};
        let size=if self.trial==BadSize {63}else{64};
        let interface=if self.trial==BadInterface{0}else{1};
        ensure(control_pair(id,Some(interface),0x0001_0000,size,64),"M HUB identity or collection")?;
        if self.trial==Closed{return Err(io::ErrorKind::PermissionDenied.into());}
        if self.trial==Busy{return Err(io::ErrorKind::WouldBlock.into());}
        self.opened=true;
        Ok(())
    }
    fn info(&mut self,p:&mut Packet){
        self.info+=1;
        let (mut version,stamp):(u16,&[u8])=match self.board{
            Nano if self.scenario110=>(0x0110,b"Apr  8 2025,15:17:01"),
            Nano=>(0x0108,b"Nov  8 2024,17:33:10"),
            Fury=>(0x0111,b"Nov 24 2025,11:42:21"),
            Ace60=>(0x0120,b"Jan 10 2026,14:58:22"),
            Ace68 if self.trial==V116=>(0x0116,b""),
            Ace68 if self.trial==NewGt=>(0x117a,b"\xff\xff\xff\xff J"),
            Ace68=>(0x0113,b"\xff\xff\xff\xff F"),
            AirIII|Gt75=>(0x0113,b""),
        };
        if self.trial==OtherVersion {version=0x9911;}
        p[4]=if self.board==AirIII{31}else{22};
        p[8..10].copy_from_slice(&version.to_le_bytes());
        p[10..10+stamp.len()].copy_from_slice(stamp);
        if self.trial==OtherBuild{p[10]^=1;}
    }
    fn base(&mut self,p:&mut Packet,n:usize){
        self.bases+=1;
        p[8..8+n].copy_from_slice(&self.base[..n]);
        if self.trial==ProfileRace&&self.bases>=2{p[8]=1;}
        if self.trial==Reordered&&self.restoring{p[8]=1;}
    }
    fn setting(&mut self,p:&mut Packet,start:usize,n:usize)->io::Result<()>{
        self.reads+=1;
        let bytes=self.settings.get(start..start+n).ok_or_else(||error(io::ErrorKind::InvalidInput,"outside settings"))?;
        p[8..8+n].copy_from_slice(bytes);
        if self.trial==Unverified && self.writes.len()==1 && start==0 && !self.restoring && !self.dirty {p[15]^=8;self.dirty=true;}
        if self.trial==OverlayChanged && start==0 && n>32{p[40]=self.reads as u8;}
        Ok(())
    }
    fn flag(&mut self,p:&Packet,start:usize,n:usize)->io::Result<()> {
        let offset=if self.board==AirIII{135}else{7};
        let expected=match self.writes.len(){0=>12,1=>4,_=>0xff};
        ensure(start==offset && n==1 && self.writes.len()<2 && p[8]==expected,"M HUB unexpected write")?;
        ensure(self.trial!=ReadOnly,"A shared M HUB query attempted a settings change")?;
        self.settings[start]=p[8];
        self.writes.push((start,p[8]));
        Ok(())
    }
}

impl Transport for Hub{
    fn now(&self)->Duration{self.clock.get()}
    fn cancelled(&self)->bool{self.stopped}
    fn wait(&self,t:Duration){self.clock.set(self.now()+t);}
    fn require_idle(&mut self)->io::Result<()>{ensure(self.pending.is_none(),"M HUB initial queue")}
    fn discard_pending(&mut self)->io::Result<()>{self.require_idle()}
    fn write(&mut self,bytes:&[u8],mode:Output)->io::Result<()>{
        self.commands+=1;
        let p:&Packet=bytes.try_into().map_err(|_|error(io::ErrorKind::InvalidInput,"M HUB report size"))?;
        ensure(self.opened && self.commands<2000 && self.pending.is_none() &&
            mode==Output::Interrupt&& p[0]==0x55&&p[4]<=56&&p[3]==checksum(p),"M HUB wire framing")?;
        let mut out=*p;out[0]=0xaa;
        let n=p[4] as usize;
        let addr=u32::from_le_bytes([p[5],p[6],p[7],0]);
        if matches!((p[1],self.trial),(3,NoInfo)|(4,MissingBase)|(5,NoSettings)|(6,MissedAck)) {
            if p[1]==6{self.flag(p,addr as usize,n)?;}
            self.timeout=true;return Ok(());
        }
        match p[1]{
            3=>self.info(&mut out),
            4=>self.base(&mut out,n),
            5=>self.setting(&mut out,addr as usize,n)?,
            6=>self.flag(p,addr as usize,n)?,
            0xe0 if addr==BASE_ADDRESS=>self.base(&mut out,n),
            0xe0 if addr>=SETTINGS_ADDRESS=>self.setting(&mut out,(addr-SETTINGS_ADDRESS) as usize,n)?,
            0xa0 if self.board==Fury=>{
                ensure(n%8==0 && addr%8==0,"FuryCube switch read")?;
                if self.trial==MixedLimits {
                    for i in 0..n/8 {out[8+8*i]=[1,2,0][(addr as usize/8+i)%3];}
                }
            }
            _=>return Err(io::ErrorKind::InvalidInput.into())
        }
        out[3]=checksum(&out);
        if p[1]==3 && self.trial==BadInfo{out[3]^=1;self.timeout=true;}
        self.pending=Some(out);
        Ok(())
    }
    fn read(&mut self,b:&mut [u8],end:Duration)->io::Result<Option<usize>> {
        if let Some(data)=self.pending.take(){
            b.copy_from_slice(&data);self.wait(Duration::from_micros(100));
            return Ok(Some(64));
        }
        if std::mem::take(&mut self.timeout){self.clock.set(end);return Ok(None);}
        self.polled+=1;
        if self.polled>1000{return Err(error(io::ErrorKind::TimedOut,"M HUB fixture overrun"));}
        if self.board==AirIII && self.polled<=2{
            self.quiet+=1;self.clock.set(end);return Ok(None);
        }
        if self.dirty{return Err(io::ErrorKind::NotConnected.into());}
        match self.trial{
            TransportLoss=>return Err(io::ErrorKind::NotConnected.into()),
            ReadInterrupted if self.emitted==0=>{self.stopped=true;return Ok(None);}
            ShortPacket|BadSample=>{
                self.dirty=true;b.copy_from_slice(&sample(4,501,350));
                return Ok(Some(if self.trial==ShortPacket{25}else{64}));
            }
            QuietHold if self.emitted==162 && self.quiet<15=>{
                self.quiet+=1;self.clock.set(end);return Ok(None);
            }
            Lighting if self.emitted==70=>{
                self.settings[32]=0x51;self.baseline[32]=0x51;
            }
            _=>{}
        }
        let Some(data)=self.travel.pop_front() else{
            self.stopped=true;self.restoring=true;return Ok(None);
        };
        self.emitted+=1;
        b.copy_from_slice(&data);
        self.wait(Duration::from_millis(1));Ok(Some(64))
    }
    fn read_cleanup(&mut self,b:&mut [u8],end:Duration)->io::Result<Option<usize>>{
        self.restoring=true;
        self.read(b,end)
    }
}

fn run_one(bus:&mut Hub, owner:&mut Activation,trace:&mut Trace)->io::Result<()>{
    bus.admission()?;
    let submit=|d:&Depths|trace.frame(d);
    match bus.board{
        Nano=>drive_nano68(bus,owner,bus.trial!=ReadOnly,submit),
        Fury=>fury_m30::drive(bus,owner,submit),
        AirIII=>drive(bus,owner,model(AIR).unwrap(),submit),
        _=>drive_extended(bus,owner,true,bus.board.id(),submit)
    }
}
fn no_arm(board:Board,t:Trial)->bool {
    matches!(t,Enabled|Pre110|NoSettings|InvalidRecord|Reset|MissingBase|Spent|ReadOnly)||
        board!=Gt75 && matches!(t,OtherVersion|OtherBuild|BadInfo|NoInfo)
}

fn accepted(board:Board,t:Trial,receipt:&mut Receipt)->io::Result<()> {
    let mut bus=Hub::new(board,t);
    let mut owner=Activation::default();
    let mut trace=Trace::default();
    if t==Spent{owner.reserve(None)?;}
    run_one(&mut bus,&mut owner,&mut trace)?;
    let n=board.keys().len();
    ensure(bus.stopped&&bus.emitted>=4*n&&trace.peak==n&&trace.first_neutral&&trace.full&&trace.intermediate,"M HUB channel lifecycle")?;
    ensure(bus.writes.len()==if no_arm(board,t){0}else{2},"M HUB activation count")?;
    ensure(bus.settings==bus.baseline&&owner.pending.is_none(),"M HUB flag restoration")?;
    if board==AirIII{ensure(bus.quiet==2,"Ace68 III ignored idle")?;}
    if t==QuietHold{ensure(bus.quiet==15&&trace.frames==1+3*n,"GT75 neutralized on idle read")?;}
    if t==ReadOnly{ensure(bus.commands==0,"M HUB shared reader sent a command")?;}
    if board==Gt75 && t==Reordered{ensure(bus.bases>=8,"GT75 restore proof")?;}
    if t==MixedLimits{ensure(bus.commands>=5,"FuryCube switch table")?;}
    receipt.sample(&trace)
}

fn negative(board:Board,t:Trial)->io::Result<bool>{
    let mut bus=Hub::new(board,t);
    let mut owner=Activation::default();
    if t==Spent{owner.reserve(None)?;}
    if board==Nano && t==OtherBuild {bus.scenario110=true;}
    // The firmware does not offer A0 in these refusal fixtures. Even where
    // A0 remains legal it cannot be synthesized from successful metadata.
    bus.travel.clear();
    let mut trace=Trace::default();
    let result=run_one(&mut bus,&mut owner,&mut trace);
    if trace.frames!=0 || bus.baseline!=bus.settings || owner.pending.is_some(){return Ok(false);}
    let write_ok=match t {
        Unverified|BadSample|ReadInterrupted|ShortPacket|TransportLoss=>bus.writes.len()==2,
        _=>bus.writes.is_empty(),
    };
    let denied=match t {
        WrongId|Boot|BadSize|BadInterface|Closed|Busy=>!bus.opened&&bus.commands==0,
        Cancel=>bus.commands==0,
        Unverified=>result.is_err(),
        _=>result.is_err()||bus.stopped,
    };
    Ok(write_ok&&denied)
}

fn shared()->io::Result<usize>{
    use Inspection::{InfoUnavailable,SettingsUnavailable,InvalidSettings,ForeignFirmware,Disabled};
    let mut n=0;
    for newer in [false,true] {
        for (trial,want,queries) in [
            (ReadOnly,Inspection::Enabled,1),(Factory,Disabled,1),(NoSettings,SettingsUnavailable,0),
            (NoInfo,InfoUnavailable,0),(OtherBuild,ForeignFirmware,0),(BadInfo,InfoUnavailable,0),
            (InvalidRecord,InvalidSettings,1),
        ] {
            let mut bus=Hub::new(Nano,trial);
            bus.scenario110=newer;
            bus.admission()?;
            let (state,version)=inspect_nano68(&mut bus);
            let expected=if state==InfoUnavailable{0}else if newer{0x0110}else{0x0108};
            ensure((state,version,bus.reads)==(want,expected,queries)&&bus.writes.is_empty(),"Nano68 read-only inspection")?;
            n+=1;
        }
    }
    Ok(n)
}
fn verify_ownership()->io::Result<()>{
    let mut tries=0;
    for (a,b,ok) in [(0,32,true),(32,0,false),(0,0,false),(0,5,false)]{
        let handle=|code|if code==0{Ok(())}else{Err(io::Error::from_raw_os_error(code))};
        let acquired=with_readers(handle(a),||{tries+=1;handle(b)});
        ensure(acquired.is_ok()==ok,"Nano68 competing writer")?;
    }
    ensure(tries==3,"Nano68 write lease")
}

pub(crate) fn qualify(board:Board)->io::Result<Receipt>{
    let (positive,negative_cases):(&[Trial],&[Trial])=match board{
        Nano=>(&[Factory,Enabled,Lighting,V110,Pre110],
            &[WrongId,BadSize,OtherVersion,BadInfo,InvalidRecord,Reset,NoSettings,Cancel,Spent,Unverified,OtherBuild]),
        Fury=>(&[Factory,MixedLimits,Enabled,Reordered],
            &[WrongId,BadInterface,OtherVersion,BadInfo,ForeignProfile,InvalidRecord,Reset,ProfileRace,NoSettings,Cancel,Spent,Unverified]),
        Ace68=>(&[Factory,CountIgnored,Enabled,ProfileZero,V116,NewGt],
            &[Reset,InvalidRecord,OtherVersion,ProfileRace,NoInfo,BadInterface,BadInfo,Spent,Unverified]),
        Ace60=>(&[Factory,DuplicateFallback,Enabled,OtherVersion,OtherBuild,BadInfo],
            &[Reset,InvalidRecord,OutOfTable,ProfileRace,NoSettings,Spent,Cancel,Unverified,WrongId,BadSize]),
        AirIII=>(&[ProfileTwo,Enabled,UnknownPacket],&[WrongId,BadInfo,Busy,BadSample,TransportLoss]),
        Gt75=>(&[Factory,OtherVersion,NoInfo,CountIgnored,UnusedMagic,ProfileZero,Enabled,NoSettings,InvalidRecord,
            Reset,MissedAck,Reordered,OverlayChanged,NewRange,MissingBase,Spent,UnknownPacket,QuietHold],
            &[WrongId,Boot,BadSize,Closed,Cancel,ShortPacket,Busy,BadSample,ReadInterrupted]),
    };
    let mut receipt=Receipt::default();
    let keys=board.keys();
    ensure(verified_layout::mhub(board.id())==Some(board.layout()),"M HUB automatic layout")?;
    for &trial in positive {
        accepted(board,trial,&mut receipt).map_err(|e|io::Error::other(format!("{board:?} {trial:?}: {e}")))?;
    }
    for &trial in negative_cases{
        let ok=negative(board,trial)?;
        if !ok{return Err(io::Error::other(format!("{board:?} failed refusal {trial:?}")));}
        receipt.refused(ok,"unsafe M HUB admission")?;
    }
    receipt.record("physical_channels",keys.len());
    receipt.record("proof_to_subscribe",1);
    receipt.record("layout",1);
    if board==Nano{
        receipt.record("shared_queries",shared()?);
        verify_ownership()?;
        receipt.record("writer_access",1);
        accepted(board,ReadOnly,&mut Receipt::default())?;
        receipt.record("shared_reader",1);
    }
    if board==Gt75{
        // Cancellation is exercised with active settings and an unfinished
        // read. Shared readers must not be considered a second writer.
        ensure(negative(board,ReadInterrupted)?,"GT75 cancelled transport")?;
        receipt.record("hotplug_cancel",1);
        ensure(!control_pair((0x3837,0xffff),Some(1),0x10000,64,64),"GT75 sibling")?;
        receipt.record("unrelated_topology",1);
    }
    if board==AirIII{
        receipt.record("profile_two",1);
        receipt.record("idle_wait",1);
        receipt.record("zero_first_sample",1);
    }
    Ok(receipt)
}

#[test]
fn all_hub_qualifications(){
    let mut rejected=Vec::new();
    for board in [Nano,Fury,Ace68,Ace60,Gt75,AirIII]{
        if let Err(e)=qualify(board){rejected.push((board,e));}
    }
    assert!(rejected.is_empty(),"{rejected:?}");
}
#[test]
fn interrupted_enable_is_recovered_at_most_once_after_fresh_validation(){
    for b in [Nano,Fury]{
        let mut h=Hub::new(b,Factory);
        let mut owner=Activation::default();
        owner.reserve(Some(4)).unwrap();
        h.settings[7]=12;
        h.writes.push((7,12));
        owner.generation(2);
        assert!(owner.spent);
        assert!(run_one(&mut h,&mut owner,&mut Trace::default()).is_err());
        assert_eq!(h.writes,[(7,12),(7,4)]);
        assert_eq!(h.settings,h.baseline);
        assert!(owner.pending.is_none());
        assert!(owner.reserve(Some(4)).is_err());
        owner.generation(3);
        owner.reserve(Some(4)).unwrap();
        h.settings[7]=13;
        assert!(owner.recovery(&h.settings).is_err());
        h.settings[7]=12;
        assert_eq!(owner.recovery(&h.settings).unwrap(),Some(4));
        assert!(owner.recovery(&h.settings).is_err());
    }
}
