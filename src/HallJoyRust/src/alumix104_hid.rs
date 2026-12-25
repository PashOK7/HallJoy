//! Red Square Yotei. 55 FB is a diagnostic of the *selected* sensor.
//! No Publisher, no depth callback, no digit-to-analog substitution.
//! V1.11 cannot report simultaneous key positions or reliable releases.
use super::{Output, Transport};
use std::{io, time::Duration};
pub const USB: (u16,u16) = (0x0c45,0x80ac);
pub const PRODUCT: &str = "Alumix 104 Yotei Magnetic";
pub const COLLECTION: u32 = 0xff68_0061;

pub fn identity(id:(u16,u16), product:&str) -> bool {
    id==USB && product.trim_end_matches(['\r','\n'])==PRODUCT
}

#[derive(Clone,Copy,Debug,Default)]
pub struct Summary {
    pub reports:u64,
    pub samples:u64,
    pub released:u64,
    pub positions:u32,
    pub invalid:u64,
    pub other:u64,
    pub idle:u64,
    pub max_gap_ms:u64,
    pub ack_on:u64,
    pub ack_off:u64,
    pub final_write:bool,
    pub final_ack:bool,
}

#[derive(Default)]
struct Trace {
    seen:u128, last:Option<Duration>, summary:Summary
}

impl Trace {
    fn push(&mut self, now: Duration, report:&[u8;65], len:usize){
        let s=&mut self.summary;
        s.reports+=1;
        if let Some(then)=self.last.replace(now){
            s.max_gap_ms=s.max_gap_ms.max(now.saturating_sub(then).as_millis() as u64);
        }
        if len!=64 {s.invalid+=1; return;}
        match report[1..3] {
            [0x55,0x66] => s.ack_on+=1,
            [0x55,0x67] => s.ack_off+=1,
            [0x55,0xfb] => {
                let mut fields=[0;4];
                if !crate::driveall::halljoy_alumix104_travel(report,&mut fields) ||
                    (fields[1]!=0 && fields[2]==0) {s.invalid+=1;return;}
                self.seen |= 1u128 << fields[0];
                s.positions=self.seen.count_ones();
                s.samples+=1;
                s.released+=u64::from(fields[1]==0);
            }
            _ => s.other+=1,
        }
    }
}

fn mode(io:&mut impl Transport, command:u8) -> io::Result<()> {
    let mut bytes=[0;64];
    bytes[..2].copy_from_slice(&[0xaa, command]);
    io.write(&bytes,Output::Interrupt)
}

fn finish(io:&mut impl Transport, trace:&mut Trace) -> io::Result<()> {
    mode(io,0x67).or_else(|_|mode(io,0x67))?;
    trace.summary.final_write=true;
    let old=trace.summary.ack_off;
    let mut packet=[0;65];
    for _ in 0..8 {
        let until=io.now()+Duration::from_millis(100);
        if let Some(n)=io.read_cleanup(&mut packet[1..],until)? {
            trace.push(io.now(),&packet,n);
            if trace.summary.ack_off>old { trace.summary.final_ack=true;return Ok(()); }
        }
    }
    Err(io::Error::new(io::ErrorKind::TimedOut,"Alumix 104 did not acknowledge OFF"))
}

pub fn observe(io:&mut impl Transport, mut emit:impl FnMut(Summary)) -> io::Result<()> {
    if io.cancelled(){return Ok(());}
    let mut trace=Trace::default();
    let result=(||{
        mode(io,0x67)?;
        if io.cancelled(){return Ok(());}
        mode(io,0x66)?;
        let mut packet=[0;65];
        let mut next=io.now()+Duration::from_secs(1);
        while !io.cancelled(){
            let until=io.now()+Duration::from_millis(250);
            if let Some(n)=io.read(&mut packet[1..],until)?{
                trace.push(io.now(), &packet,n);
            } else if !io.cancelled(){
                trace.summary.idle+=1;
            }
            if io.now()>=next{
                emit(trace.summary);
                next=io.now()+Duration::from_secs(1);
            }
        }
        Ok(())
    })();
    let cleanup=finish(io,&mut trace);
    emit(trace.summary);
    result.and(cleanup)
}

pub(crate) mod fixture {
    use super::*;
    use crate::qualification::ensure;
    #[derive(Default)]
    struct Bus {
        commands:Vec<u8>, read:usize, fail:Option<usize>,
        no_ack:bool,cleanup:usize,broken:bool
    }
    impl Transport for Bus {
        fn now(&self)->Duration {Duration::from_millis(self.read as u64*251)}
        fn cancelled(&self)->bool {self.read>=8}
        fn write(&mut self,packet:&[u8],output:Output)->io::Result<()> {
            ensure(output==Output::Interrupt && packet.len()==64 && packet[0]==0xaa,"Yotei mode report")?;
            ensure(matches!(packet[1],0x66|0x67)&&packet[2..].iter().all(|&v|v==0),"Yotei unexpected command")?;
            self.commands.push(packet[1]);
            if Some(self.commands.len())==self.fail{return Err(io::ErrorKind::WriteZero.into());}
            Ok(())
        }
        fn read(&mut self,out:&mut [u8],end:Duration)->io::Result<Option<usize>>{
            ensure(end==self.now()+Duration::from_millis(250),"Yotei read budget")?;
            if self.broken {return Err(io::ErrorKind::BrokenPipe.into());}
            self.read+=1;out.fill(0);
            out[0]=0x55;out[1]=0xfb;
            match self.read{
                1=>out[1]=0x67,2=>out[1]=0x66,3=>out[2]=121,4=>out[10]=1,
                5=>{out[2]=49;out[10]=77;out[12]=35;},6=>out[2]=49,_=>return Ok(None),
            }
            Ok(Some(64))
        }
        fn read_cleanup(&mut self,out:&mut [u8],_:Duration)->io::Result<Option<usize>>{
            self.cleanup+=1;
            if self.no_ack {return Ok(None);}
            out.fill(0);out[..2].copy_from_slice(&[0x55,0x67]);Ok(Some(64))
        }
        fn wait(&self,_:Duration){unreachable!()}
        fn require_idle(&mut self)->io::Result<()> {unreachable!()}
        fn discard_pending(&mut self)->io::Result<()> {unreachable!()}
    }
    pub(crate) fn qualify()->io::Result<()>{
        let mut last=Summary::default();let mut io=Bus::default();
        observe(&mut io,|s|last=s)?;
        ensure(io.commands==[0x67,0x66,0x67]&&last.final_ack&&last.final_write,"Yotei start and cleanup")?;
        ensure((last.ack_on,last.ack_off,last.positions,last.invalid,last.samples,last.released,last.idle)==(1,2,1,2,2,1,1),"Yotei selected sensor")?;
        ensure(identity(USB,PRODUCT)&&!identity(USB,"Alumix 104 Arita WL")&&!identity((0x0c45,0x80a2),PRODUCT),"Yotei product exclusion")?;
        let mut io=Bus{no_ack:true,..Bus::default()};
        ensure(observe(&mut io,|_|{}).is_err_and(|e|e.kind()==io::ErrorKind::TimedOut)&&io.cleanup==8,"Yotei stale cleanup acknowledgement")
    }
    #[test]
    fn selected_sensor_never_becomes_a_live_source(){qualify().unwrap();}
    #[test]
    fn cleanup_retries_after_transport_failures(){
        for i in 1..=3 {
            let mut io=Bus{fail:Some(i),..Bus::default()};
            assert_eq!(observe(&mut io,|_|{}).is_err(),i<3);
            assert_eq!(io.commands.last(),Some(&0x67));
            assert_eq!(io.commands.len(),i+1);
        }
        let mut io=Bus{broken:true,..Bus::default()};
        assert!(observe(&mut io,|_|{}).is_err());assert_eq!(io.commands,[0x67,0x66,0x67]);
    }
}
