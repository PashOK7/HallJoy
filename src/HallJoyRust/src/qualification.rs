//! In-image, offline qualification of the same protocol drivers used for live
//! devices. Each suite supplies only simulated transport. CLI checks run
//! before instance acquisition, settings, real HID discovery and pad output.
use crate::Depths;
mod ak980;
mod apex;
mod cloud98;
mod frames;
mod g512x;
mod hid;
pub(crate) mod matrix;
mod usb;
pub use hid::hero as check_hero;
mod mapping;
pub(crate) mod replay;
mod shark;
use std::collections::BTreeMap;
use std::io;

pub(crate) fn ensure(ok: bool, context: &'static str) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::Error::new(io::ErrorKind::InvalidData, context))
    }
}

#[derive(Default)]
pub(crate) struct Trace {
    pub frames: usize,
    pub peak: usize,
    pub first_neutral: bool,
    pub released: bool,
    pub final_neutral: bool,
    pub range_ok: bool,
    pub intermediate: bool,
    pub full: bool,
}
impl Trace {
    pub fn frame(&mut self, values: &Depths) -> io::Result<()> {
        let mut active = 0;
        for &sample in values {
            ensure((0.0..=1.0).contains(&sample), "invalid sample")?;
            if sample > 0.0 {
                active += 1;
                self.intermediate |= sample < 1.0;
                self.full |= sample == 1.0;
            }
        }
        self.range_ok = true;
        if self.frames == 0 {
            self.first_neutral = active == 0;
        }
        self.released |= self.peak != 0 && active == 0;
        self.final_neutral = active == 0;
        self.frames += 1;
        self.peak = self.peak.max(active);
        Ok(())
    }
    pub fn chord(&self) -> io::Result<()> {
        ensure(
            self.frames >= 2
                && self.peak >= 2
                && self.range_ok
                && self.released
                && self.final_neutral,
            "missing simultaneous input or neutral release",
        )
    }
}
#[derive(Default)]
pub struct Receipt {
    positive: usize,
    negative: usize,
    fields: BTreeMap<&'static str, usize>,
}
impl Receipt {
    pub(crate) fn sample(&mut self, trace: &Trace) -> io::Result<()> {
        trace.chord()?;
        self.positive += 1;
        for (field, tested) in [
            ("first_sample", trace.frames > 0),
            ("multikey", trace.peak > 1),
            ("release", trace.released),
            ("cleanup", trace.final_neutral),
        ] {
            self.fields
                .entry(field)
                .and_modify(|v| *v &= tested as usize)
                .or_insert(tested as usize);
        }
        Ok(())
    }
    pub(crate) fn refused(&mut self, ok: bool, case: &'static str) -> io::Result<()> {
        ensure(ok, case)?;
        self.negative += 1;
        Ok(())
    }
    pub(crate) fn record(&mut self, name: &'static str, n: usize) {
        self.fields.insert(name, n);
    }
    pub fn format(&self, marker: &str) -> io::Result<String> {
        use std::fmt::Write;
        ensure(
            self.positive > 0 && self.negative > 0,
            "qualification incomplete",
        )?;
        let mut line = format!(
            "{marker}=PASS scenarios={} negatives={} hardware_opened=0",
            self.positive, self.negative
        );
        for (name, n) in &self.fields {
            write!(&mut line, " {name}={n}").unwrap();
        }
        Ok(line)
    }
}

pub fn run(flag: &str) -> Option<io::Result<String>> {
    use crate::vendor_hid;
    let (name, receipt) = match flag {
        "--halljoy-boom68-self-test" => ("BOOM68_SELF_TEST", vendor_hid::boom68::qualify()),
        "--halljoy-madlions-nano68-self-test" => (
            "MADLIONS_NANO68_SELF_TEST",
            vendor_hid::mhub::fixture::qualify(vendor_hid::mhub::fixture::Board::Nano),
        ),
        "--halljoy-furycube-m30he-self-test" => (
            "FURYCUBE_M30HE_SELF_TEST",
            vendor_hid::mhub::fixture::qualify(vendor_hid::mhub::fixture::Board::Fury),
        ),
        "--halljoy-ace68gt-self-test" => (
            "ACE68GT_SELF_TEST",
            vendor_hid::mhub::fixture::qualify(vendor_hid::mhub::fixture::Board::Ace68),
        ),
        "--halljoy-ace60-self-test" => (
            "ACE60_SELF_TEST",
            vendor_hid::mhub::fixture::qualify(vendor_hid::mhub::fixture::Board::Ace60),
        ),
        "--halljoy-mchose-gt75-self-test" => (
            "MCHOSE_GT75_SELF_TEST",
            vendor_hid::mhub::fixture::qualify(vendor_hid::mhub::fixture::Board::Gt75),
        ),
        "--halljoy-ace68iii-self-test" => (
            "ACE68III_SELF_TEST",
            vendor_hid::mhub::fixture::qualify(vendor_hid::mhub::fixture::Board::AirIII),
        ),
        "--halljoy-open-air75-self-test" => ("OPEN_AIR75_SELF_TEST", usb::air75()),
        "--halljoy-magcore87-self-test" => ("MAGCORE87_SELF_TEST", usb::magcore()),
        "--halljoy-he80-self-test" => ("HE80_SELF_TEST", usb::sonix(false)),
        "--halljoy-bkx68-self-test" => ("BKX68_SELF_TEST", usb::sonix(true)),
        "--halljoy-keychron-stock-self-test" => (
            "KEYCHRON_STOCK_SELF_TEST",
            crate::keychron_hid::fixture::qualify(),
        ),
        "--halljoy-dark-project-gamma-self-test" => {
            ("DARK_PROJECT_GAMMA_SELF_TEST", matrix::gamma())
        }
        "--halljoy-atk-rs8-air-self-test" => ("ATK_RS8_AIR_SELF_TEST", matrix::rs8()),
        "--halljoy-logitech-g512x75-self-test" => ("G512X75_SELF_TEST", g512x::qualify()),
        "--halljoy-atk-rs6-v2-self-test" => ("ATK_RS6_V2_SELF_TEST", matrix::rs6()),
        "--halljoy-fizz-self-test" => (
            "FIZZ_SELF_TEST", crate::w669::fixture::qualify_fizz(),
        ),
        "--halljoy-dharma-self-test" => (
            "DHARMA_SELF_TEST", crate::w669::fixture::qualify_dharma(),
        ),
        "--halljoy-aula-win68-self-test" => {
            ("AULA_WIN68_SELF_TEST", crate::w669::fixture::qualify())
        }
        "--halljoy-otiim-self-test" => ("OTIIM_SELF_TEST", crate::nuphy::fixture::qualify(false)),
        "--halljoy-bloody-ms98-plus-self-test" => (
            "BLOODY_MS98_SELF_TEST", crate::nuphy::fixture::ms98(),
        ),
        "--halljoy-crithit-self-test" => {
            ("CRITHIT_SELF_TEST", crate::nuphy::fixture::qualify(true))
        }
        "--halljoy-mad68he-lightless-self-test" => (
            "MAD68HE_LIGHTLESS_SELF_TEST",
            crate::madlions_hid::fixture::qualify(),
        ),
        "--halljoy-apex-mini-usb-self-test" => ("APEX_MINI_USB_SELF_TEST", apex::mini(false)),
        "--halljoy-apex-mini-radio-self-test" => ("APEX_MINI_RADIO_SELF_TEST", apex::mini(true)),
        "--halljoy-apex-gen3-usb-self-test" => ("APEX_GEN3_USB_SELF_TEST", apex::gen3()),
        "--halljoy-spark-su75-self-test" => (
            "SPARK_SU75_SELF_TEST",
            vendor_hid::sparklink::fixture::qualify(),
        ),
        "--halljoy-hz94-admission-self-test" => (
            "HZ94_ADMISSION_SELF_TEST",
            vendor_hid::witmod::fixture::qualify(false),
        ),
        "--halljoy-viper-admission-self-test" => (
            "VIPER_ADMISSION_SELF_TEST",
            vendor_hid::witmod::fixture::qualify(true),
        ),
        "--halljoy-ak980-diagnostic-self-test" => ("AK980_DIAGNOSTIC_SELF_TEST", ak980::qualify()),
        "--halljoy-cloud98-self-test" => ("CLOUD98_SELF_TEST", cloud98::qualify()),
        "--halljoy-akko-tac75-ry-self-test" => (
            "TAC75_RY_SELF_TEST",
            crate::rongyuan_stream::fixture::qualify(2782),
        ),
        "--halljoy-akko-tac75-self-test" => {
            ("TAC75_SELF_TEST", vendor_hid::addressed::fixture::qualify())
        }
        "--halljoy-fun68-3091-self-test" => (
            "FUN68_3091_SELF_TEST",
            vendor_hid::rongyuan_snapshot::fixture::qualify(3091),
        ),
        "--halljoy-akko3113-self-test" => (
            "AKKO3113_SELF_TEST",
            vendor_hid::rongyuan_snapshot::fixture::qualify(3113),
        ),
        "--halljoy-akko3131-self-test" => (
            "AKKO3131_SELF_TEST",
            vendor_hid::rongyuan_snapshot::fixture::qualify(3131),
        ),
        "--halljoy-akko3163-self-test" => (
            "AKKO3163_SELF_TEST",
            vendor_hid::rongyuan_snapshot::fixture::qualify(3163),
        ),
        "--halljoy-mg75s-self-test" => (
            "MG75S_SELF_TEST",
            vendor_hid::rongyuan_snapshot::fixture::qualify(1674),
        ),
        "--halljoy-fun60-max-self-test" => (
            "FUN60_MAX_SELF_TEST",
            crate::rongyuan_stream::fixture::qualify(2306),
        ),
        "--halljoy-fun87-he-self-test" => (
            "FUN87_HE_SELF_TEST",
            crate::rongyuan_stream::fixture::qualify(4088),
        ),
        "--halljoy-urx-core75he-self-test" => (
            "URX_CORE75HE_SELF_TEST",
            crate::rongyuan_stream::fixture::qualify(4175),
        ),
        "--halljoy-jedel-kl166-self-test" => (
            "JEDEL_KL166_SELF_TEST",
            crate::rongyuan_stream::fixture::qualify(2729),
        ),
        "--halljoy-hator65-wired-self-test" => (
            "HATOR65_WIRED_SELF_TEST",
            crate::rongyuan_stream::fixture::qualify(2876),
        ),
        "--halljoy-womier-m68-self-test" => (
            "WOMIER_M68_SELF_TEST",
            crate::rongyuan_stream::fixture::qualify(3719),
        ),
        "--halljoy-m1-v5-tmr-self-test" => (
            "M1_V5_TMR_SELF_TEST",
            crate::rongyuan_stream::fixture::qualify(2247),
        ),
        "--halljoy-gamakay-tk75-tmr-self-test" => (
            "GAMAKAY_TK75_TMR_SELF_TEST",
            crate::rongyuan_stream::fixture::qualify(4226),
        ),
        "--halljoy-fun60-ultra-he-self-test" => (
            "FUN60_ULTRA_HE_SELF_TEST",
            crate::rongyuan_stream::fixture::qualify(2381),
        ),
        "--halljoy-ronin-hs65-self-test" => (
            "RONIN_HS65_SELF_TEST",
            crate::rongyuan_stream::fixture::qualify(3669),
        ),
        "--halljoy-akko-5075-v3-self-test" => (
            "AKKO_5075_V3_SELF_TEST",
            crate::rongyuan_stream::fixture::qualify(2807),
        ),
        "--halljoy-akko-5075-v3-rf-self-test" => (
            "AKKO_5075_V3_RF_SELF_TEST",
            crate::rongyuan_stream::receiver::fixture::qualify(2807),
        ),
        "--halljoy-cherry-mx82-self-test" => (
            "CHERRY_MX82_SELF_TEST",
            crate::rongyuan_stream::fixture::qualify(2494),
        ),
        "--halljoy-akko-5075-v5-tmr-self-test" => (
            "AKKO_5075_TMR_SELF_TEST",
            crate::rongyuan_stream::fixture::qualify(3800),
        ),
        "--halljoy-akko-5075-v5-self-test" => (
            "AKKO_5075_SELF_TEST",
            crate::rongyuan_stream::fixture::qualify(3779),
        ),
        "--halljoy-fun60-pro-rf-self-test" => (
            "FUN60_PRO_RF_SELF_TEST",
            crate::rongyuan_stream::receiver::fixture::qualify(2785),
        ),
        "--halljoy-fun60-max-rf-self-test" => (
            "FUN60_MAX_RF_SELF_TEST",
            crate::rongyuan_stream::receiver::fixture::qualify(2306),
        ),
        "--halljoy-gamakay-tk75-tmr-rf-self-test" => (
            "GAMAKAY_TK75_TMR_RF_SELF_TEST",
            crate::rongyuan_stream::receiver::fixture::qualify(4226),
        ),
        "--halljoy-he108-rf-self-test" => (
            "HE108_RF_SELF_TEST",
            crate::rongyuan_stream::receiver::fixture::qualify(3365),
        ),
        "--halljoy-keydous-rf-trace-self-test" => (
            "KEYDOUS_RF_TRACE_SELF_TEST",
            crate::rongyuan_stream::receiver::fixture::qualify(3793),
        ),
        "--halljoy-hator-ultima-self-test" => (
            "HATOR_ULTIMA_SELF_TEST",
            crate::rongyuan_stream::receiver::fixture::qualify(2800),
        ),
        "--halljoy-aula-f75-self-test" => {
            ("AULA_F75_SELF_TEST", vendor_hid::boom68::f75::qualify())
        }
        _ => return standard(flag),
    };
    Some(receipt.and_then(|r| r.format(name)))
}

fn standard(flag: &str) -> Option<io::Result<String>> {
    let (marker, outcome) = match flag {
        "--halljoy-test-sayo-rust" => ("SAYO_O3C", frames::sayo()),
        "--halljoy-test-rust-matrix-frames" => ("RUST_MATRIX", frames::matrix()),
        "--halljoy-test-rust-travel-reports" => ("RUST_TRAVEL", frames::travel()),
        "--halljoy-test-rust-stream-reports" => ("RUST_STREAM", frames::streams()),
        "--halljoy-redsquare-probe-self-test" => (
            "REDSQUARE_PROBE",
            crate::vendor_hid::alumix104::fixture::qualify(),
        ),
        "--halljoy-test-wooting-rust" => ("WOOTING_HID", hid::wooting()),
        "--halljoy-test-madlions-rust" => ("MADLIONS_HID", hid::madlions()),
        "--halljoy-test-razer-rust" => ("RAZER_HID", hid::razer()),
        "--halljoy-test-nuphy-rust" => ("NUPHY_HID", hid::nuphy()),
        "--halljoy-test-drunkdeer-rust" => ("DRUNKDEER_HID", hid::drunkdeer()),
        "--halljoy-na87-native-self-test" => {
            ("NA87_NATIVE", crate::vendor_hid::witmod::fixture::na87())
        }
        "--halljoy-test-keychron-far" => ("KEYCHRON_FAR", crate::keychron_hid::fixture::far()),
        "--halljoy-test-keychron-onboard-frames" => (
            "K4_ONBOARD_FRAMES",
            crate::keychron_depth::fixture::frames(),
        ),
        "--halljoy-k4-depth-session-self-test" => (
            "K4_DEPTH_SESSION",
            crate::keychron_depth::fixture::passive(),
        ),
        "--halljoy-require-k4-onboard" => ("K4_ONBOARD", crate::keychron_depth::fixture::onboard()),
        "--halljoy-mini60-self-test" => ("MINI60_SELF_TEST", hid::mini60()),
        "--halljoy-shark-self-test" => ("SHARK_SELF_TEST", shark::qualify()),
        "--halljoy-rust-mapping-self-test" => ("RUST_MAPPING_SELF_TEST", mapping::qualify()),
        _ => return None,
    };
    Some(outcome.map(|()| format!("{marker}=PASS hardware_opened=0")))
}

#[test]
fn legacy_report_gates_run_offline() {
    for case in [
        "rust-mapping-self-test",
        "mini60-self-test",
        "shark-self-test",
        "test-keychron-far",
        "test-keychron-onboard-frames",
        "k4-depth-session-self-test",
        "require-k4-onboard",
        "test-wooting-rust",
        "test-madlions-rust",
        "test-razer-rust",
        "test-nuphy-rust",
        "test-drunkdeer-rust",
        "na87-native-self-test",
        "test-sayo-rust",
        "test-rust-matrix-frames",
        "test-rust-travel-reports",
        "test-rust-stream-reports",
        "redsquare-probe-self-test",
    ] {
        let value = run(&format!("--halljoy-{case}"))
            .unwrap()
            .unwrap_or_else(|e| panic!("{case}: {e}"));
        assert!(value.ends_with("=PASS hardware_opened=0"));
    }
    assert!(run("--halljoy-nonexistent").is_none());
}
