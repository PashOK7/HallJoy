//! Offline only. F75 stock is deliberately excluded from discovery.
//! Use *only* a Replay here, even in release builds. Synthetic working
//! responses preserve the research contract, not a claim about firmware.
use super::*;
use crate::qualification::{Trace,Receipt,replay::Replay,ensure};
use crate::vendor_hid::{sonix,depth_frame};
use crate::support_advisory;

const KEYS:[u16;128]=include!(concat!(env!("CARGO_MANIFEST_DIR"),"/catalog/f75_slots.rs"));
const DONGLE:(u16,u16)=(0x0c45,0xfefe);
const A:(u16,u16)=(0x38a6,0x2729);
const B:(u16,u16)=(0x38a6,0x2742);

#[derive(Clone,Copy,Debug,PartialEq)]
enum Case {
    Legacy,New,Air,Short,Alias,Unbound,One,Unknown,Remap,Absent,Partial,
    Metadata,NoInfo,Cache,Echo,Silent,Live,Local,AirEcho,TooFar,AtRest,Mixed,
    Foreign,Receiver,Shape,Remote,Open,Cancel,Truncated,Busy,Invalid,Lost,Ack
}
use Case::*;
#[derive(Clone,Copy,Debug,PartialEq)]
struct Device{id:(u16,u16),name:&'static str,usage:u32,width:usize}
fn candidate(c:Case)->Device{
    let id=match c{
        New=>B,Foreign=>(0x38a6,0x2743),
        Air|Short|Local|AirEcho|Receiver|Lost=>DONGLE,_=>A,
    };
    Device{id,
        name:if id==DONGLE&&c!=Receiver{"Aula F75 HE Dongle"}else{"AULA F75 HE"},
        usage:if id==DONGLE{0xff60_0061}else if c==Shape{0xff68_0062}else{0xff68_0061},
        width:if matches!(c,Short|AirEcho){32}else{64}}
}
fn identity(d:Device)->bool{
    matches!(d.width,32|64)&&match d.id{
        A|B=>d.usage==0xff68_0061,
        DONGLE=>d.usage==0xff60_0061&&d.name.eq_ignore_ascii_case("aula f75 he dongle"),
        _=>false,
    }
}
fn preferred(available:&[Device])->Option<Device>{
    available.iter().copied().filter(|&d|identity(d)).min_by_key(|d|d.id==DONGLE)
}

fn stream(w:&mut Replay,c:Case,n:usize){
    let mut r=vec![0;n];r[0]=0x55;r[1]=0x66;
    if c!=Live{w.replies.push_back(r.clone());}
    if c==Ack{return;}
    if c==Mixed{
        r[1]=0x12;w.replies.push_back(r.clone());
        r[0]=0xaa;w.replies.push_back(r.clone());
        r[0]=0x55;r[1]=0xfb;r[2]=111;w.replies.push_back(r.clone());
    }
    if c==Lost{
        r[1]=0xfc;r[2]=4;w.replies.push_back(r);return;
    }
    r[1]=0xfb;
    for (slot,val) in [(1,0u16),(1,170),(2,340),(1,0),(2,0)]{
        r[2]=slot;r[3]=2;
        r[10..12].copy_from_slice(&val.to_le_bytes());
        r[12]=if c==Invalid{51}else{34};
        w.replies.push_back(r.clone());
    }
}

fn reply(w:&mut Replay,q:&[u8],c:Case,d:Device)->io::Result<()>{
    ensure(q[0]==0xaa&&q.len()==d.width,"F75 request framing")?;
    let n=q[2] as usize;
    let start=u16::from_le_bytes([q[3],q[4]]) as usize;
    let mut buf=q.to_vec();buf[0]=0x55;
    let body=&mut buf[8..8+n];
    match q[1]{
        0x10=>{
            if c==NoInfo{return Ok(());}
            let mut b=[0u8;56];
            let id=match c{Remote=>USB,Local=>DONGLE,New=>B,_=>A};
            b[4..6].copy_from_slice(&id.0.to_le_bytes());b[6..8].copy_from_slice(&id.1.to_le_bytes());
            if c==Metadata{b[8..].fill(255);}
            body.copy_from_slice(&b[start..start+n]);
        }
        0x12=>{
            if c==Absent||c==Partial&&start>0{return Ok(());}
            for (i,b) in body.chunks_exact_mut(4).enumerate(){
                let k=i+start/4;
                let record=match c{
                    Alias=>[2,0,4,0],Unbound=>[2,0,0,0],One if k==1=>[2,0,7,0],
                    One=>[2,0,0,0],Unknown=>[42,27,111,12],Remap if k==1=>[2,0,8,0],_=>[0;4],
                };
                b.copy_from_slice(&record);
            }
        }
        0x68=>{
            if c==Silent{return Ok(());}
            let page=w.writes.iter().filter(|(b,_)|b[1]==0x68).count();
            let frames=80usize.div_ceil((d.width-8)/8);
            let poll=(page-1)/frames;
            if c==Truncated{buf.truncate(12);}
            else if !matches!(c,Echo|AirEcho|Live|Mixed|Invalid|Ack|Lost){
                for b in body.chunks_exact_mut(8){
                    let raw:u16=match (c,b[0],poll){(TooFar,_,_)=>1400,(_,1,1)=>170,(_,2,1)=>340,_=>0};
                    if c==AtRest&&poll==0{b.fill(0);}else{
                        b[1]=61;b[3..5].copy_from_slice(&raw.to_le_bytes());
                    }
                }
            }
        }
        0x66=>{if c!=Truncated{stream(w,c,d.width);}return Ok(());}
        0x67=>return Ok(()),
        _=>return Err(invalid("unexpected F75 command")),
    }
    w.replies.push_back(buf);
    Ok(())
}

fn monitor(w:&mut Replay,width:usize,tr:&mut Trace,counts:&mut [usize;5])->io::Result<()>{
    let mut request=[0u8;64];request[0]=0xaa;request[1]=0x66;request[6]=1;
    w.write(&request[..width],Output::Interrupt)?;
    let mut values=[0f32;128];
    let arrived=(||{
        let deadline=w.now()+MAX_WAIT;
        while let Some(len)=w.read(&mut request,deadline)?{
            ensure(len==width,"F75 partial event")?;
            if request[0]!=0x55{counts[0]+=1;continue;}
            match request[1]{
                0x66=>{counts[1]+=1;continue;}
                0xfc if request[2]==4=>return Err(io::ErrorKind::NotConnected.into()),
                0xfb=>{}
                _=>{counts[2]+=1;continue;}
            }
            let mut event=[0u32;7];
            if !unsafe{driveall::halljoy_driveall_event(request.as_ptr(),64,true,&mut event)}
                || KEYS[event[0] as usize]==0{counts[3]+=1;continue;}
            let [key,_,_,_,_,raw,stroke]=event;
            if raw>1000||!(10..=50).contains(&stroke){continue;}
            values[key as usize]=(raw as f32/(stroke*10) as f32).min(1.0);
            tr.frame(&depth_frame(KEYS.into_iter().zip(values)))?;
            counts[4]+=1;
        }
        ensure(counts[4]>0,"F75 no live sample")
    })();
    request.fill(0);request[0]=0xaa;request[1]=0x67;request[6]=1;
    w.write(&request[..width],Output::Interrupt)?;
    arrived
}

fn run<'a>(d:Device,open:impl FnOnce()->io::Result<&'a mut Replay>,t:&mut Trace,counts:&mut [usize;5])->io::Result<()>{
    ensure(identity(d),"F75 collection")?;
    let w=open()?;
    if w.cancelled(){return Err(cancelled());}
    w.require_idle()?;
    let n=d.width;
    let mut b=Bus{wire:w,input:n,output:n,chunk:n-8,evidence:sonix::Summary::new(d.id,(d.usage>>16) as _,(n,n),0)};
    if let Ok(v)=b.blob::<56>(0x10,0){
        let remote=(u16::from_le_bytes([v[4],v[5]]),u16::from_le_bytes([v[6],v[7]]));
        ensure(matches!(remote,A|B|(0,0))||remote==DONGLE&&d.id==DONGLE,"F75 remote")?;
    }
    let mut current=KEYS;
    if let Ok(v)=b.blob::<512>(0x12,0){
        for (i,p) in v.chunks_exact(4).enumerate(){
            if KEYS[i]!=0{current[i]=assigned(p,KEYS[i]);}
        }
    }
    let preset=if d.id==A{"Aula F75 HE (2729) ANSI"}else{"Aula F75 HE (2742 and 2.4G) ANSI"};
    let channels:Vec<_>=KEYS.into_iter().zip(current).filter(|(k,_)|*k!=0).collect();
    let keys=if b.wire.stage_layout(preset,&channels){KEYS}else{current};
    let slots:Vec<_>=(1..128).chain([0]).filter(|&i|KEYS[i]!=0).collect();
    ensure(slots.len()==80,"F75 channel count")?;
    let mut values=[0f32;128];
    for i in 0..3{
        for range in slots.chunks((n-8)/8){
            let data=match b.status_words(range){
                Ok(v)=>v,
                Err(_) if i==0&&t.frames==0=>return monitor(b.wire,n,t,counts),
                Err(e)=>return Err(e),
            };
            for (&slot,words) in range.iter().zip(data){
                values[slot]=(words[2] as f32/340.0).min(1.0);
            }
            t.frame(&depth_frame(keys.into_iter().zip(values)))?;
        }
    }
    Ok(())
}
fn exercise(r:&mut Receipt,c:Case,expected:bool)->io::Result<()>{
    let d=candidate(c);
    let mut w=Replay::new(move|w,q,_|reply(w,q,c,d));
    w.accept_map=c!=Cache;
    w.stop=c==Cancel;
    if c==Busy{w.replies.push_back(vec![1]);}
    let mut t=Trace::default();let mut counts=[0;5];
    let result=run(d,||if c==Open{Err(io::ErrorKind::PermissionDenied.into())}else{Ok(&mut w)},&mut t,&mut counts);
    let issued=|cmd|w.writes.iter().filter(|(q,_)|q[1]==cmd).count();
    ensure(issued(0x66)==issued(0x67)&&issued(0x66)<=1,"F75 monitor cleanup")?;
    if !expected{
        ensure(match c{
            Foreign|Receiver|Shape|Busy|Cancel|Open=>w.writes.is_empty(),
            Remote=>issued(0x68)==0&&issued(0x66)==0,
            Invalid|Lost|Truncated|Ack=>issued(0x67)==1,
            _=>false
        },"F75 refusal stage")?;
        return r.refused(t.frames==0&&result.is_err(),"F75 false proof")
    }
    result?;
    ensure(t.first_neutral&&t.intermediate&&t.full,"F75 travel range")?;
    let map=&w.staged.as_ref().ok_or(io::ErrorKind::NotFound)?.1;
    ensure(map.len()==80&&match c{
        Alias=>map.iter().all(|(_,v)|*v==4),Unbound|Unknown=>map.iter().all(|(_,v)|*v==0),
        One=>map.iter().filter(|(_,v)|*v!=0).count()==1,
        Remap=>map[1].1==8,
        _=>map.iter().all(|(k,v)|k==v)
    },"F75 assignment")?;
    let stream=matches!(c,Echo|Silent|Live|AirEcho|TooFar|Mixed);
    ensure(issued(0x66)==stream as usize,"F75 route")?;
    if c==Mixed{ensure(counts==[1,1,1,1,5],"F75 mixed traffic")?;}
    if c==Live{ensure(counts[1]==0&&counts[4]==5,"F75 live without ACK")?;}
    r.sample(&t)
}
pub(crate) fn qualify()->io::Result<Receipt>{
    let mut r=Receipt::default();
    let air=candidate(Air);let usb=candidate(New);
    ensure(preferred(&[air,usb])==Some(usb)&&preferred(&[candidate(Foreign),air])==Some(air),"F75 preference")?;
    for d in [candidate(Legacy),usb,air]{
        let flag=support_advisory::excluded(d.id,||Some(d.name.into()));
        ensure(support_advisory::notice(flag).is_some_and(|x|x.model=="AULA F75 HE"),"F75 stock exclusion")?;
    }
    for c in [Legacy,New,Air,Short,Alias,Unbound,One,Unknown,Remap,Absent,Partial,Metadata,NoInfo,
        Cache,Echo,Silent,Live,Local,AirEcho,TooFar,AtRest,Mixed]{
        exercise(&mut r,c,true).map_err(|e|io::Error::other(format!("F75 {c:?} {e}")))?;
    }
    for c in [Foreign,Receiver,Shape,Remote,Open,Cancel,Truncated,Busy,Invalid,Lost,Ack]{exercise(&mut r,c,false)?;}
    r.record("physical_channels",KEYS.iter().filter(|&&v|v!=0).count());
    for k in ["hotplug_cancel","wired_priority","unrelated_topology","monitor_frame_evidence",
        "proof_to_subscribe","digital_reference_only","stock_excluded"]{r.record(k,1);}
    Ok(r)
}
#[test]fn f75_research_only(){qualify().unwrap();}
