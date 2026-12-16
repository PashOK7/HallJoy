use crate::{ACTION_COUNT, Configuration, Depths, Frame, Input, Mouse, State, build_frame};

#[repr(C)]
struct InputView {
    filtered: *const Depths,
    button_thresholds: *const Depths,
    action_filtered: [*const Depths; ACTION_COUNT],
    mouse_axes: [f32; 2],
    mouse_enabled: u8,
    mouse_target: u8,
}

/// Builds the standard controller frame with the current mapping rules.
///
/// # Safety
/// Non-null pointers must be aligned and valid for their declared types.
/// Input arrays can alias each other and must remain immutable for this call.
/// State and output must be writable and may not alias each other or any input.
/// Only the output may be uninitialized. No borrowed data is retained.
#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_rust_build_frame_v1(
    config: *const Configuration,
    view: *const InputView,
    state: *mut State,
    output: *mut Frame,
) -> u32 {
    if config.is_null() || view.is_null() || state.is_null() || output.is_null() {
        return 0;
    }
    // SAFETY: The caller guarantees valid, non-overlapping input and output storage.
    let (config, view, state) = unsafe { (&*config, &*view, &mut *state) };
    if view.filtered.is_null() || view.button_thresholds.is_null() {
        return 0;
    }
    // SAFETY: The caller guarantees the full array length for non-null row pointers.
    let input = unsafe {
        Input {
            filtered: &*view.filtered,
            button_thresholds: &*view.button_thresholds,
            action_filtered: view.action_filtered.map(|row| row.as_ref()),
            mouse: (view.mouse_enabled != 0).then_some(Mouse {
                right_stick: view.mouse_target != 0,
                axes: view.mouse_axes,
            }),
        }
    };
    // A panic must never unwind into the C++ caller or commit a partial state.
    let mut next = State { ..*state };
    let frame = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        build_frame(config, &input, &mut next)
    }));
    let Ok(frame) = frame else { return 0 };
    *state = next;
    // SAFETY: Output can be uninitialized and does not overlap input or state.
    unsafe { output.write(frame) };
    1
}

#[cfg(test)]
pub(crate) fn desktop_frame(
    config: &Configuration,
    filtered: &Depths,
    thresholds: &Depths,
    state: &mut State,
) -> Frame {
    let view = InputView {
        filtered,
        button_thresholds: thresholds,
        action_filtered: [std::ptr::null(); ACTION_COUNT],
        mouse_axes: [0.; 2],
        mouse_enabled: 0,
        mouse_target: 0,
    };
    let mut output = Frame::default();
    // Same ABI and storage contract as the desktop host.
    assert_eq!(unsafe { halljoy_rust_build_frame_v1(config, &view, state, &mut output) }, 1);
    output
}
