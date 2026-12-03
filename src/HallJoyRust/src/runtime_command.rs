//! Platform-independent commands for the single-owner input lifecycle.

#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    Active,
    PauseRequested,
    Neutralizing,
    StoppingProviders,
    ReleasingLeases,
    Paused,
    ResumeRequested,
    Enumerating,
    ProvingCapabilities,
    PublishingNeutralGeneration,
    PauseFaulted,
}

#[derive(Clone, Copy)]
pub enum Command {
    RequestPause,
    RequestResume,
    AdvancePause,
    AdvanceResume,
    ConfirmAdmission,
    AbortResume,
    Fault,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Accepted,
    NoChange,
    Rejected,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Snapshot {
    pub state: State,
    pub generation: u64,
    pub native_error: u32,
    pub opens_admitted: bool,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            state: State::Paused,
            generation: 0,
            native_error: 0,
            opens_admitted: false,
        }
    }
}

impl Snapshot {
    fn begin(&mut self, state: State) {
        self.state = state;
        self.generation = self.generation.wrapping_add(1);
        self.native_error = 0;
        self.opens_admitted = false;
    }

    /// The host acknowledges operations only after they have completed.
    /// No platform resources or callbacks are retained by the controller.
    pub fn apply(&mut self, command: Command, native_error: u32) -> Status {
        use Command::*;
        use State::*;
        match (command, self.state) {
            (RequestPause, Active) => self.begin(PauseRequested),
            (
                RequestPause,
                PauseRequested | Neutralizing | StoppingProviders | ReleasingLeases | Paused,
            )
            | (
                RequestResume,
                ResumeRequested
                | Enumerating
                | ProvingCapabilities
                | PublishingNeutralGeneration
                | Active,
            ) => {
                return Status::NoChange;
            }
            (RequestResume, Paused) => self.begin(ResumeRequested),
            (AdvancePause, PauseRequested) => self.state = Neutralizing,
            (AdvancePause, Neutralizing) => self.state = StoppingProviders,
            (AdvancePause, StoppingProviders) => self.state = ReleasingLeases,
            (AdvancePause, ReleasingLeases) => self.state = Paused,
            (AdvanceResume, ResumeRequested) => self.state = Enumerating,
            (AdvanceResume, Enumerating) => self.state = ProvingCapabilities,
            (AdvanceResume, ProvingCapabilities) => self.state = PublishingNeutralGeneration,
            (AdvanceResume, PublishingNeutralGeneration) => self.state = Active,
            (ConfirmAdmission, Active) if !self.opens_admitted => self.opens_admitted = true,
            (
                AbortResume,
                ResumeRequested | Enumerating | ProvingCapabilities | PublishingNeutralGeneration,
            ) => {
                self.state = Paused;
                self.native_error = native_error;
                self.opens_admitted = false;
            }
            (Fault, _) => {
                self.state = PauseFaulted;
                self.native_error = native_error;
                self.opens_admitted = false;
            }
            _ => return Status::Rejected,
        }
        Status::Accepted
    }
}

const STATES: [State; 11] = [
    State::Active,
    State::PauseRequested,
    State::Neutralizing,
    State::StoppingProviders,
    State::ReleasingLeases,
    State::Paused,
    State::ResumeRequested,
    State::Enumerating,
    State::ProvingCapabilities,
    State::PublishingNeutralGeneration,
    State::PauseFaulted,
];
const COMMANDS: [Command; 7] = [
    Command::RequestPause,
    Command::RequestResume,
    Command::AdvancePause,
    Command::AdvanceResume,
    Command::ConfirmAdmission,
    Command::AbortResume,
    Command::Fault,
];

#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct AbiSnapshot {
    generation: u64,
    native_error: u32,
    state: u8,
    opens_admitted: u8,
    reserved: [u8; 2],
}

const _: () = {
    assert!(std::mem::size_of::<AbiSnapshot>() == 16);
    assert!(std::mem::offset_of!(AbiSnapshot, state) == 12);
};

const INVALID: u32 = 3;

/// # Safety
/// A non-null pointer must reference an initialized and exclusively writable
/// `AbiSnapshot` for the duration of this call.
#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_runtime_apply_v1(
    data: *mut AbiSnapshot,
    command: u32,
    native_error: u32,
) -> u32 {
    // SAFETY: Null is accepted; the caller guarantees valid exclusive storage otherwise.
    let Some(data) = (unsafe { data.as_mut() }) else {
        return INVALID;
    };
    let (Some(&state), Some(&command)) = (
        STATES.get(usize::from(data.state)),
        COMMANDS.get(command as usize),
    ) else {
        return INVALID;
    };
    if data.reserved != [0; 2]
        || data.opens_admitted > 1
        || (data.opens_admitted != 0 && state != State::Active)
    {
        return INVALID;
    }
    let mut snapshot = Snapshot {
        state,
        generation: data.generation,
        native_error: data.native_error,
        opens_admitted: data.opens_admitted != 0,
    };
    let status = snapshot.apply(command, native_error);
    if status == Status::Accepted {
        data.generation = snapshot.generation;
        data.native_error = snapshot.native_error;
        data.state = snapshot.state as u8;
        data.opens_admitted = u8::from(snapshot.opens_admitted);
    }
    status as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_confirmed_active_runtime_admits_input() {
        let mut snapshot = Snapshot::default();
        for (command, expected) in [
            (Command::RequestResume, State::ResumeRequested),
            (Command::AdvanceResume, State::Enumerating),
            (Command::AdvanceResume, State::ProvingCapabilities),
            (Command::AdvanceResume, State::PublishingNeutralGeneration),
            (Command::AdvanceResume, State::Active),
        ] {
            assert_eq!(snapshot.apply(command, 0), Status::Accepted);
            assert_eq!(snapshot.state, expected);
            assert!(!snapshot.opens_admitted);
        }
        assert_eq!(
            snapshot.apply(Command::ConfirmAdmission, 0),
            Status::Accepted
        );
        assert!(snapshot.opens_admitted);
        assert_eq!(
            snapshot.apply(Command::ConfirmAdmission, 0),
            Status::Rejected
        );
        assert_eq!(snapshot.apply(Command::RequestPause, 0), Status::Accepted);
        assert!(!snapshot.opens_admitted);
    }

    #[test]
    fn ffi_rejects_malformed_input_without_committing_state() {
        let initial = AbiSnapshot {
            generation: 9,
            native_error: 12,
            state: State::Paused as u8,
            opens_admitted: 0,
            reserved: [0; 2],
        };
        for mut malformed in [
            AbiSnapshot {
                state: 255,
                ..initial
            },
            AbiSnapshot {
                opens_admitted: 2,
                ..initial
            },
            AbiSnapshot {
                opens_admitted: 1,
                ..initial
            },
            AbiSnapshot {
                reserved: [1, 0],
                ..initial
            },
        ] {
            let before = malformed;
            // SAFETY: Each value has exclusive local storage.
            assert_eq!(
                unsafe { halljoy_runtime_apply_v1(&mut malformed, 1, 0) },
                INVALID
            );
            assert_eq!(malformed, before);
        }
        let mut data = initial;
        // SAFETY: The FFI accepts null, and data has exclusive local storage.
        unsafe {
            assert_eq!(
                halljoy_runtime_apply_v1(std::ptr::null_mut(), 1, 0),
                INVALID
            );
            assert_eq!(halljoy_runtime_apply_v1(&mut data, 7, 0), INVALID);
            assert_eq!(data, initial);
            assert_eq!(
                halljoy_runtime_apply_v1(&mut data, 1, 0),
                Status::Accepted as u32
            );
        }
        assert_eq!(data.state, State::ResumeRequested as u8);
        assert_eq!(data.generation, 10);
        assert_eq!(data.native_error, 0);
    }
}
