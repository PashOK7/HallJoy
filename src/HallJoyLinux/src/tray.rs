//! The StatusNotifierItem adapter is independent of the window and mixer.
//! Losing the watcher must make a hidden window reachable again.
use super::{Dispatch, Event, egui};
use ksni::{blocking::TrayMethods, menu::StandardItem};
use std::{
    cell::OnceCell,
    collections::HashMap,
    sync::{Arc, atomic::{AtomicBool, Ordering::Relaxed}, mpsc},
    time::Duration,
};

struct Item {
    dispatch: Dispatch,
    online: Arc<AtomicBool>,
    labels: [String; 4],
    icon: ksni::Icon,
    paused: ksni::Icon,
    showing_pause: bool,
    actionable: bool,
    title: String,
}
impl ksni::Tray for Item {
    fn id(&self) -> String {
        "halljoy".into()
    }
    fn title(&self) -> String {
        self.title.clone()
    }
    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip { title: self.title(), ..Default::default() }
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![if self.showing_pause { self.paused.clone() } else { self.icon.clone() }]
    }
    fn activate(&mut self, _: i32, _: i32) {
        self.dispatch.send(Event::Open);
    }
    fn secondary_activate(&mut self, _: i32, _: i32) {
        if self.actionable { self.dispatch.send(Event::Pause); }
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        let item = |i: usize, action: Event| {
            StandardItem {
                label: self.labels[i].clone(),
                enabled: action != Event::Pause || self.actionable,
                activate: Box::new(move |t: &mut Self| t.dispatch.send(action.clone())),
                ..Default::default()
            }
            .into()
        };
        vec![
            item(0, Event::Open),
            ksni::MenuItem::Separator,
            item(1, Event::Pause),
            item(2, Event::Overlay),
            ksni::MenuItem::Separator,
            item(3, Event::Exit),
        ]
    }
    fn watcher_offline(&self, _: ksni::OfflineReason) -> bool {
        self.online.store(false, Relaxed);
        self.dispatch.send(Event::Online(false));
        true
    }
    fn watcher_online(&self) {
        self.online.store(true, Relaxed);
        self.dispatch.send(Event::Online(true));
    }
}

fn paused(icon: &ksni::Icon) -> ksni::Icon {
    let mut image = icon.clone();
    let n = image.width as usize;
    if n <= 4096 && image.height == image.width && image.data.len() == n * n * 4 {
        halljoy_mapping::tray::pause_badge(n, |i, argb| {
            image.data[4*i..4*i+4].copy_from_slice(&argb.to_be_bytes());
        });
    }
    image
}

enum Change {
    Menu([String; 4]),
    Status(bool, bool, String),
}

pub(super) struct Tray {
    changes: mpsc::Sender<Change>,
    dispatch: Dispatch,
    messages: OnceCell<Option<mpsc::SyncSender<String>>>,
}

impl Tray {
    pub(super) fn attach(dispatch: Dispatch, labels: [String; 4], icon: egui::IconData) -> Option<Self> {
        let (sender, changes) = mpsc::channel();
        let worker = dispatch.clone();
        std::thread::Builder::new().name("halljoy-tray".into()).spawn(move || {
            let dispatch = worker;
            let mut data = icon.rgba;
            for pixel in data.chunks_exact_mut(4) { pixel.rotate_right(1); }
            let online = Arc::new(AtomicBool::new(true));
            let icon = ksni::Icon { width: icon.width as i32, height: icon.height as i32, data };
            let item = Item {
                dispatch: dispatch.clone(), online: online.clone(), labels,
                paused: paused(&icon), icon, title: "HallJoy".into(),
                showing_pause: false, actionable: true,
            };
            let handle = item.assume_sni_available(true).spawn().ok();
            dispatch.send(Event::Online(handle.is_some() && online.load(Relaxed)));
            let Some(handle) = handle else { return; };
            loop {
                match changes.recv_timeout(Duration::from_secs(1)) {
                    Ok(change) => {
                        handle.update(|item| match change {
                            Change::Menu(labels) => item.labels = labels,
                            Change::Status(paused, actionable, title) => {
                                item.showing_pause = paused;
                                item.actionable = actionable;
                                item.title = title;
                            }
                        });
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
                if handle.is_closed() {
                    dispatch.send(Event::Online(false));
                    return;
                }
            }
            handle.shutdown().wait();
        }).ok()?;
        Some(Self { changes: sender, dispatch, messages: OnceCell::new() })
    }

    pub(super) fn update(&self, labels: [String; 4]) {
        let _ = self.changes.send(Change::Menu(labels));
    }

    pub(super) fn status(&self, paused: bool, actionable: bool, title: &str) {
        let _ = self.changes.send(Change::Status(paused, actionable, title.into()));
    }

    pub(super) fn notice(&self, message: &str) -> bool {
        self.messages.get_or_init(|| notifier(self.dispatch.clone())).as_ref()
            .is_some_and(|sender| sender.try_send(message.to_owned()).is_ok())
    }
}

// One optional, bounded notification stream. No blocking session bus calls
// on the UI/input threads. Coalesce successive profile switches.
fn notifier(dispatch: Dispatch) -> Option<mpsc::SyncSender<String>> {
    let (sender, receiver) = mpsc::sync_channel::<String>(4);
    std::thread::Builder::new().name("halljoy-notify".into()).spawn(move || {
        let mut connection = None;
        let mut previous = 0;
        while let Ok(mut text) = receiver.recv() {
            for next in receiver.try_iter() { text = next; }
            match futures_lite::future::block_on(notify(&mut connection, previous, &text)) {
                Ok(id) => previous = id,
                Err(_) => {
                    connection = None;
                    previous = 0;
                    dispatch.send(Event::Toast(text));
                }
            }
        }
    }).ok()?;
    Some(sender)
}

async fn notify(bus: &mut Option<zbus::Connection>, previous: u32, text: &str) -> zbus::Result<u32> {
    use zbus::zvariant::Value;
    let service = "org.freedesktop.Notifications";
    let conn = match bus {
        Some(conn) => conn,
        None => bus.insert(zbus::connection::Builder::session()?
            .method_timeout(Duration::from_secs(2)).build().await?),
    };
    let hints = HashMap::from([
        ("urgency", Value::from(0u8)),
        ("transient", Value::from(true)),
        ("suppress-sound", Value::from(true)),
    ]);
    // Summary is plain text. The body (where a daemon may allow markup) stays empty.
    let payload = ("HallJoy", previous, "halljoy", text, "", Vec::<&str>::new(), hints, 1800i32);
    conn.call_method(Some(service), "/org/freedesktop/Notifications", Some(service),
                     "Notify", &payload).await?.body().deserialize()
}

#[cfg(test)]
mod bus_test {
    use super::*;
    use futures_lite::future;
    struct Watcher(mpsc::Sender<String>);

    #[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
    impl Watcher {
        fn register_status_notifier_item(&self, name: String) {
            self.0.send(name).unwrap();
        }
        #[zbus(property)]
        fn is_status_notifier_host_registered(&self) -> bool {
            true
        }
    }
    #[test]
    #[ignore = "requires tools/run_linux_bus_tests.sh or the isolated QEMU bus"]
    fn private_bus_tray() {
        crate::desktop::shell::assert_private_bus();
        const NAME: &str = "org.kde.StatusNotifierWatcher";
        let (notify, registered) = mpsc::channel();
        let host = future::block_on(
            zbus::connection::Builder::session()
                .unwrap()
                .serve_at("/StatusNotifierWatcher", Watcher(notify))
                .unwrap()
                .name(NAME)
                .unwrap()
                .build(),
        )
        .unwrap();
        let (sender, events) = mpsc::channel();
        let tray = Item {
            dispatch: Dispatch {
                sender,
                ctx: egui::Context::default(),
            },
            online: Arc::new(AtomicBool::new(true)),
            labels: super::super::labels(false, false),
            paused: ksni::Icon { width: 1, height: 1, data: vec![0; 4] },
            showing_pause: false,
            actionable: true,
            title: "HallJoy".into(),
            icon: ksni::Icon {
                width: 1,
                height: 1,
                data: vec![255; 4],
            },
        };
        let handle = tray.assume_sni_available(true).spawn().unwrap();
        let timeout = Duration::from_secs(8);
        let id = registered.recv_timeout(timeout).unwrap();
        future::block_on(async {
            let item = zbus::Proxy::new(
                &host,
                id.as_str(),
                "/StatusNotifierItem",
                "org.kde.StatusNotifierItem",
            )
            .await
            .unwrap();
            assert_eq!(
                item.get_property::<String>("Title").await.unwrap(),
                "HallJoy"
            );
            for method in ["Activate", "SecondaryActivate"] {
                let _: () = item.call(method, &(0_i32, 0_i32)).await.unwrap();
            }
        });
        assert_eq!(events.recv_timeout(timeout), Ok(Event::Open));
        assert_eq!(events.recv_timeout(timeout), Ok(Event::Pause));
        future::block_on(host.release_name(NAME)).unwrap();
        assert_eq!(events.recv_timeout(timeout), Ok(Event::Online(false)));
        future::block_on(host.request_name(NAME)).unwrap();
        assert_eq!(registered.recv_timeout(timeout).unwrap(), id);
        assert_eq!(events.recv_timeout(timeout), Ok(Event::Online(true)));
        handle.shutdown().wait();
    }

    struct Messages(mpsc::Sender<(String, u32)>);

    #[zbus::interface(name = "org.freedesktop.Notifications")]
    impl Messages {
        #[allow(clippy::too_many_arguments)]
        fn notify(&self, app: String, replace: u32, icon: String, summary: String, body: String,
                  actions: Vec<String>, hints: HashMap<String, zbus::zvariant::OwnedValue>, timeout: i32) -> u32 {
            assert_eq!(app, "HallJoy");
            assert_eq!(icon, "halljoy");
            assert!(body.is_empty() && actions.is_empty());
            assert!(hints.contains_key("transient") && hints.contains_key("suppress-sound"));
            assert_eq!(timeout, 1800);
            self.0.send((summary, replace)).unwrap();
            15
        }
    }

    #[test]
    #[ignore = "requires tools/run_linux_bus_tests.sh or the isolated QEMU bus"]
    fn private_bus_profile_notices() {
        crate::desktop::shell::assert_private_bus();
        let name = "org.freedesktop.Notifications";
        let (output, received) = mpsc::channel();
        let host = future::block_on(zbus::connection::Builder::session().unwrap()
            .serve_at("/org/freedesktop/Notifications", Messages(output)).unwrap()
            .name(name).unwrap().build()).unwrap();
        let (sender, events) = mpsc::channel();
        let worker = notifier(Dispatch { sender, ctx: egui::Context::default() }).unwrap();
        let timeout = Duration::from_secs(8);
        for (text, id) in [("A <B> & C", 0), ("Z", 15)] {
            worker.send(text.into()).unwrap();
            assert_eq!(received.recv_timeout(timeout).unwrap(), (text.to_owned(), id));
        }
        future::block_on(host.release_name(name)).unwrap();
        worker.send("Fallback".into()).unwrap();
        assert_eq!(events.recv_timeout(timeout), Ok(Event::Toast("Fallback".into())));
    }
}
