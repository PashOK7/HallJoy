//! Snapshot of an accepted MIDI attack. The hot path only copies fixed-size
//! fields. Formatting runs on the support worker, outside the input mixer.
use super::{AttackState, HEAD, MotionTrace, POINTS, Report, TouchConfig};
use std::fmt::Write;

#[derive(Clone)]
pub struct Attack {
    source: u64,
    sequence: u64,
    key: u16,
    code: u16,
    velocity: u8,
    report: Report,
    config: TouchConfig,
    motion: MotionTrace,
}

impl Attack {
    pub(in crate::midi) fn capture(
        state: &AttackState,
        motion: &MotionTrace,
        config: &TouchConfig,
        source: u64,
        sequence: u64,
        key: u16,
        code: u16,
    ) -> Self {
        Self {
            source,
            sequence,
            key,
            code,
            velocity: state.velocity,
            report: state.last,
            config: config.clone(),
            motion: motion.clone(),
        }
    }

    /// The common desktop mixer has applied the active layout already.
    /// A logical slot cannot prove a switch position, so leave physical unknown.
    pub fn write(
        &self,
        out: &mut String,
        uptime_ms: u64,
        id: u64,
        session: u64,
        epoch: u64,
        consumer_us: u64,
    ) {
        let c = &self.config;
        let t = self.report;
        let m = &self.motion;
        let address = self.code - 1;
        writeln!(out,"uptime_ms={uptime_ms} evidence.midi.attack id={id} epoch={epoch} source={} connection={} input_seq={} physical=0 hid={} note={} channel={} consumer_us={consumer_us} trigger_us={} session={session} key_space=profile",
            self.source,self.source,self.sequence,self.key,address%128,address/128+1,m.trigger_us).unwrap();
        let [a, b, d, e, f] = c.level;
        writeln!(out,"uptime_ms={uptime_ms} evidence.midi.velocity id={id} velocity={} speed={} travel={} interval_us={} quality={} samples={} rising={} full_speed={} attack={} release={} noise={} curve={a},{b},{d},{e},{f}",
            self.velocity,t.speed,t.travel,t.interval_us,t.quality,m.count,m.observations,c.full_speed,c.attack,c.release,c.noise).unwrap();
        writeln!(out,"uptime_ms={uptime_ms} evidence.midi.interval id={id} start_depth={} start_us={} prior_depth={} prior_us={} prior_timed={} anchor_depth={} anchor_us={} trigger_depth={} measured={} gap={} reversed={}",
            m.start_depth,m.start_us,m.prior_depth,m.prior_us,m.prior_timed as u8,m.anchor_depth,m.anchor_us,m.trigger_depth,m.measured as u8,m.gap as u8,m.reversed as u8).unwrap();
        writeln!(out,"uptime_ms={uptime_ms} evidence.midi.selection id={id} version=2 onset_selected={} onset_known={} onset_depth={} onset_us={} selected_end_depth={} selected_end_us={}",
            m.onset_selected as u8,m.onset_known as u8,m.onset_depth,m.onset_us,m.end_depth,m.end_us).unwrap();
        if c.version == 2 {
            let [a, b, d, e, f] = c.speed;
            writeln!(
                out,
                "uptime_ms={uptime_ms} evidence.midi.curve id={id} version=2 x={a},{b},{d},{e},{f}"
            )
            .unwrap();
        }
        let count = m.count as usize;
        let kept = count.min(POINTS);
        for i in 0..kept {
            if i % 4 == 0 {
                write!(out,"uptime_ms={uptime_ms} evidence.midi.motion id={id} first={i} ago_us_depth_flags=").unwrap();
            } else {
                out.push(',');
            }
            // MotionTrace preserves the first four changes and rotates the last twelve.
            let index = if i < HEAD {
                i
            } else {
                HEAD + (count - kept + i - HEAD) % (POINTS - HEAD)
            };
            let p = m.points[index];
            let flags = u8::from(p.snapshot) | (u8::from(p.timestamp_known) << 1);
            write!(
                out,
                "{}/{}/{flags}",
                m.trigger_us.saturating_sub(p.time_us),
                p.depth
            )
            .unwrap();
            if i % 4 == 3 || i + 1 == kept {
                out.push('\n');
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::midi::Input;

    #[test]
    fn trace_wrap_preserves_first_four_and_latest_twelve_in_order() {
        let mut m = MotionTrace::default();
        for i in 0..33 {
            m.add(
                i,
                i as u64,
                &Input {
                    milli: i,
                    available: true,
                    snapshot: true,
                    timestamp_known: true,
                    acquired_unchanged: false,
                    depth: 0.,
                },
            );
        }
        m.trigger_us = 32;
        let config = TouchConfig {
            version: 2,
            attack: 700,
            release: 200,
            noise: 3,
            full_speed: 20000,
            speed: [0, 1, 2, 3, 20000],
            level: [1, 20, 40, 60, 127],
        };
        let record = Attack::capture(&AttackState::default(), &m, &config, 7, 9, 12, 190);
        let mut text = String::new();
        record.write(&mut text, 12, 1, 6, 2, 33);
        assert!(text.contains("hid=12 note=61 channel=2"));
        assert!(text.contains("samples=33"));
        assert!(text.contains("x=0,1,2,3,20000"));
        let lines: Vec<_> = text
            .lines()
            .filter_map(|line| line.split_once("ago_us_depth_flags=").map(|(_, x)| x))
            .collect();
        assert_eq!(
            lines,
            [
                "32/0/3,31/1/3,30/2/3,29/3/3",
                "11/21/3,10/22/3,9/23/3,8/24/3",
                "7/25/3,6/26/3,5/27/3,4/28/3",
                "3/29/3,2/30/3,1/31/3,0/32/3"
            ]
        );
    }
}
