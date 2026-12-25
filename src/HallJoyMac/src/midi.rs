//! Open CoreMIDI on the MIDI worker only. No driver thread while MIDI is off.
use super::{Destination, Endpoint, Status};
use core_foundation::{
    base::TCFType,
    string::{CFString, CFStringRef},
};
use std::{ffi::c_void, ptr};

pub(crate) const PREFERENCE: &str = "CoreMidiOutput";
pub(crate) const VIRTUAL: &str = "HallJoy (CoreMIDI)";

type Ref = u32;
type Rc = i32;
type Notify = Option<unsafe extern "C" fn(*const c_void, *mut c_void)>;
type ClientCreate = unsafe extern "C" fn(CFStringRef, Notify, *mut c_void, *mut Ref) -> Rc;
type GetString = unsafe extern "C" fn(Ref, CFStringRef, *mut CFStringRef) -> Rc;
type GetInt = unsafe extern "C" fn(Ref, CFStringRef, *mut i32) -> Rc;
type ListAdd =
    unsafe extern "C" fn(*mut c_void, usize, *mut c_void, u64, usize, *const u32) -> *mut c_void;
const MIDI_1_0: i32 = 1;

struct Framework(*mut c_void);
impl Drop for Framework {
    fn drop(&mut self) {
        // SAFETY: sole owner of one successful dlopen, after client disposal.
        unsafe {
            libc::dlclose(self.0);
        }
    }
}

struct Api {
    _framework: Framework,
    create: ClientCreate,
    dispose: unsafe extern "C" fn(Ref) -> Rc,
    make_source: unsafe extern "C" fn(Ref, CFStringRef, i32, *mut Ref) -> Rc,
    make_port: unsafe extern "C" fn(Ref, CFStringRef, *mut Ref) -> Rc,
    count: unsafe extern "C" fn() -> usize,
    dest: unsafe extern "C" fn(usize) -> Ref,
    int: GetInt,
    string: GetString,
    uid: CFStringRef,
    offline: CFStringRef,
    name: CFStringRef,
    init: unsafe extern "C" fn(*mut c_void, i32) -> *mut c_void,
    add: ListAdd,
    broadcast: unsafe extern "C" fn(Ref, *const c_void) -> Rc,
    send: unsafe extern "C" fn(Ref, Ref, *const c_void) -> Rc,
}

impl Api {
    fn open() -> Option<Self> {
        // SAFETY: load the system framework at its fixed absolute install path.
        let lib = unsafe {
            libc::dlopen(
                c"/System/Library/Frameworks/CoreMIDI.framework/CoreMIDI".as_ptr(),
                libc::RTLD_LOCAL | libc::RTLD_NOW,
            )
        };
        if lib.is_null() {
            return None;
        }
        let framework = Framework(lib);
        macro_rules! symbol {
            ($name:literal) => {{
                let p = unsafe { libc::dlsym(lib, $name.as_ptr()) };
                if p.is_null() {
                    return None;
                }
                p
            }};
        }
        // SAFETY: function pointer types are the C declarations from MIDIServices.h.
        // Property symbols instead point to exported CFStringRef variables.
        macro_rules! function {
            ($name:literal) => {{
                let p = symbol!($name);
                unsafe { std::mem::transmute::<*mut c_void, _>(p) }
            }};
        }
        macro_rules! property {
            ($name:literal) => {{
                let p = symbol!($name);
                let key = unsafe { *p.cast::<CFStringRef>() };
                if key.is_null() {
                    return None;
                }
                key
            }};
        }
        Some(Self {
            create: function!(c"MIDIClientCreate"),
            dispose: function!(c"MIDIClientDispose"),
            make_source: function!(c"MIDISourceCreateWithProtocol"),
            make_port: function!(c"MIDIOutputPortCreate"),
            count: function!(c"MIDIGetNumberOfDestinations"),
            dest: function!(c"MIDIGetDestination"),
            int: function!(c"MIDIObjectGetIntegerProperty"),
            string: function!(c"MIDIObjectGetStringProperty"),
            uid: property!(c"kMIDIPropertyUniqueID"),
            offline: property!(c"kMIDIPropertyOffline"),
            name: property!(c"kMIDIPropertyDisplayName"),
            init: function!(c"MIDIEventListInit"),
            add: function!(c"MIDIEventListAdd"),
            broadcast: function!(c"MIDIReceivedEventList"),
            send: function!(c"MIDISendEventList"),
            _framework: framework,
        })
    }

    fn integer(&self, dest: Ref, key: CFStringRef) -> Option<i32> {
        let mut value = 0;
        // SAFETY: property keys are exported constants kept alive by the library.
        (unsafe { (self.int)(dest, key, &mut value) } == 0).then_some(value)
    }

    fn identity(&self, dest: Ref) -> Option<i32> {
        if dest == 0 || self.integer(dest, self.offline).is_some_and(|v| v != 0) {
            return None;
        }
        self.integer(dest, self.uid).filter(|v| *v != 0)
    }

    fn label(&self, dest: Ref) -> Option<String> {
        let mut label = ptr::null();
        // SAFETY: CoreMIDI hands one retained string to the caller on success.
        if unsafe { (self.string)(dest, self.name, &mut label) } != 0 || label.is_null() {
            return None;
        }
        Some(unsafe { CFString::wrap_under_create_rule(label) }.to_string())
    }
}

pub(super) struct Port {
    api: Api,
    client: Ref,
    source: Ref,
    output: Ref,
    selected: Option<(Ref, i32)>,
}

impl Port {
    pub(super) fn open(target: &Destination) -> Option<Self> {
        let api = Api::open()?;
        let name = CFString::new("HallJoy");
        let s = name.as_concrete_TypeRef();
        let mut client = 0;
        // SAFETY: no callbacks or borrowed state are installed.
        if unsafe { (api.create)(s, None, ptr::null_mut(), &mut client) } != 0 || client == 0 {
            return None;
        }
        let mut port = Self {
            api,
            client,
            source: 0,
            output: 0,
            selected: None,
        };
        // SAFETY: both operations return client-owned objects. On error Drop
        // disposes the client and any endpoints already created.
        let ok = unsafe {
            match target {
                Destination::Virtual => {
                    (port.api.make_source)(client, s, MIDI_1_0, &mut port.source) == 0
                        && port.source != 0
                }
                Destination::Named(_) => {
                    (port.api.make_port)(client, s, &mut port.output) == 0 && port.output != 0
                }
                Destination::Monitor => true,
            }
        };
        ok.then_some(port)
    }

    pub(super) fn refresh(&mut self, target: &Destination) -> Option<Vec<Endpoint>> {
        let api = &self.api;
        let mut list = Vec::new();
        let mut matching = None;
        let mut ambiguous = false;
        // SAFETY: a device may disappear mid-pass. CoreMIDI then returns zero
        // or a failed property access, neither of which qualifies for delivery.
        for index in 0..unsafe { (api.count)() } {
            let dest = unsafe { (api.dest)(index) };
            let Some(uid) = api.identity(dest) else {
                continue;
            };
            let id = format!("{uid:08x}");
            if matches!(target, Destination::Named(want) if *want == id) {
                ambiguous |= matching.replace((dest, uid)).is_some();
            }
            let label = api
                .label(dest)
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| format!("MIDI {id}"));
            list.push(Endpoint {
                id,
                label,
                ambiguous: false,
            });
        }
        // An unplug/replug with the same stable UID still needs a disconnected
        // edge to invalidate the worker's note ledger for the previous endpoint.
        self.selected = if ambiguous || (self.selected.is_some() && self.selected != matching) {
            None
        } else {
            matching
        };
        Some(list)
    }

    pub(super) fn status(&mut self, target: &Destination) -> Status {
        match target {
            Destination::Virtual => Status::Connected,
            Destination::Monitor => Status::Monitor,
            Destination::Named(_) => {
                if self
                    .selected
                    .is_some_and(|(dev, uid)| self.api.identity(dev) == Some(uid))
                {
                    Status::Connected
                } else {
                    self.selected = None;
                    Status::Missing
                }
            }
        }
    }

    pub(super) fn send(&mut self, msg: u32) -> bool {
        let Some(word) = halljoy_mapping::midi_desktop::ump_note_or_control(msg) else {
            return false;
        };
        // Room for the aligned MIDIEventList header and a full MIDIEventPacket.
        // The system constructs the packet, avoiding any packed-struct loads.
        let mut storage = [0u64; 36];
        let list = storage.as_mut_ptr().cast();
        let api = &self.api;
        // SAFETY: one synchronous send borrows only this stack buffer. Use
        // timestamp zero for immediate delivery on the MIDI 1.0 group.
        unsafe {
            let start = (api.init)(list, MIDI_1_0);
            if start.is_null()
                || (api.add)(list, size_of_val(&storage), start, 0, 1, &word).is_null()
            {
                return false;
            }
            if self.source != 0 {
                (api.broadcast)(self.source, list) == 0
            } else if let Some((dest, _)) = self.selected {
                (api.send)(self.output, dest, list) == 0
            } else {
                false
            }
        }
    }
}

impl Drop for Port {
    fn drop(&mut self) {
        // SAFETY: disposes all ports and virtual sources owned by the client.
        unsafe {
            (self.api.dispose)(self.client);
        }
    }
}
