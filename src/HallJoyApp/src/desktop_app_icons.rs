//! One bounded worker and texture cache for the profile editor on both desktops.
use super::{egui, icons::extract};
use std::{collections::{HashMap, VecDeque}, sync::mpsc};

type Reply = (String, Option<egui::ColorImage>);
struct Worker {
    sender: mpsc::SyncSender<String>,
    results: mpsc::Receiver<Reply>,
}
impl Worker {
    fn new(ctx: egui::Context) -> Option<Self> {
        let (sender, jobs) = mpsc::sync_channel::<String>(64);
        let (output, results) = mpsc::sync_channel(64);
        std::thread::Builder::new().name("halljoy-game-icons".into()).spawn(move || {
            while let Ok(path) = jobs.recv() {
                let pixels = extract(&path);
                if output.send((path, pixels)).is_err() { break; }
                ctx.request_repaint();
            }
        }).ok()?;
        Some(Self { sender, results })
    }
}

#[derive(Default)]
pub(in crate::desktop) struct AppIcons {
    worker: std::cell::OnceCell<Option<Worker>>,
    entries: HashMap<String, Option<egui::TextureHandle>>,
    order: VecDeque<String>,
}
impl AppIcons {
    pub(in crate::desktop) fn lookup(&mut self, ctx: &egui::Context, path: &str) -> Option<egui::TextureId> {
        if path.is_empty() || path.len() > 32768 { return None; }
        let worker = self.worker.get_or_init(|| Worker::new(ctx.clone())).as_ref()?;
        while let Ok((name, data)) = worker.results.try_recv() {
            if let Some(entry) = self.entries.get_mut(&name) {
                *entry = data.map(|pixels| ctx.load_texture("application icon", pixels, egui::TextureOptions::LINEAR));
            }
        }
        if let Some(found) = self.entries.get(path) {
            return found.as_ref().map(egui::TextureHandle::id);
        }
        if worker.sender.try_send(path.into()).is_ok() {
            if self.entries.len() >= 128 && let Some(expired) = self.order.pop_front() {
                self.entries.remove(&expired);
            }
            self.order.push_back(path.into());
            self.entries.insert(path.into(), None);
        }
        None
    }
}
