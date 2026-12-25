//! 3719 release diagnostics. An OS edge only starts an observation.
//! This module cannot write a sensor value or the published frame.
use super::{Transport,KEY_COUNT,Report};
use std::time::Duration;
type Time=Duration;

#[derive(Clone,Copy,Debug,PartialEq)]
pub enum Source{Pending,Interrupt,Table,Pressed}
#[derive(Clone,Copy,Debug,PartialEq)]
pub enum Evidence{
    Online,
    StreamOnly,
    Summary{pages:u64,presses:u64,releases:u64,stale:u64},
    Release{
        hid:u16,source:Source,age_us:u128,at_up:u16,raw:u16,
        interrupt_raw:u16,interrupt_age_us:Option<u128>,last_table:u16,
        zeros:u32,nonzero:u32,superseded:u32,
    },
}
#[derive(Clone,Copy,Default)]
struct Edge{
    up:Option<Time>,at_up:u16,warned:bool,table:u16,zero:u32,held:u32,stale:u32,
}
#[derive(Clone,Copy,Default)]
struct Reference{down:bool,last:Option<(Time,u16)>,edge:Edge}
pub(super) struct Monitor{
    keys:[u16;128],classes:[u8;128],tracked:Vec<usize>,last:[Reference;128],
    refresh:Time,read:Time,requested:Time,pages:u64,presses:u64,releases:u64,stale:u64,
    failed:usize,
}
impl Monitor{
    pub fn new(keys:[u16;128])->Self{
        Self{keys,classes:[0;128],tracked:Vec::new(),last:[Reference::default();128],
            refresh:Time::ZERO,read:Time::ZERO,requested:Time::ZERO,pages:0,presses:0,releases:0,stale:0,failed:0}
    }
    pub fn scanning(&self)->bool{self.pages!=0||self.failed<3}
    pub fn requested(&mut self,now:Time){self.requested=now;}
    pub fn failure(&mut self,io:&mut impl Transport){
        self.failed+=1;
        if !self.scanning(){io.womier(Evidence::StreamOnly);}
    }
    pub fn finish(&self,io:&mut impl Transport){
        io.womier(Evidence::Summary{pages:self.pages,presses:self.presses,releases:self.releases,stale:self.stale});
    }
    fn end(&mut self,io:&mut impl Transport,slot:usize,raw:u16,source:Source){
        let now=io.elapsed();
        let watch=&mut self.last[slot];
        let e=watch.edge;
        let Some(t)=e.up else{return};
        let age=now.saturating_sub(t);
        if source==Source::Pending{
            if e.warned||age<Duration::from_millis(120){return;}
            watch.edge.warned=true;
        }else{watch.edge=Edge::default();}
        io.womier(Evidence::Release{
            hid:self.keys[slot],source,age_us:age.as_micros(),at_up:e.at_up,raw,
            interrupt_raw:watch.last.map_or(0,|v|v.1),
            interrupt_age_us:watch.last.map(|v|now.saturating_sub(v.0).as_micros()),
            last_table:e.table,zeros:e.zero,nonzero:e.held,superseded:e.stale
        });
    }
    pub fn tick(&mut self,io:&mut impl Transport,bound:&mut impl FnMut(&[u16],&mut[u8]),raw:&[u16;128]){
        let now=io.elapsed();
        if now<self.read{return;}
        self.read=now+Duration::from_millis(2);
        if now>=self.refresh{
            bound(&self.keys,&mut self.classes);
            self.refresh=now+Duration::from_millis(32);
            self.tracked.clear();
            for (i,&k) in self.keys.iter().enumerate(){
                if k>0&&(k as usize)<KEY_COUNT&&self.classes[i]!=0{self.tracked.push(i);}
                else{self.last[i]=Reference::default();}
            }
        }
        if self.tracked.is_empty(){return;}
        let mut down=[false;KEY_COUNT];
        if !io.reference(&mut down){return;}
        for j in 0..self.tracked.len(){
            let i=self.tracked[j];
            let pressed=down[self.keys[i] as usize];
            let was=std::mem::replace(&mut self.last[i].down,pressed);
            if was&&!pressed&&raw[i]>0{
                self.last[i].edge=Edge{up:Some(now),at_up:raw[i],..Default::default()};
            }
            self.end(io,i,raw[i],if pressed{Source::Pressed}else{Source::Pending});
        }
    }
    pub fn interrupt(&mut self,io:&mut impl Transport,slot:usize,raw:u16){
        if self.classes[slot]!=0{
            self.last[slot].last=Some((io.elapsed(),raw));
            if raw==0{self.end(io,slot,raw,Source::Interrupt);}
        }
    }
    pub fn page(&mut self,io:&mut impl Transport,report:&Report,(page,newer):(usize,u32),before:&[u16;128]){
        self.pages+=1;
        self.failed=0;
        if self.pages==1{io.womier(Evidence::Online);}
        for (i,b) in report[1..].chunks_exact(2).enumerate(){
            let slot=32*page+i;
            if self.keys[slot]==0{continue;}
            let stale=newer&(1<<i)!=0;
            let raw=u16::from_le_bytes([b[0],b[1]]);
            let e=&mut self.last[slot].edge;
            if e.up.is_some_and(|t|self.requested>=t){
                e.table=raw;
                e.zero+=u32::from(raw==0);
                e.held+=u32::from(raw!=0);
                e.stale+=u32::from(stale);
            }
            if stale{self.stale+=1;continue;}
            self.presses+=u64::from(before[slot]==0&&raw!=0);
            self.releases+=u64::from(before[slot]!=0&&raw==0);
            if raw==0{self.end(io,slot,0,Source::Table);}
        }
    }
}
