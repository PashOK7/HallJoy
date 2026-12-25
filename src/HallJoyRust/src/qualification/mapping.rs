//! End-to-end report, input lifecycle and game profile invariants of the
//! original Windows mapping check, through the native Rust entry points.
use super::ensure;
use crate::{
    ACTION_COUNT, BUTTON_COUNT, COMPOUND_KEY, Configuration, Frame, Input, KEY_COUNT, MASK_CHUNKS,
    SIDE_CAPACITY, SIDE_COUNT, State, build_frame,
};
use std::io;

pub(super) fn qualify() -> io::Result<()> {
    let mut pad = Configuration {
        sides: [[0; SIDE_CAPACITY]; SIDE_COUNT],
        button_masks: [[0; MASK_CHUNKS]; BUTTON_COUNT],
        snappy_joystick: 1,
        last_key_priority: 1,
        sensitivity: 1.,
    };
    pad.sides[0][0] = 4;
    pad.sides[1][0] = 7;
    pad.sides[8][0] = 8;
    pad.button_masks[0][0] = 1 << 7;
    let mut state = State::default();
    let mut thresholds = [0.1; KEY_COUNT];
    thresholds[7] = 0.75;
    let report = |cfg: &Configuration, state: &mut State, left: f32, right: f32, trigger: f32| {
        let mut filtered = [0.; KEY_COUNT];
        filtered[4] = left;
        filtered[7] = right;
        filtered[8] = trigger;
        let mut curved = [0.; KEY_COUNT];
        curved[8] = trigger * 0.5;
        let mut input = Input {
            filtered: &filtered,
            action_filtered: [None; ACTION_COUNT],
            button_thresholds: &thresholds,
            mouse: None,
        };
        input.action_filtered[8] = Some(&curved);
        build_frame(cfg, &input, state)
    };
    ensure(
        report(&pad, &mut state, 0., 0., 0.) == Frame::default(),
        "mapping initial state",
    )?;
    let minus = report(&pad, &mut state, 0.7, 0., 1.);
    ensure(
        minus.axes[0] < 0 && minus.triggers == [128, 0] && minus.buttons == 0,
        "mapping action curve",
    )?;
    let plus = report(&pad, &mut state, 0.7, 0.8, 1.);
    ensure(
        plus.axes[0] > 0 && plus.buttons == 1 && state.last_direction[0] == 1,
        "mapping last direction",
    )?;
    ensure(
        report(&pad, &mut state, 0., 0., 0.) == Frame::default(),
        "mapping release",
    )?;
    pad.sides[9][..2].copy_from_slice(&[4 | COMPOUND_KEY, 7 | COMPOUND_KEY]);
    ensure(
        report(&pad, &mut state, 1., 0., 0.).triggers[1] == 128
            && report(&pad, &mut state, 1., 1., 0.).triggers[1] == 255,
        "compound per-action travel",
    )?;
    lifecycle()?;
    profiles()
}

fn lifecycle() -> io::Result<()> {
    use crate::runtime_command::{Command::*, Snapshot, State, Status};
    let mut input = Snapshot::default();
    for cmd in [RequestResume, AdvanceResume, AdvanceResume, AdvanceResume] {
        ensure(
            input.apply(cmd, 0) == Status::Accepted && !input.opens_admitted,
            "early admission",
        )?;
    }
    ensure(
        input.state == State::PublishingNeutralGeneration
            && input.apply(AbortResume, 42) == Status::Accepted
            && input.state == State::Paused
            && input.native_error == 42
            && !input.opens_admitted,
        "mapping neutral generation rollback",
    )?;
    for cmd in [
        RequestResume,
        AdvanceResume,
        AdvanceResume,
        AdvanceResume,
        AdvanceResume,
        ConfirmAdmission,
    ] {
        ensure(
            input.apply(cmd, 0) == Status::Accepted,
            "mapping lifecycle retry",
        )?;
    }
    ensure(
        input.opens_admitted && input.state == State::Active,
        "mapping closed after retry",
    )?;
    for cmd in [
        RequestPause,
        AdvancePause,
        AdvancePause,
        AdvancePause,
        AdvancePause,
    ] {
        ensure(
            input.apply(cmd, 0) == Status::Accepted && !input.opens_admitted,
            "mapping pause with active admission",
        )?;
    }
    ensure(
        input.state == State::Paused && input.generation == 3,
        "mapping pause generation",
    )
}

fn profiles() -> io::Result<()> {
    use crate::game_profiles::{Selection::*, Tracker, best_match};
    let mut tracker = Tracker::default();
    let rule = best_match(
        "C:/Apps/EMU.EXE",
        "Loaded Game",
        [("emu.exe", ""), ("emu.exe", "Game")].into_iter(),
    );
    ensure(
        rule == Some(1)
            && tracker.update(10, false, rule, true, 0) == Match(1)
            && tracker.tracked() == 10
            && tracker.update(20, false, None, true, 0) == Keep
            && tracker.update(20, false, None, true, 10) == Default,
        "game profile ranking and exit",
    )?;
    tracker.manual_selection();
    ensure(
        tracker.update(20, false, None, true, 0) == Keep
            && tracker.editing()
            && tracker.update(10, false, rule, true, 0) == Match(1)
            && !tracker.editing(),
        "manual game profile",
    )
}
