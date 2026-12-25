//! Transport replay for the read-only snapshot and YC current-cache families.
//! Test order: matrix proof, mapping, neutral, full chord, W up, all up.
use super::*;
use crate::qualification::{Receipt,Trace,ensure};
use std::cell::Cell;

#[derive(Clone,Copy,Debug,PartialEq)]
enum Case{
    Factory,Aliases,Unbound,Single,Unknown,Remap,Poison,Malformed,Missing,
    Legacy,Precision,CacheFull,Incomplete,NewVersion,Late,Echo,Stale,Retained,
    Nonce,Prefix,Metadata,Foreign,Pid,Open,Scale,Invalid,EchoOnly,Short,
    Inconsistent,Cancel,Corrupt,CancelEcho,CancelNonce,CancelRetained
}
use Case::*;

struct Wire{
    model:&'static Model,c:Case,clock:Cell<Duration>,stop:bool,q:Report,last:Report,
    gets:usize,sets:usize,sweep:usize,delayed:bool,waiting:usize,
    nonces:std::collections::BTreeSet<[u8;8]>,board:u32,
    layout:Option<(&'static str,Vec<(u16,u16)>)>,
}
impl Wire{
    fn units(&self)->u32{
        if self.model.cache(){10}else if self.c==Precision{1000}else{200}
    }
    fn raw(&self,idx:usize,sweep:usize)->u16{
        let key=self.model.factory[idx];
        if key==0{return if self.c==Poison{u16::MAX}else{0};}
        if !matches!(sweep,3|4)||(sweep==4&&key==26){return 0;}
        let raw=(self.units()*self.model.range_um/1000)*(idx as u32%5+1)/5;
        (raw-u32::from(self.c==Precision&&key==4&&!self.model.cache())) as u16
    }
    fn assigned(&self,key:u16)->u16{
        match self.c{
            Aliases=>132,Unbound|Unknown=>0,Single if key!=26=>0,Remap if key==26=>82,_=>key
        }
    }
    fn response(&self)->io::Result<Report>{
        let mut buf=[0;65];
        let page=self.q[4] as usize;
        let cache=self.model.cache();
        match self.q[1]{
            0x8f=>{
                buf[1]=0x8f;
                let board=if self.c==Foreign||(self.c==Inconsistent&&self.sets==2){3132}else{self.model.board};
                buf[2..6].copy_from_slice(&board.to_le_bytes());
                let version:u16=if self.c==NewVersion{0x717}else if cache{0x70}else{match board{3091=>0x505,3113=>0x510,_=>0x509}};
                buf[8..10].copy_from_slice(&version.to_le_bytes());
            }
            0x80 if cache=>{buf=self.q;buf[2]=u8::from(self.c==Scale);buf[3]=2;}
            0xe6 if !cache=>{
                if self.c!=Legacy{buf[1..4].copy_from_slice(&[0xe6,0xaa,match self.c{Scale=>7,Precision=>2,_=>1}]);}
            }
            cmd if cmd==if cache{0x85}else{0x84}=>{
                ensure(self.q[2]==255&&self.sweep==1,"snapshot premature profile")?;
                if self.c!=Missing{buf[1..3].copy_from_slice(&[cmd,2]);}
            }
            cmd if cmd==if cache{0x89}else{0x8a}=>{
                let page=if cache{self.q[3] as usize}else{page};
                ensure(self.q[2]==2&&page<8&&self.sweep==1,"snapshot assignment page")?;
                for (i,slot) in buf[1..].chunks_exact_mut(4).enumerate(){
                    let key=self.model.factory[page*16+i];
                    if key==0{continue;}
                    let key=self.assigned(key);
                    if self.c==Unknown{slot[0]=17;}
                    else if key==0x409{slot[0]=10;slot[1]=1;}
                    else{slot[2]=key as u8;}
                }
                if self.c==Malformed||(self.c==Incomplete&&page==7){buf[1]=255;}
            }
            0xe5=>{
                ensure(if cache{self.q[2]==7&&matches!(page,107|108)}else{self.q[2]==0xfe&&page<4},"snapshot wire page")?;
                if cache{
                    if self.c==Prefix&&page==107{buf[1..4].copy_from_slice(&[0x80,0,2]);}
                    for i in 0..64{
                        if let Some(slot)=((page-107)*64+i).checked_sub(13){buf[1+i]=self.raw(slot,self.sweep) as u8;}
                    }
                }else{
                    for (i,raw) in buf[1..].chunks_exact_mut(2).enumerate(){
                        raw.copy_from_slice(&self.raw(page*32+i,self.sweep).to_le_bytes());
                    }
                }
                if self.c==Invalid||(self.c==Corrupt&&self.sweep==4){buf[1..].fill(255);}
            }
            _=>return Err(io::ErrorKind::Unsupported.into())
        }
        Ok(buf)
    }
}
impl FeatureTransport for Wire{
    fn now(&self)->Duration{self.clock.get()}
    fn wait(&self,delay:Duration){self.clock.set(self.now()+delay);}
    fn cancelled(&self)->bool{self.stop}
    fn verified_board(&mut self,b:u32){self.board=b;}
    fn stage_layout(&mut self,p:&'static str,map:&[(u16,u16)])->bool{
        self.layout=Some((p,map.to_vec()));self.c!=CacheFull
    }
    fn set(&mut self,q:Report)->io::Result<()>{
        ensure(self.waiting==0&&self.sets<160&&q[0]==0&&q[1..9].iter().fold(0u8,|a,&b|a.wrapping_add(b))==255,"snapshot SET over pending GET")?;
        self.sets+=1;
        let page=q[4];
        if q[1]==0xe5&&matches!(page,0|107){
            self.sweep+=1;
            if self.sweep==6{self.stop=true;}
        }
        if q[1]==0x80{
            ensure(q[17..].iter().all(|&v|v==255)&&self.nonces.insert(q[9..17].try_into().unwrap()),"MG75S nonce")?;
        }
        if self.model.cache()&&matches!(q[1],0xe5|0x85|0x89){
            ensure(self.q[1]==0x80&&self.last[9..]==self.q[9..],"MG75S request without completed fence")?;
        }
        self.gets=0;
        let complete_page=self.q[1]==0xe5&&self.q[4]==108;
        self.q=q;
        self.waiting=match (self.c,q[1],self.sweep,page){
            (Late,0xe5,3,0|107)|(Echo,0xe5,2,3)=>80,
            (Stale|CancelEcho,0xe5,4,0|107)=>190,
            (Retained,0x80,0,_)=>80,
            (Nonce|CancelNonce,0x80,3,_) if complete_page&&!self.delayed=>190,
            (CancelRetained,0xe5,4,107)=>190,
            (Metadata,0x85|0x89,_,_)=>70,
            _=>0
        };
        self.delayed|=self.waiting!=0;
        Ok(())
    }
    fn get(&mut self)->io::Result<Report>{
        self.gets+=1;
        ensure(self.gets<320,"snapshot pending response exceeded test budget")?;
        if self.q[1]==0xe5{
            if self.c==Short{return Err(io::ErrorKind::UnexpectedEof.into());}
            if self.c==EchoOnly{self.stop=self.gets==200;return Ok(self.q);}
        }
        if self.waiting!=0{
            self.waiting-=1;
            if self.waiting==0&&matches!(self.c,CancelEcho|CancelNonce|CancelRetained){self.stop=true;}
            if matches!(self.c,Nonce|CancelNonce){
                let mut old=self.response()?;old[9]^=1;return Ok(old);
            }
            if matches!(self.c,Retained|CancelRetained|Metadata){return Ok(self.last);}
            let mut echo=self.q;
            if self.c==Late{echo[9..].fill(0);}
            return Ok(echo);
        }
        if self.model.cache()&&self.q[1]!=0x8f&&self.gets==1{return Ok(self.last);}
        self.last=self.response()?;
        Ok(self.last)
    }
}

fn run(model:&'static Model,c:Case,positive:bool)->io::Result<Trace>{
    let cache=model.cache();
    let pid=if c==Pid{0x5030}else if cache&&c!=Echo{0x5009}else{model.pid};
    let mut wire=Wire{
        c,model,clock:Cell::new(Duration::ZERO),stop:c==Cancel,q:[0;65],last:[0;65],
        gets:0,sets:0,sweep:0,delayed:false,waiting:0,nonces:Default::default(),board:0,layout:None,
    };
    let mut tr=Trace::default();
    let mut frames=Vec::new();
    let result=if c==Open{Err(io::ErrorKind::PermissionDenied.into())}else{
        drive(&mut wire,(VENDOR,pid),|d|{
            frames.push(*d);
            tr.frame(d)
        })
    };
    if positive{
        ensure(result?&&wire.stop&&wire.board==model.board&&wire.sweep==6,"snapshot lifecycle")?;
        let stale=matches!(c,Stale|Nonce);
        ensure(frames.len()==4+usize::from(stale)&&tr.first_neutral&&tr.final_neutral
            &&(!stale||frames[2].iter().all(|&d|d==0.)),"snapshot frame order")?;
        if matches!(c,Late|Stale|Nonce|Retained|Metadata)||(!cache&&c==Echo){
            ensure(wire.delayed,"snapshot did not exercise requested delay")?;
        }
        let (name,assignments)=wire.layout.as_ref().ok_or(io::ErrorKind::NotFound)?;
        ensure(!name.is_empty()&&match model.board{
            3163=>*name=="Akko MOD68 HE ANSI",3091=>*name=="MonsGeek FUN68 HE ANSI",_=>true
        },"snapshot layout identity")?;
        let absent=matches!(c,Malformed|Missing|Incomplete);
        for (slot,&key) in model.factory.iter().enumerate().filter(|(_,v)|**v!=0){
            for (sample,idx) in [(3,1),(4,2+usize::from(stale))]{
                let expected=halljoy_ry_depth(wire.raw(slot,sample).into(),wire.units(),model.range_um);
                ensure(frames[idx][key as usize]==expected,"snapshot physical travel")?;
            }
            let mapped=wire.assigned(key);
            ensure(if absent{assignments.is_empty()}else{assignments.contains(&(key,mapped))},"snapshot optional map")?;
        }
        if !absent{
            let actual=crate::verified_layout::remap_depths(&frames[1],assignments);
            ensure(match c{
                Unbound|Unknown=>actual.iter().all(|&n|n==0.),
                Remap=>actual[26]==0.&&actual[82]>=frames[1][26],
                Single=>actual.iter().filter(|&&v|v>0.).count()==1&&actual[26]>0.,
                Aliases=>actual[132]==1.,_=>actual==frames[1],
            },"snapshot logical travel")?;
        }
        ensure(tr.peak==model.factory.iter().filter(|&&k|k!=0).count(),"snapshot physical count")?;
    }else{
        match c{
            Foreign|Pid=>ensure(matches!(result,Ok(false))&&wire.sweep==0,"snapshot foreign identity")?,
            Cancel=>ensure(wire.sets==0,"snapshot cancelled read")?,
            CancelEcho|CancelNonce|CancelRetained|Corrupt=>{
                ensure(tr.peak>1&&tr.final_neutral&&if c==Corrupt{result.is_err()}else{wire.stop&&wire.delayed},"snapshot stale cleanup")?;
            }
            EchoOnly if cache=>ensure(wire.stop,"MG75S pending cancellation")?,
            _=>ensure(result.is_err(),"snapshot malformed accepted")?
        }
    }
    Ok(tr)
}
pub(crate) fn qualify(board:u32)->io::Result<Receipt>{
    let m=MODELS.iter().find(|m|m.board==board).ok_or(io::ErrorKind::NotFound)?;
    let mut r=Receipt::default();
    let mut good=vec![Factory,Aliases,Unbound,Single,Unknown,Remap,Poison,Malformed,Missing,
        Legacy,Precision,CacheFull,Incomplete,NewVersion,Late,Echo,Stale];
    let mut bad=vec![Foreign,Pid,Open,Scale,Invalid,EchoOnly,Short,Inconsistent,Cancel,Corrupt,CancelEcho];
    if m.cache(){
        good.extend([Retained,Nonce,Prefix,Metadata]);
        bad.extend([CancelNonce,CancelRetained]);
    }
    for c in good{
        let t=run(m,c,true).map_err(|e|io::Error::other(format!("{board} {c:?} {e}")))?;
        r.sample(&t)?;
    }
    for c in bad{
        let t=run(m,c,false).map_err(|e|io::Error::other(format!("{board} {c:?} {e}")))?;
        r.refused(t.frames==0||t.final_neutral,"snapshot invalid retained values")?;
    }
    use crate::descriptor::{reports,HATOR_CONTROL};
    let mut other=HATOR_CONTROL.to_vec();other[4]=1;
    r.refused(reports(HATOR_CONTROL).is_some_and(|r|r.rongyuan_control(false))
        &&reports(&other).is_none_or(|r|!r.rongyuan_control(false)),"snapshot control collection")?;
    let mut owners=std::collections::BTreeMap::new();
    for id in [0,1,2]{crate::vendor_hid::unique_candidate(&mut owners,board,id);}
    r.refused(owners.get(&board)==Some(&None),"snapshot duplicate attachment")?;
    r.record("physical_channels",m.factory.iter().filter(|&&k|k!=0).count());
    for k in ["proof_to_subscribe","metadata_optional","read_only","echo_completion","late_page",
        "stale_recovery","pending_cancel","header_echo","layout_autoselect"]{r.record(k,1);}
    if m.cache(){
        r.record("rf_version_command",0x80);
        for k in ["firmware_pinned","nonce_fence","retained_reply","legacy_metadata","two_wire_pages"]{r.record(k,1);}
    }
    Ok(r)
}
#[test]fn snapshot_qualification(){
    for b in [3091,3113,3131,3163,1674]{qualify(b).unwrap();}
}
