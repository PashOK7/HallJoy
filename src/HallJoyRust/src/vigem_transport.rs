use std::{ffi::c_void, ptr};

const MAX_PADS: usize = 4;
const SUCCESS: u32 = 0x20000000;
const BUS_NOT_FOUND: u32 = 0xe0000001;
const INVALID_TARGET: u32 = 0xe0000003;
const TARGET_NOT_PLUGGED_IN: u32 = 0xe0000007;
const INVALID_PARAMETER: u32 = 0xe0000015;
const NO_PAD: u32 = u32::MAX;

type Context = *const c_void;
type Handle = *mut c_void;
type Allocate = extern "C" fn(Context) -> Handle;
type Free = extern "C" fn(Context, Handle);
type TargetCommand = extern "C" fn(Context, Handle, Handle) -> u32;

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) struct Report {
    pub buttons: u16,
    pub left_trigger: u8,
    pub right_trigger: u8,
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
}

#[repr(C)]
struct Api {
    client_allocate: Allocate,
    client_free: Free,
    client_connect: extern "C" fn(Context, Handle) -> u32,
    client_disconnect: Free,
    target_allocate: Allocate,
    target_free: Free,
    target_add: TargetCommand,
    target_remove: TargetCommand,
    target_update: extern "C" fn(Context, Handle, Handle, &Report) -> u32,
}

#[repr(C)]
#[derive(Default)]
struct Target {
    value: Handle,
    added: u8,
}

#[repr(C)]
struct Transport {
    client: Handle,
    targets: [Target; MAX_PADS],
    count: u32,
    connected: u8,
    started: u8,
}

#[repr(u32)]
#[derive(Clone, Copy)]
enum Phase {
    None,
    InvalidState,
    ClientAllocate,
    ClientConnect,
    TargetAllocate,
    TargetAdd,
    InitialNeutral,
    ReportUpdate,
    NeutralUpdate,
    TargetRemove,
}

#[repr(C)]
struct Result {
    error: u32,
    phase: Phase,
    pad: u32,
    neutral_applied: u8,
    targets_removed: u8,
}

impl Result {
    fn new(error: u32, phase: Phase, pad: u32) -> Self {
        Self {
            error,
            phase,
            pad,
            neutral_applied: 0,
            targets_removed: 0,
        }
    }

    fn ok() -> Self {
        Self::new(SUCCESS, Phase::None, NO_PAD)
    }

    fn invalid() -> Self {
        Self::new(INVALID_PARAMETER, Phase::InvalidState, NO_PAD)
    }

    fn record_failure(&mut self, error: u32, phase: Phase, pad: usize) {
        if self.error == SUCCESS {
            self.error = error;
            self.phase = phase;
            self.pad = pad as u32;
        }
    }
}

impl Transport {
    fn start(&mut self, api: &Api, ctx: Context, complete: bool, count: u32) -> Result {
        if !complete
            || !self.client.is_null()
            || self.started != 0
            || count == 0
            || count as usize > MAX_PADS
        {
            return Result::invalid();
        }
        let client = (api.client_allocate)(ctx);
        if client.is_null() {
            return Result::new(BUS_NOT_FOUND, Phase::ClientAllocate, NO_PAD);
        }
        self.client = client;
        self.count = count;
        let error = (api.client_connect)(ctx, client);
        if error != SUCCESS {
            self.cleanup(api, ctx);
            return Result::new(error, Phase::ClientConnect, NO_PAD);
        }
        self.connected = 1;

        for index in 0..count as usize {
            let value = (api.target_allocate)(ctx);
            if value.is_null() {
                self.cleanup(api, ctx);
                return Result::new(INVALID_TARGET, Phase::TargetAllocate, index as u32);
            }
            self.targets[index].value = value;
            let error = (api.target_add)(ctx, client, value);
            if error != SUCCESS {
                self.cleanup(api, ctx);
                return Result::new(error, Phase::TargetAdd, index as u32);
            }
            self.targets[index].added = 1;
        }

        let neutral = Report::default();
        for index in 0..count as usize {
            let error = (api.target_update)(ctx, client, self.targets[index].value, &neutral);
            if error != SUCCESS {
                self.cleanup(api, ctx);
                return Result::new(error, Phase::InitialNeutral, index as u32);
            }
        }
        self.started = 1;
        Result::ok()
    }

    fn apply(
        &self,
        api: &Api,
        ctx: Context,
        count: u32,
        valid: u32,
        reports: &[Report; MAX_PADS],
    ) -> Result {
        if self.started == 0
            || self.client.is_null()
            || count != self.count
            || count as usize > MAX_PADS
            || valid & !((1u32 << count) - 1) != 0
        {
            return Result::invalid();
        }
        for (index, (target, report)) in self
            .targets
            .iter()
            .zip(reports)
            .take(count as usize)
            .enumerate()
        {
            if valid & (1 << index) == 0 {
                continue;
            }
            if target.added == 0 || target.value.is_null() {
                return Result::new(TARGET_NOT_PLUGGED_IN, Phase::InvalidState, index as u32);
            }
            let error = (api.target_update)(ctx, self.client, target.value, report);
            if error != SUCCESS {
                return Result::new(error, Phase::ReportUpdate, index as u32);
            }
        }
        Result::ok()
    }

    fn cleanup(&mut self, api: &Api, ctx: Context) -> Result {
        let mut result = Result::ok();
        result.neutral_applied = 1;
        result.targets_removed = 1;
        let client = self.client;
        let neutral = Report::default();

        for (index, target) in self.targets.iter().enumerate() {
            if target.added == 0 || target.value.is_null() {
                continue;
            }
            let error = (api.target_update)(ctx, client, target.value, &neutral);
            if error != SUCCESS {
                result.neutral_applied = 0;
                result.record_failure(error, Phase::NeutralUpdate, index);
            }
        }
        for (index, target) in self.targets.iter_mut().enumerate() {
            if target.value.is_null() {
                continue;
            }
            if target.added != 0 {
                let error = (api.target_remove)(ctx, client, target.value);
                if error != SUCCESS {
                    result.targets_removed = 0;
                    result.record_failure(error, Phase::TargetRemove, index);
                }
            }
            (api.target_free)(ctx, target.value);
            *target = Target::default();
        }
        if self.connected != 0 {
            (api.client_disconnect)(ctx, client);
        }
        (api.client_free)(ctx, client);

        self.client = ptr::null_mut();
        self.count = 0;
        self.connected = 0;
        self.started = 0;
        result
    }
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_vigem_start_v1(
    transport: &mut Transport,
    api: &Api,
    ctx: Context,
    complete: bool,
    count: u32,
    result: &mut Result,
) {
    *result = transport.start(api, ctx, complete, count);
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_vigem_apply_v1(
    transport: &Transport,
    api: &Api,
    ctx: Context,
    count: u32,
    valid: u32,
    reports: &[Report; MAX_PADS],
    result: &mut Result,
) {
    *result = transport.apply(api, ctx, count, valid, reports);
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_vigem_stop_v1(
    transport: &mut Transport,
    api: &Api,
    ctx: Context,
    result: &mut Result,
) {
    *result = if transport.started == 0 || transport.client.is_null() {
        Result::invalid()
    } else {
        transport.cleanup(api, ctx)
    };
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_vigem_drop_v1(transport: &mut Transport, api: &Api, ctx: Context) {
    if !transport.client.is_null() {
        transport.cleanup(api, ctx);
    }
}
