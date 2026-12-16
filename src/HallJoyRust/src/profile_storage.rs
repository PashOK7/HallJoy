use std::{ffi::c_void, slice};

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveStep {
    Prepare = 1,
    Write,
    Flush,
    Validate,
    Replace,
    Cleanup,
}

const EXCEPTION: u32 = u32::MAX;

pub fn save_transaction(mut step: impl FnMut(SaveStep) -> u32) -> (u32, u32) {
    for stage in [
        SaveStep::Prepare,
        SaveStep::Write,
        SaveStep::Flush,
        SaveStep::Validate,
        SaveStep::Replace,
    ] {
        let error = step(stage);
        if error != 0 {
            step(SaveStep::Cleanup);
            return if error == EXCEPTION {
                (6, 1)
            } else {
                (stage as u32, error)
            };
        }
    }
    (0, 0)
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitchStep {
    Prepare = 1,
    SavePrevious,
    SaveSelection,
    Apply,
    RestoreSelection,
}

pub fn switch_profile(mut step: impl FnMut(SwitchStep) -> bool) -> bool {
    if !step(SwitchStep::Prepare)
        || !step(SwitchStep::SavePrevious)
        || !step(SwitchStep::SaveSelection)
    {
        return false;
    }
    if !step(SwitchStep::Apply) {
        step(SwitchStep::RestoreSelection);
        return false;
    }
    true
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryProbe {
    Settings = 1,
    Bindings,
}

/// The ordered paths are current settings, pre-bundle backup, and ordinary backup.
/// Keep the bindings from the selected path, even if an older legacy file exists.
pub fn recover_profile(
    count: u32,
    mut probe: impl FnMut(RecoveryProbe, u32) -> bool,
) -> (Option<u32>, bool) {
    for index in 0..count {
        if probe(RecoveryProbe::Settings, index) && probe(RecoveryProbe::Bindings, index) {
            return (Some(index), true);
        }
    }
    let partial = (0..count).find(|&index| probe(RecoveryProbe::Settings, index));
    if count != 0 {
        probe(RecoveryProbe::Bindings, partial.unwrap_or(0));
    }
    (partial, false)
}

type Step = extern "C" fn(*mut c_void, u32) -> u32;
type Probe = extern "C" fn(*mut c_void, u32, u32) -> u32;

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_profile_save_v1(
    context: *mut c_void,
    step: Step,
    error: &mut u32,
) -> u32 {
    let (stage, native_error) = save_transaction(|stage| step(context, stage as u32));
    *error = native_error;
    stage
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_profile_switch_v1(context: *mut c_void, step: Step) -> u32 {
    u32::from(switch_profile(|stage| step(context, stage as u32) != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_profile_recover_v1(
    count: u32,
    context: *mut c_void,
    probe: Probe,
    complete: &mut u32,
) -> u32 {
    let (selected, pair) =
        recover_profile(count, |kind, index| probe(context, kind as u32, index) != 0);
    *complete = u32::from(pair);
    selected.unwrap_or(u32::MAX)
}

pub fn parse_unsigned(mut text: &[u16], maximum: u32) -> Option<u32> {
    const SPACE: u16 = b' ' as u16;
    const TAB: u16 = b'\t' as u16;
    while let [SPACE | TAB, rest @ ..] = text {
        text = rest;
    }
    while let [rest @ .., SPACE | TAB] = text {
        text = rest;
    }
    let (radix, digits) = match text {
        [48, 88 | 120, rest @ ..] if !rest.is_empty() => (16, rest),
        _ => (10, text),
    };
    if digits.is_empty() {
        return None;
    }
    digits.iter().try_fold(0u32, |value, &unit| {
        let digit = char::from_u32(u32::from(unit))?.to_digit(radix)?;
        let value = value.checked_mul(radix)?.checked_add(digit)?;
        (value <= maximum).then_some(value)
    })
}

/// The Win32 reader supplies a borrowed UTF-16 value without its terminator.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_profile_unsigned_v1(
    text: *const u16,
    size: usize,
    maximum: u32,
    output: &mut u32,
) -> u32 {
    if size == 0 || text.is_null() || !text.is_aligned() || size > isize::MAX as usize / 2 {
        return 0;
    }
    let text = unsafe { slice::from_raw_parts(text, size) };
    let Some(value) = parse_unsigned(text, maximum) else {
        return 0;
    };
    *output = value;
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_save_cleans_up_and_never_replaces_out_of_order() {
        use SaveStep::*;
        let stages = [Prepare, Write, Flush, Validate, Replace];
        for (index, failure) in stages.iter().enumerate() {
            let mut steps = Vec::new();
            assert_eq!(
                save_transaction(|stage| {
                    steps.push(stage);
                    if &stage == failure { 13 } else { 0 }
                }),
                (*failure as u32, 13)
            );
            assert_eq!(&steps[..=index], &stages[..=index]);
            assert_eq!(steps.len(), index + 2);
            assert_eq!(steps.last(), Some(&Cleanup));
        }
        assert_eq!(
            save_transaction(|stage| if stage == Write { EXCEPTION } else { 0 }),
            (6, 1)
        );
        let mut steps = Vec::new();
        assert_eq!(
            save_transaction(|stage| {
                steps.push(stage);
                0
            }),
            (0, 0)
        );
        assert_eq!(steps, stages);
    }

    #[test]
    fn switch_restores_the_persisted_selection_only_after_apply_fails() {
        use SwitchStep::*;
        let order = [
            Prepare,
            SavePrevious,
            SaveSelection,
            Apply,
            RestoreSelection,
        ];
        for (index, failure) in order[..4].iter().enumerate() {
            let mut steps = Vec::new();
            assert!(!switch_profile(|stage| {
                steps.push(stage);
                &stage != failure
            }));
            assert_eq!(steps, order[..if index == 3 { 5 } else { index + 1 }]);
        }
        let mut steps = Vec::new();
        assert!(switch_profile(|stage| {
            steps.push(stage);
            true
        }));
        assert_eq!(steps, order[..4]);
    }

    #[test]
    fn recovery_prefers_complete_pair_and_reuses_the_selected_bindings_source() {
        use RecoveryProbe::*;
        let mut calls = Vec::new();
        assert_eq!(
            recover_profile(3, |probe, index| {
                calls.push((probe, index));
                probe == Settings || index == 1
            }),
            (Some(1), true)
        );
        assert_eq!(
            calls,
            [(Settings, 0), (Bindings, 0), (Settings, 1), (Bindings, 1)]
        );

        calls.clear();
        assert_eq!(
            recover_profile(3, |probe, index| {
                calls.push((probe, index));
                probe == Settings && index == 1
            }),
            (Some(1), false)
        );
        assert_eq!(calls.last(), Some(&(Bindings, 1)));

        calls.clear();
        assert_eq!(
            recover_profile(3, |probe, index| {
                calls.push((probe, index));
                probe == Bindings
            }),
            (None, false)
        );
        assert_eq!(calls.last(), Some(&(Bindings, 0)));
    }

    #[test]
    fn unsigned_ini_retains_exact_numeric_bounds_and_spacing() {
        let number =
            |text: &str, max| parse_unsigned(&text.encode_utf16().collect::<Vec<_>>(), max);
        assert_eq!(number(" \t00042\t ", 42), Some(42));
        assert_eq!(number("4294967295", u32::MAX), Some(u32::MAX));
        assert_eq!(number(" 0x002A ", 42), Some(42));
        assert_eq!(number("0XFFFFFFFF", u32::MAX), Some(u32::MAX));
        assert_eq!(number("0x", u32::MAX), None);
        for text in ["4294967296", "\r42", "4 2", "+42", "４２", "", "  "] {
            assert_eq!(number(text, u32::MAX), None);
        }
        assert_eq!(number("42", 41), None);
    }
}
