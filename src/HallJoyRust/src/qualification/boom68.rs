//! Independent synthetic data for the BOOM68 transport. No firmware bytes.
use super::*;
use crate::qualification::{Receipt,Trace,ensure};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Scenario{
    Stock,Aliases,Unbound,NoAssignments,Factory,Unknown,Remap,Version,Short,Single,
    NoCache,FirstZero,DifferentCode,UnavailableCode,Reordered,Extra,DefaultAxis,LongAxis,
    Foreign,WrongShape,Inaccessible,Stopped,Partial,Conflict,InvalidDepth,Echo,Ambiguous,
    BadStatus,CancelAfterRead,NoDepth,WrongProduct,EchoCode,
}
use Scenario::*;

struct Replay{
    case:Scenario,
    now:Duration,
    byte_count:usize,
    queued:Option<[u8;64]>,
    stopped:bool,
    reads:usize,
    writes:usize,
    forbidden:usize,
    state:u8,
    visited:[bool;128],
    slots:[u8;128],
    map:Vec<(u16,u16)>,
    status:usize,
    ram:usize,
    fields:bool, summaries:usize,active_disconnect:bool,
}
fn rom(a:usize)->u8{(a*37+13) as u8}

impl Replay{
    fn new(case:Scenario)->Self{
        let mut slots=std::array::from_fn(|i|if FACTORY[i]==0{255}else{i as u8});
        match case{
            Ambiguous=>slots[1]=17,
            Reordered=>slots.reverse(),
            Extra=>slots[2]=2,
            _=>{}
        }
        Self{
            case,now:Duration::ZERO,byte_count:if case==Short{32}else{64},queued:None,
            stopped:case==Stopped,reads:0,writes:0,forbidden:0,state:u8::from(case!=FirstZero),
            visited:[false;128],slots,map:Vec::new(),status:0,ram:0,fields:true,summaries:0,active_disconnect:false,
        }
    }
    fn record(&mut self,slot:usize)->u16{
        if slot>=128||FACTORY[slot]==0{return u16::MAX;}
        self.visited[slot]=true;
        if matches!(self.case,InvalidDepth|BadStatus){return 1001;}
        match self.state{
            0|4=>0,1=>if slot==0{124}else{34},
            2=>if slot==17{0}else{340},3=>if slot==17{0}else{1},_=>0
        }
    }
    fn metadata(&self,i:usize)->u8{
        let slot=i/4;
        let hid=FACTORY[slot];
        let bytes=match self.case{
            Aliases=>[2,0,4,0],Unbound=>[2,0,0,0],Unknown=>[7,19,0,2],Factory=>[0;4],
            NoCache if hid==26=>[2,0,27,0],
            NoCache if hid==27=>[2,0,26,0],
            Remap if hid==26=>[2,0,27,0],
            Single if hid!=26=>[2,0,0,0],
            _ if hid==0x409=>[2,0,0xaf,0],
            _ if (224..=231).contains(&hid)=>[2,1<<(hid-224),0,0],
            _=>[2,0,hid as u8,0],
        };
        bytes[i%4]
    }
    fn response(&mut self,request:&[u8])->io::Result<()>{
        let cmd=request[1];
        let n=usize::from(request[2]);
        let offset=u16::from_le_bytes([request[3],request[4]]) as usize;
        let mut page=[0;64];
        page[..request.len()].copy_from_slice(request);
        page[0]=0x55;
        self.fields&=request[0]==0xaa && request[5..8]==[0,1,0] && n>0 && n+8<=request.len();
        ensure(self.fields,"unexpected BOOM68 command envelope")?;
        let data=&mut page[8..8+n];
        match cmd{
            0x12 if offset+n<=512=>{
                if self.case==NoAssignments{return Ok(());}
                for(i,b)in data.iter_mut().enumerate(){*b=self.metadata(offset+i);}
            }
            0x12 if offset>=CODE.start&&offset+n<=CODE.end=>{
                if self.case==UnavailableCode{return Ok(());}
                if self.case!=EchoCode{
                    for(i,b)in data.iter_mut().enumerate(){*b=rom(offset+BASE+i);}
                    if matches!(self.case,DifferentCode|Echo|BadStatus){data[0]^=1;}
                }
            }
            0x12 if offset>=CODE.end&&offset+n<=CODE.end+128=>{
                data.copy_from_slice(&self.slots[offset-CODE.end..offset-CODE.end+n]);
            }
            0x16 if offset>=AXIS&&offset+n<=AXIS+128=>{
                data.fill(match self.case{DefaultAxis=>0,LongAxis=>5,_=>1});
            }
            0x16 if offset>=DEPTH&&offset+n<=DEPTH+256&&n%2==0=>{
                self.ram+=1;
                if self.case==NoDepth{return Ok(());}
                for(i,b)in data.chunks_exact_mut(2).enumerate(){
                    let slot=self.slots[(offset-DEPTH)/2+i] as usize;
                    b.copy_from_slice(&self.record(slot).to_le_bytes());
                }
            }
            0x68 if n%8==0&&offset==0=>{
                self.status+=1;
                if matches!(self.case,DifferentCode|UnavailableCode|BadStatus){
                    for b in data.chunks_exact_mut(8){
                        let raw=self.record(b[0]as usize);
                        b.fill(0);b[1..3].copy_from_slice(&1211u16.to_le_bytes());
                        b[3..5].copy_from_slice(&raw.to_le_bytes());
                    }
                }
            }
            _=>{self.forbidden+=1;return Err(invalid("unsupported BOOM68 query"));}
        }
        self.queued=Some(page);
        Ok(())
    }
}
impl Transport for Replay{
    fn now(&self)->Duration{self.now}
    fn revision(&self)->u16{if self.case==Version{0xfeaa}else{0x0110}}
    fn sonix(&mut self,s:&crate::vendor_hid::sonix::Summary,connected:bool){
        let version=self.revision();
        let mut lines=0;
        s.lines(connected,|l|{
            lines+=1;
            self.fields&=l.len()<384&&l.starts_with("evidence.boom68.");
            if l.contains(".current"){ self.fields&=l.contains(&format!("firmware_bcd={version:04X}")); }
            if !connected && l.contains(".depth")&&self.state==5{
                self.fields&=l.contains("observed_channels=67 ")&&l.contains("released_channels=67 ");
            }
        });
        self.fields&=lines==7;
        self.summaries+=1;
    }
    fn cancelled(&self)->bool{self.stopped}
    fn wait(&self,_:Duration){}
    fn require_idle(&mut self)->io::Result<()>{Ok(())}
    fn discard_pending(&mut self)->io::Result<()>{
        match self.case{Inaccessible=>Err(io::ErrorKind::PermissionDenied.into()),
            Conflict=>Err(io::ErrorKind::WouldBlock.into()),_=>Ok(())}
    }
    fn stage_layout(&mut self,layout:&'static str,map:&[(u16,u16)])->bool{
        if layout==LAYOUT{self.map.extend_from_slice(map);}
        self.case!=NoCache
    }
    fn write(&mut self,data:&[u8],out:Output)->io::Result<()>{
        ensure(matches!(out,Output::Interrupt)&&data.len()==self.byte_count&&self.queued.is_none(),"wrong BOOM68 transport")?;
        self.writes+=1;
        ensure(self.writes<4000,"unbounded BOOM68 polling")?;
        if self.state==5||self.active_disconnect && self.state==2{
            self.stopped=true;
            return Err(cancelled());
        }
        self.response(data)
    }
    fn read(&mut self,data:&mut[u8],_:Duration)->io::Result<Option<usize>>{
        self.now+=Duration::from_millis(1);
        self.reads+=1;
        if self.case==CancelAfterRead{self.stopped=true;}
        let Some(bytes)=self.queued.take() else{return Ok(None);};
        data[..self.byte_count].copy_from_slice(&bytes[..self.byte_count]);
        if self.visited.iter().filter(|&&hit|hit).count()==PHYSICAL{
            self.state+=1;
            self.visited.fill(false);
        }
        Ok(Some(self.byte_count-usize::from(self.case==Partial)))
    }
}

fn exercise(wire:&mut Replay,trace:&mut Trace,trial:&mut bool,signature:u64)->io::Result<()>{
    let id=if wire.case==Foreign{(0x0c45,0x80b6)}else{USB};
    let name=if wire.case==WrongProduct{"BOOM68-USB PRO"}else{"boom68-usb"};
    ensure(identity(id,name),"foreign BOOM68 identity")?;
    let input=if wire.case==WrongShape{63}else{wire.byte_count};
    let mut shallow=false;
    let stroke=if wire.case==LongAxis{340.0}else{330.0};
    let result=run(wire,(input,wire.byte_count),signature,|keys,classes|{
        for (i,&key) in keys.iter().enumerate(){classes[i]=u8::from(matches!(key,4|26|44));}
    },||*trial=true,|d|{
        if d[41]>0.0 && !shallow{
            ensure(d[41]==124.0/stroke,"BOOM68 stroke")?;
            shallow=true;
        }
        trace.frame(d)
    });
    if result.is_ok()&&trace.frames>0{ensure(shallow,"BOOM68 scale proof")?;}
    result
}

pub(crate) fn qualify()->io::Result<Receipt>{
    let mut receipt=Receipt::default();
    let mut readonly=true;
    let mut retained=crate::vendor_hid::sonix::retention();
    let mut subscribed=true;
    let signature=(0xc000..0x1358c).fold(1469598103934665603u64,|h,i|
        (h^(rom(i) as u64)).wrapping_mul(1099511628211));
    for case in [Stock,Aliases,Unbound,NoAssignments,Factory,Unknown,Remap,Version,Short,Single,
        NoCache,FirstZero,DifferentCode,UnavailableCode,Reordered,Extra,DefaultAxis,LongAxis]{
        let mut wire=Replay::new(case);
        let mut trace=Trace::default();
        let mut trial=false;
        exercise(&mut wire,&mut trace,&mut trial,signature)?;
        ensure(wire.state==5&&wire.stopped&&wire.forbidden==0,"BOOM68 transport lifecycle")?;
        ensure(wire.map.len()==PHYSICAL && trace.peak==PHYSICAL&&trace.intermediate&&trace.full,"BOOM68 physical table")?;
        ensure(trial==matches!(case,DifferentCode|UnavailableCode)&&
            (if trial{wire.ram==0&&wire.status>2}else{wire.status==0&&wire.ram>2}),"BOOM68 getter selection")?;
        match case{
            FirstZero=>ensure(trace.first_neutral,"BOOM68 initial zero")?,
            Aliases=>ensure(wire.map.iter().all(|k|k.1==4),"BOOM68 assignment aliases")?,
            Remap|NoCache=>ensure(wire.map.contains(&(26,27)),"BOOM68 remap")?,
            Unbound|Unknown=>ensure(wire.map.iter().all(|k|k.1==0),"BOOM68 unbound")?,
            Single=>ensure(wire.map.iter().filter(|k|k.1!=0).count()==1,"BOOM68 sparse assignment")?,
            _=>ensure(wire.map.iter().all(|k|k.0==k.1),"BOOM68 default assignments")?,
        }
        readonly&=wire.forbidden==0;
        retained&=wire.fields&&wire.summaries>=2;
        subscribed&=wire.writes>0&&wire.reads>0&&trace.frames>1;
        receipt.sample(&trace)?;
    }
    for case in [Foreign,WrongShape,Inaccessible,Stopped,Partial,Conflict,InvalidDepth,Echo,Ambiguous,
        BadStatus,CancelAfterRead,NoDepth,WrongProduct,EchoCode]{
        let mut wire=Replay::new(case);
        let mut trace=Trace::default();
        let mut trial=false;
        let result=exercise(&mut wire,&mut trace,&mut trial,signature);
        let denied=matches!(case,Foreign|WrongShape|Inaccessible|Stopped|Conflict|WrongProduct);
        let safe=(!denied||wire.writes==0)&&wire.forbidden==0&&trace.frames==0;
        if matches!(case,Echo|Ambiguous|BadStatus|EchoCode){ensure(wire.status==1&&wire.ram==0,"BOOM68 wrong fallback")?;}
        receipt.refused(safe&&(result.is_err()||wire.stopped),"BOOM68 unsafe acceptance")?;
    }
    // Cancel while *all* real channels have depth. Normal releases cannot
    // mask a missing publisher clear on the stop path.
    let mut wire=Replay::new(Stock);
    wire.active_disconnect=true;
    let mut trace=Trace::default();
    exercise(&mut wire,&mut trace,&mut false,signature)?;
    ensure(wire.state==2&&wire.stopped&&trace.peak==PHYSICAL&&trace.released&&trace.final_neutral,"BOOM68 active disconnect")?;
    ensure(retained,"BOOM68 evidence fields")?;
    receipt.record("physical_channels",FACTORY.iter().filter(|&&k|k!=0).count());
    receipt.record("proof_to_subscribe",subscribed as usize);
    receipt.record("readonly",readonly as usize);
    receipt.record("monitor_commands",usize::from(!readonly));
    receipt.record("device_info_commands",usize::from(!readonly));
    receipt.record("log_fields_retained",retained as usize);
    Ok(receipt)
}
#[test]fn full_transport_acceptance(){qualify().unwrap();}
