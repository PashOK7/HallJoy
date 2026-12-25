//! Aggregate Sonix transaction characteristics only. No keyboard text or
//! raw HID data. Spaced summaries and a final record instead of per-key I/O.
use super::Transport;
use std::time::Duration;

#[derive(Default)]
pub struct Summary {
    pub(super) usb:(u16,u16), pub(super) lengths:(usize,usize),
    pub(super) page:u16, pub(super) version:u16, pub(super) metadata:bool,
    pub(super) route:u8, pub(super) mapped:usize, pub(super) code:[u64;2],
    pub(super) queries:u64, pub(super) replies:u64, pub(super) status:u64,
    pub(super) on:u64, pub(super) off:u64, pub(super) ignored:u64,
    batches:u64, samples:u64, zero_first:bool, changes:u64, releases:u64,
    seen:u128, positive:u128, released:u128, held:u128, peak:u32,
    raw_peak:u16, adc:Option<(u16,u16)>, stroke:Option<(u16,u16)>,
    total_us:u64, max_us:u64, next:Duration, start:Duration,
}

fn include(range:&mut Option<(u16,u16)>,v:u16){
    *range=Some(range.map_or((v,v),|(lo,hi)|(lo.min(v),hi.max(v))));
}

impl Summary {
    pub(super) fn new(usb:(u16,u16),page:u16,lengths:(usize,usize),version:u16)->Self{
        Self{usb,page,lengths,version,..Self::default()}
    }
    pub(super) fn sample(&mut self,slot:usize,value:u16,stroke:u16,adc:Option<u16>,changed:bool){
        if self.samples==0{self.zero_first=value==0;}
        self.samples+=1;
        if changed{self.changes+=1;}
        let bit=1u128<<slot;
        self.seen|=bit;
        if value!=0 {
            self.held|=bit;self.positive|=bit; self.raw_peak=self.raw_peak.max(value);
        }else if self.held&bit!=0{
            self.held&=!bit;self.released|=bit;self.releases+=1;
        }
        if let Some(adc)=adc{include(&mut self.adc,adc);}
        include(&mut self.stroke,stroke);
    }
    pub(super) fn begin(&mut self,at:Duration){self.start=at;}
    pub(super) fn batch(&mut self,io:&mut impl Transport){
        let now=io.now();
        let elapsed=now.saturating_sub(self.start).as_micros() as u64;
        self.max_us=self.max_us.max(elapsed);
        self.total_us=self.total_us.saturating_add(elapsed);
        self.batches+=1;
        self.peak=self.peak.max(self.held.count_ones());
        if now>=self.next{
            io.sonix(self,true);
            self.next=now+Duration::from_secs(2);
        }
    }

    pub fn lines(&self,connected:bool,mut emit:impl FnMut(&str)){
        let s=self;
        let (vid,pid)=self.usb;
        let family=if self.usb==super::boom68::USB{"boom68"}else{"aula_f75"};
        let (min,max)=s.adc.unwrap_or_default();
        let (lo,hi)=s.stroke.unwrap_or_default();
        let avg=s.total_us.checked_div(s.batches).unwrap_or_default();
        let pending=s.positive==0 || s.released!=s.positive;
        let (input,output)=s.lengths;
        let mut write=|key:&str,values:std::fmt::Arguments|{
            let line=format!("evidence.{family}.{key} revision=2 {values}");
            emit(&line);
        };
        write("current",format_args!("vid={vid:04X} pid={pid:04X} page={:04X} input={} output={} identity=1 info_vid=0000 info_pid=0000 firmware_bcd={:04X} connected={} no_analog_yet={}",s.page,input+1,output+1,s.version,u8::from(connected),u8::from(s.samples==0)));
        write("metadata",format_args!("precision_metadata=0 frame_metadata=0 assignments_available={} mapped={} route={} fingerprint0={:016X} fingerprint1={:016X}",s.metadata as u8,s.mapped,s.route,s.code[0],s.code[1]));
        write("control",format_args!("queries={} replies={} status_queries={} monitor_on={} monitor_off={} fixed_delay_us=0",s.queries,s.replies,s.status,s.on,s.off));
        write("depth",format_args!("batches={} samples={} observed_channels={} positive_channels={} released_channels={} release_events={} changes={} held_last={} max_activity={}",s.batches,s.samples,s.seen.count_ones(),s.positive.count_ones(),s.released.count_ones(),s.releases,s.changes,s.held.count_ones(),s.peak));
        write("range",format_args!("raw_peak={} adc_min={min} adc_max={max} adc_available={} stroke_min_tenths={lo} stroke_max_tenths={hi} first_sample_zero={} ignored_slots={}",s.raw_peak,s.adc.is_some() as u8,s.zero_first as u8,s.ignored));
        write("timing",format_args!("mean_batch_us={avg} max_batch_us={} release_observation_pending={} matrix_sampling=per_reply_not_atomic",s.max_us,pending as u8));
        write("units",format_args!("units_basis=depth_cache_0.01mm status_scale_hardware_unverified={} status_range_um={} stream_range=per_frame ram_range=per_axis no_host_expiry=1",u8::from(s.route==1),if family=="boom68"{3300}else{3400}));
    }
}

pub(super) fn retention()->bool {
    let s=Summary{usb:super::boom68::USB,lengths:(64,64),page:0xff68,version:u16::MAX,code:[u64::MAX;2],
        mapped:128,seen:u128::MAX,positive:u128::MAX,released:u128::MAX,held:u128::MAX,
        peak:128,samples:u64::MAX,batches:u64::MAX,queries:u64::MAX,replies:u64::MAX,status:u64::MAX,on:u64::MAX,off:u64::MAX,
        releases:u64::MAX,changes:u64::MAX,raw_peak:u16::MAX,ignored:u64::MAX,adc:Some((0,u16::MAX)),stroke:Some((0,u16::MAX)),
        max_us:u64::MAX,total_us:u64::MAX,..Summary::default()};
    let mut count=0;
    let mut text=String::new();
    s.lines(true,|line|{if line.len()<384{count+=1;text.push_str(line);}});
    count==7&&["no_analog_yet=","release_observation_pending=","status_scale_hardware_unverified=",
        "no_host_expiry=1","adc_available=","held_last="].iter().all(|key|text.contains(key))
}
