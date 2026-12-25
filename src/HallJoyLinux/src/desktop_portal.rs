//! Desktop-authorized shortcuts. The portal connection owns one session.
//! Closing this registration drops that connection, even during a prompt.
use super::{Bindings, parse};
use eframe::egui;
use futures_lite::{StreamExt, future};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, mpsc};
use zbus::{
    Connection, MatchRule, MessageStream, Proxy,
    message::Type,
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};

const DEST: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const API: &str = "org.freedesktop.portal.GlobalShortcuts";
type Fields = HashMap<String, OwnedValue>;
type Confirmed = Arc<Mutex<Grants>>;
type Targets = BTreeMap<String, (String, String)>;

#[derive(Default)]
struct Grants {
    generation: u64,
    labels: BTreeMap<String, String>,
}

impl Grants {
    fn replace(&mut self, labels: BTreeMap<String, String>) -> bool {
        let had_grant = !self.labels.is_empty();
        self.generation = self.generation.wrapping_add(1);
        self.labels = labels;
        had_grant
    }
}

struct Activation {
    generation: u64,
    action: String,
}

fn trigger(text: &str) -> Option<String> {
    parse(text)?;
    let mut keys = Vec::new();
    for name in text.split('+') {
        let part = match name {
            "Ctrl" => "CTRL",
            "Alt" => "ALT",
            "Shift" => "SHIFT",
            "Win" => "LOGO",
            "Enter" => "Return",
            "Backspace" => "BackSpace",
            "Space" => "space",
            "PageDown" => "Page_Down",
            "PageUp" => "Page_Up",
            "ArrowUp" => "Up",
            "ArrowLeft" => "Left",
            "ArrowRight" => "Right",
            "ArrowDown" => "Down",
            name if name.len() == 1 => {
                let lower = name.to_lowercase();
                keys.push(lower.as_str());
                return Some(keys.join("+"));
            }
            name => name,
        };
        keys.push(part);
    }
    Some(keys.join("+"))
}

fn action_id(name: &str) -> String {
    // Do not put profile names or executable paths in D-Bus identifiers.
    let id = name.bytes().fold(0xcbf29ce484222325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
    });
    format!("hj_{id:016x}")
}
fn description(action: &str) -> String {
    let label = match action {
        "Toggle" => "Pause / Resume",
        "Pause" => "Pause",
        "Resume" => "Resume",
        "Auto" => "Return to automatic",
        "Next" => "Next profile",
        "BlockKeysShortcut" => "Block Bound Keys",
        "MouseBlockShortcut" => "Block Bound Mouse Buttons",
        "MidiBlockKeysShortcut" => "MIDI Block Bound Keys",
        other => other.strip_prefix("Profile/").unwrap_or("HallJoy"),
    };
    format!("HallJoy — {label}")
}

pub(super) struct Portal {
    _stop: async_channel::Sender<()>,
    events: mpsc::Receiver<Activation>,
    confirmed: Confirmed,
}

impl Portal {
    pub(super) fn open(bindings: &Bindings, ctx: &egui::Context) -> Option<Self> {
        let targets: BTreeMap<_, _> = bindings
            .keys
            .iter()
            .filter(|(action, _)| bindings.active(action))
            .filter_map(|(action, key)| Some((action_id(action), (action.clone(), trigger(key)?))))
            .collect();
        if targets.is_empty() {
            return None;
        }
        let (stop, cancel) = async_channel::bounded(1);
        let (send, events) = mpsc::sync_channel(16);
        let confirmed = Confirmed::default();
        let state = confirmed.clone();
        let repaint = ctx.clone();
        std::thread::Builder::new()
            .name("halljoy-portal".into())
            .spawn(move || {
                future::block_on(future::or(
                    async {
                        let _ = cancel.recv().await;
                    },
                    async {
                        let _ = listen(&targets, &state, &send, &repaint).await;
                    },
                ));
                state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .replace(BTreeMap::new());
                repaint.request_repaint();
            })
            .ok()?;
        Some(Self {
            _stop: stop,
            events,
            confirmed,
        })
    }
    pub(super) fn poll(&self) -> Option<String> {
        // A permission change may have crossed a queued activation. Never
        // run it against the next grant, even if the shortcut ID is reused.
        for event in self.events.try_iter().take(16) {
            let grants = self.confirmed.lock().ok()?;
            if event.generation == grants.generation && grants.labels.contains_key(&event.action) {
                return Some(event.action);
            }
        }
        None
    }
    pub(super) fn label(&self, action: &str) -> Option<String> {
        self.confirmed.lock().ok()?.labels.get(action).cloned()
    }
}

async fn response(stream: &mut MessageStream, request: &OwnedObjectPath) -> Option<Fields> {
    while let Some(Ok(message)) = stream.next().await {
        if message.header().path() != Some(&**request) {
            continue;
        }
        let (status, fields): (u32, Fields) = message.body().deserialize().ok()?;
        return (status == 0).then_some(fields);
    }
    None
}

fn confirmed_keys(targets: &Targets, result: Vec<(String, Fields)>) -> BTreeMap<String, String> {
    result
        .into_iter()
        .filter_map(|(id, mut data)| {
            let (action, preferred) = targets.get(&id)?;
            let text = data
                .remove("trigger_description")
                .and_then(|v| String::try_from(v).ok())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| preferred.clone());
            Some((action.clone(), text))
        })
        .collect()
}

async fn listen(
    targets: &Targets,
    state: &Confirmed,
    send: &mpsc::SyncSender<Activation>,
    ctx: &egui::Context,
) -> Option<()> {
    loop {
        let connection = Connection::session().await.ok()?;
        let interface = Proxy::new(&connection, DEST, PATH, API).await.ok()?;
        let mut owners = interface.receive_owner_changed().await.ok()?;
        // Subscribe before the call, including when a previous decision makes
        // Response arrive before the call itself completes.
        let rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(DEST)
            .ok()?
            .interface("org.freedesktop.portal.Request")
            .ok()?
            .member("Response")
            .ok()?
            .build();
        let mut replies = MessageStream::for_match_rule(rule, &connection, Some(8))
            .await
            .ok()?;
        let options = HashMap::from([
            ("session_handle_token", Value::from("halljoy")),
            ("handle_token", Value::from("start")),
        ]);
        let created = interface
            .call_method("CreateSession", &(options,))
            .await
            .ok()?;
        let owner = created.header().sender()?.as_str().to_owned();
        let request: OwnedObjectPath = created.body().deserialize().ok()?;
        // A desktop portal can vanish without a Session.Closed signal.
        // Racing the owner stream also covers a crash during either prompt.
        // Recreate only a previously granted registration, once a service
        // actually returns. A denial or ordinary Closed ends this worker.
        future::or(
            async {
                while let Some(peer) = owners.next().await {
                    if peer.as_ref().is_some_and(|p| p.as_str() == owner) {
                        continue; // DBus may have auto-started this owner.
                    }
                    let granted = state.lock().ok()?.replace(BTreeMap::new());
                    ctx.request_repaint();
                    if !granted {
                        return None;
                    }
                    if peer.is_none() {
                        while owners.next().await?.is_none() {}
                    }
                    return Some(());
                }
                None
            },
            async {
                let _ = session(
                    &connection,
                    &owner,
                    &mut replies,
                    &request,
                    targets,
                    state,
                    send,
                    ctx,
                )
                .await;
                None
            },
        )
        .await?;
    }
}

async fn session(
    connection: &Connection,
    owner: &str,
    replies: &mut MessageStream,
    request: &OwnedObjectPath,
    targets: &Targets,
    state: &Confirmed,
    send: &mpsc::SyncSender<Activation>,
    ctx: &egui::Context,
) -> Option<()> {
    // Bind and receive session signals from the same unique connection
    // that created the session. A replacement has no rights to it.
    let interface = Proxy::new(connection, owner.to_owned(), PATH, API).await.ok()?;
    let session =
        String::try_from(response(replies, request).await?.remove("session_handle")?).ok()?;
    let session = OwnedObjectPath::try_from(session).ok()?;
    let session_proxy = Proxy::new(
        connection,
        owner.to_owned(),
        session.clone(),
        "org.freedesktop.portal.Session",
    )
    .await
    .ok()?;
    let mut closed = session_proxy.receive_signal("Closed").await.ok()?;
    let mut signals = interface.receive_all_signals().await.ok()?;
    let keys: Vec<_> = targets
        .iter()
        .map(|(id, (action, key))| {
            (
                id,
                HashMap::from([
                    ("description", Value::from(description(action))),
                    ("preferred_trigger", Value::from(key.as_str())),
                ]),
            )
        })
        .collect();
    let options = HashMap::from([("handle_token", Value::from("bind"))]);
    let request: OwnedObjectPath = interface
        .call("BindShortcuts", &(&session, keys, "", options))
        .await
        .ok()?;
    let result =
        Vec::<(String, Fields)>::try_from(response(replies, &request).await?.remove("shortcuts")?)
            .ok()?;
    state.lock().ok()?.replace(confirmed_keys(targets, result));
    ctx.request_repaint();
    future::or(
        async {
            closed.next().await;
            None
        },
        async {
            while let Some(msg) = signals.next().await {
                match msg.header().member()?.as_str() {
                    "Activated" => {
                        let (owner, id, _, _): (OwnedObjectPath, String, u64, Fields) =
                            msg.body().deserialize().ok()?;
                        if owner != session {
                            continue;
                        }
                        let Some((action, _)) = targets.get(&id) else {
                            continue;
                        };
                        let generation = {
                            let grants = state.lock().ok()?;
                            if !grants.labels.contains_key(action) {
                                continue;
                            }
                            grants.generation
                        };
                        if send
                            .try_send(Activation {
                                generation,
                                action: action.clone(),
                            })
                            .is_ok()
                        {
                            ctx.request_repaint();
                        }
                    }
                    "ShortcutsChanged" => {
                        let (owner, keys): (OwnedObjectPath, Vec<(String, Fields)>) =
                            msg.body().deserialize().ok()?;
                        if owner == session {
                            state.lock().ok()?.replace(confirmed_keys(targets, keys));
                            ctx.request_repaint();
                        }
                    }
                    _ => {}
                }
            }
            None
        },
    )
    .await
}

#[test]
fn portal_uses_xkb_and_only_accepts_requested_actions() {
    assert_eq!(trigger("Ctrl+Shift+A").as_deref(), Some("CTRL+SHIFT+a"));
    assert_eq!(trigger("Alt+Enter").as_deref(), Some("ALT+Return"));
    assert_eq!(trigger("Win+ArrowLeft").as_deref(), Some("LOGO+Left"));
    assert!(trigger("A").is_none());
    let keys = BTreeMap::from([(action_id("Next"), ("Next".to_owned(), "F9".to_owned()))]);
    let result = confirmed_keys(
        &keys,
        vec![
            (action_id("Toggle"), Fields::new()),
            (action_id("Next"), Fields::new()),
        ],
    );
    assert_eq!(result, BTreeMap::from([("Next".into(), "F9".into())]));
}

#[test]
fn portal_accepts_partial_dbus_response_and_displays_confirmed_chord() {
    let targets = BTreeMap::from([
        (action_id("Next"), ("Next".to_owned(), "F9".to_owned())),
        (action_id("Pause"), ("Pause".to_owned(), "F8".to_owned())),
    ]);
    let data = vec![(
        action_id("Next"),
        HashMap::from([("trigger_description", Value::from("Alt+N"))]),
    )];
    let payload = HashMap::from([("shortcuts", Value::from(data))]);
    let message = zbus::Message::signal(PATH, "org.freedesktop.portal.Request", "Response")
        .unwrap()
        .build(&(0u32, payload))
        .unwrap();
    let (rc, mut response): (u32, Fields) = message.body().deserialize().unwrap();
    assert_eq!(rc, 0);
    let list = Vec::<(String, Fields)>::try_from(response.remove("shortcuts").unwrap()).unwrap();
    assert_eq!(
        confirmed_keys(&targets, list),
        BTreeMap::from([("Next".into(), "Alt+N".into())])
    );
}

#[test]
fn portal_drops_queued_activation_after_grants_change() {
    let (send, events) = mpsc::sync_channel(16);
    let (_stop, _cancel) = async_channel::bounded(1);
    let portal = Portal {
        _stop,
        events,
        confirmed: Default::default(),
    };
    for key in ["F8", "F9"] {
        let mut state = portal.confirmed.lock().unwrap();
        state.replace(BTreeMap::from([("Next".to_owned(), key.to_owned())]));
        send.try_send(Activation {
            generation: state.generation,
            action: "Next".into(),
        })
        .ok()
        .unwrap();
    }
    assert_eq!(portal.poll().as_deref(), Some("Next"));
    assert_eq!(portal.poll(), None);
}

// Run only with an isolated session bus owned by the QEMU guest.
#[cfg(test)]
mod bus_test {
    use super::*;
    use std::time::Duration;

    const SESSION: &str = "/org/freedesktop/portal/desktop/session/hj/test";
    struct TestPortal(&'static str);
    #[zbus::interface(name = "org.freedesktop.portal.GlobalShortcuts")]
    impl TestPortal {
        async fn create_session(
            &self,
            options: Fields,
            #[zbus(connection)] conn: &Connection,
        ) -> OwnedObjectPath {
            assert!(options.contains_key("session_handle_token"));
            let path = "/org/freedesktop/portal/desktop/request/hj/create";
            let data = HashMap::from([("session_handle", Value::from(SESSION))]);
            conn.emit_signal(
                None::<&str>,
                path,
                "org.freedesktop.portal.Request",
                "Response",
                &(0_u32, data),
            )
            .await
            .unwrap();
            OwnedObjectPath::try_from(path).unwrap()
        }
        async fn bind_shortcuts(
            &self,
            session: OwnedObjectPath,
            shortcuts: Vec<(String, Fields)>,
            _window: String,
            _options: Fields,
            #[zbus(connection)] conn: &Connection,
        ) -> OwnedObjectPath {
            assert_eq!(session.as_str(), SESSION);
            assert_eq!(shortcuts.len(), 2);
            let path = "/org/freedesktop/portal/desktop/request/hj/bind";
            let list = vec![(
                action_id("Next"),
                HashMap::from([("trigger_description", Value::from(self.0))]),
            )];
            let data = HashMap::from([("shortcuts", Value::from(list))]);
            conn.emit_signal(
                None::<&str>,
                path,
                "org.freedesktop.portal.Request",
                "Response",
                &(0_u32, data),
            )
            .await
            .unwrap();
            OwnedObjectPath::try_from(path).unwrap()
        }
    }

    fn wait(check: impl Fn() -> bool) {
        for _ in 0..400 {
            if check() {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("no response from private shortcut portal");
    }

    #[test]
    #[ignore = "requires an isolated session bus in QEMU"]
    fn private_bus_shortcuts() {
        assert_eq!(
            std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap(),
            "unix:path=/tmp/halljoy-qa-bus"
        );
        let host = |chord| {
            future::block_on(
                zbus::connection::Builder::session()
                    .unwrap()
                    .serve_at(PATH, TestPortal(chord))
                    .unwrap()
                    .name(DEST)
                    .unwrap()
                    .build(),
            )
            .unwrap()
        };
        let initial = host("Alt+N");
        let mut keys = Bindings::default();
        keys.keys.insert("Next".into(), "F9".into());
        keys.keys.insert("Toggle".into(), "F8".into());
        let client = Portal::open(&keys, &egui::Context::default()).unwrap();
        wait(|| client.label("Next").as_deref() == Some("Alt+N"));
        assert!(client.label("Toggle").is_none());
        let session = OwnedObjectPath::try_from(SESSION).unwrap();
        for action in ["Toggle", "Next"] {
            future::block_on(initial.emit_signal(
                None::<&str>,
                PATH,
                API,
                "Activated",
                &(&session, action_id(action), 1_u64, Fields::new()),
            ))
            .unwrap();
        }
        wait(|| client.poll().as_deref() == Some("Next"));
        // Simulate a silent portal restart. The previous owner remains
        // connected so a late signal cannot accidentally operate the UI.
        assert!(future::block_on(initial.release_name(DEST)).unwrap());
        wait(|| client.label("Next").is_none());
        let next = host("Alt+R");
        wait(|| client.label("Next").as_deref() == Some("Alt+R"));
        for sender in [&initial, &next] {
            future::block_on(sender.emit_signal(
                None::<&str>,
                PATH,
                API,
                "Activated",
                &(&session, action_id("Next"), 2_u64, Fields::new()),
            ))
            .unwrap();
        }
        wait(|| client.poll().as_deref() == Some("Next"));
        // A second signal from the live service is a processing barrier.
        let shortcuts = vec![(
            action_id("Next"),
            HashMap::from([("trigger_description", Value::from("Shift+F9"))]),
        )];
        future::block_on(next.emit_signal(
            None::<&str>,
            PATH,
            API,
            "ShortcutsChanged",
            &(&session, shortcuts),
        ))
        .unwrap();
        wait(|| client.label("Next").as_deref() == Some("Shift+F9"));
        assert!(client.events.try_recv().is_err());
        future::block_on(next.emit_signal(
            None::<&str>,
            SESSION,
            "org.freedesktop.portal.Session",
            "Closed",
            &(Fields::new(),),
        ))
        .unwrap();
        wait(|| client.label("Next").is_none());
    }
}
