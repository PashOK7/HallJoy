//! One discovery worker owns opens. UI choices never hold a USB handle
//! and are published under a separate, short lock outside OS calls.
use crate::{
    usb, usb_io,
    usb_manager::{self, Handle, Key},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub key: Key,
    pub name: String,
    pub state: Status,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ready,
    Waiting,
    InUse,
    Unavailable,
}
#[derive(Default)]
struct Ui {
    choices: Arc<[Choice]>,
    changes: BTreeMap<Key, bool>,
    context: Option<egui::Context>,
}
static UI: LazyLock<Mutex<Ui>> = LazyLock::new(Default::default);
pub fn choices(ctx: &egui::Context) -> Arc<[Choice]> {
    let mut ui = UI.lock().unwrap_or_else(|e| e.into_inner());
    if ui.context.as_ref() != Some(ctx) {
        ui.context = Some(ctx.clone());
    }
    ui.choices.clone()
}
pub fn select(key: Key, enable: bool) {
    let mut ui = UI.lock().unwrap_or_else(|e| e.into_inner());
    if ui.choices.iter().any(|c| c.key == key) {
        ui.changes.insert(key, enable);
    }
}
pub struct Attached {
    pub handle: Handle,
    pub layout: usb::Device,
    pub generation: u64,
    pub descriptors: Vec<(u8, Arc<[u8]>)>,
    pub keys: Mutex<crate::events::Keyboard>,
    unique: AtomicBool,
    live: AtomicBool,
}

impl Attached {
    fn connect(handle: Handle) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let (file, layout) = handle.open()?;
        let mut initial = Some(file);
        let mut descriptors = vec![];
        for interface in &layout.interfaces {
            let file = if let Some(file) = initial.take() {
                file
            } else {
                let Ok((file, current)) = handle.open() else {
                    continue;
                };
                if current != layout {
                    return Err(io::ErrorKind::NotConnected.into());
                }
                file
            };
            let Ok(bytes) = usb_io::Pipe::probe(file, &layout, interface.number) else {
                continue;
            };
            let Some(reports) = crate::descriptor::reports(&bytes) else {
                continue;
            };
            // Leave all typing and pointing collections with Android, including
            // non-boot NKRO interfaces. Composite vendor reports need a separate
            // interface before a permanent USB lease can be taken.
            if reports.has_desktop_input() {
                continue;
            }
            descriptors.push((interface.number, Arc::from(bytes)));
        }
        Ok(Self {
            handle,
            layout,
            generation: NEXT.fetch_add(1, Ordering::Relaxed),
            descriptors,
            keys: Mutex::default(),
            unique: AtomicBool::new(false),
            live: AtomicBool::new(true),
        })
    }
    pub fn unique(&self) -> bool {
        self.unique.load(Ordering::Acquire)
    }
    pub fn path(&self) -> PathBuf {
        PathBuf::from(format!("usb-{:016x}", self.generation))
    }
    pub fn check(&self) -> io::Result<()> {
        if self.live.load(Ordering::Acquire) {
            Ok(())
        } else {
            Err(io::ErrorKind::NotConnected.into())
        }
    }
}
#[derive(Default)]
struct State {
    wanted: BTreeSet<Key>,
    failed: BTreeSet<Key>,
    connections: BTreeMap<Key, Arc<Attached>>,
}
static SERVICE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);
static ACTIVE: Mutex<Vec<Arc<Attached>>> = Mutex::new(Vec::new());
pub fn current() -> Vec<Arc<Attached>> {
    ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}
pub fn by_path(usb: &Path) -> Option<Arc<Attached>> {
    let token = u64::from_str_radix(usb.to_str()?.strip_prefix("usb-")?, 16).ok()?;
    ACTIVE
        .lock()
        .ok()?
        .iter()
        .find(|d| d.generation == token)
        .cloned()
}
pub fn shutdown() {
    *UI.lock().unwrap_or_else(|e| e.into_inner()) = Ui::default();
    let mut state = SERVICE.lock().unwrap_or_else(|e| e.into_inner());
    for d in state.connections.values() {
        d.live.store(false, Ordering::Release);
    }
    *state = State::default();
    ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

pub fn scan() -> io::Result<Vec<Arc<Attached>>> {
    let mut s = SERVICE.lock().unwrap_or_else(|e| e.into_inner());
    let mut changes = std::mem::take(&mut UI.lock().unwrap_or_else(|e| e.into_inner()).changes);
    let list = usb_manager::list();
    let devices = list.as_deref().unwrap_or_default();
    let attached = |key: &Key| devices.iter().any(|d| d.key == *key);
    s.wanted.retain(attached);
    s.failed.retain(attached);
    let mut rows = Vec::new();
    for d in devices {
        let k = d.key;
        if let Some(enable) = changes.remove(&k) {
            s.failed.remove(&k);
            if enable {
                s.wanted.insert(k);
                if !d.allowed && d.request().is_err() {
                    s.failed.insert(k);
                }
            } else {
                s.wanted.remove(&k);
            }
        } else if !d.allowed && s.wanted.contains(&k) && !s.failed.contains(&k) {
            // Permission may have been denied, dismissed, or revoked after
            // use. Always require a fresh selection before another prompt.
            if s.connections.contains_key(&k) || !d.waiting_or_granted().unwrap_or(false) {
                s.wanted.remove(&k);
            }
        }
        if s.wanted.contains(&k)
            && d.allowed
            && !s.connections.contains_key(&k)
            && !s.failed.contains(&k)
        {
            match Attached::connect(d.clone()) {
                Ok(a) => {
                    s.connections.insert(k, Arc::new(a));
                }
                Err(_) => {
                    s.failed.insert(k);
                }
            }
        }
        let state = if !s.wanted.contains(&k) {
            Status::Ready
        } else if s.failed.contains(&k) {
            Status::Unavailable
        } else if !d.allowed {
            Status::Waiting
        } else if s
            .connections
            .get(&k)
            .is_some_and(|a| !a.descriptors.is_empty())
        {
            Status::InUse
        } else {
            Status::Unavailable
        };
        rows.push(Choice {
            key: k,
            name: d.name.clone(),
            state,
        });
    }
    let State {
        wanted,
        connections,
        ..
    } = &mut *s;
    connections.retain(|k, d| {
        let live = wanted.contains(k) && devices.iter().any(|i| i.key == *k && i.allowed);
        if !live {
            d.live.store(false, Ordering::Release);
        }
        live
    });
    let current = connections.values().cloned().collect::<Vec<_>>();
    for a in &current {
        let unique = devices.iter().filter(|d| d.key.id == a.layout.id).count() == 1;
        if !unique && a.unique.swap(false, Ordering::AcqRel) {
            *a.keys.lock().unwrap_or_else(|e| e.into_inner()) = Default::default();
        } else if unique {
            a.unique.store(true, Ordering::Release);
        }
    }
    *ACTIVE.lock().unwrap_or_else(|e| e.into_inner()) = current.clone();
    let mut ui = UI.lock().unwrap_or_else(|e| e.into_inner());
    if ui.choices.as_ref() != rows.as_slice() {
        ui.choices = rows.into();
        if let Some(ctx) = &ui.context {
            ctx.request_repaint();
        }
    }
    list.map(|_| current)
}
