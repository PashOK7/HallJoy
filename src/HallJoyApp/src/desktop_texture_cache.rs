//! Keep masks and controls bounded across resizing, DPI changes and animation.
//! IDs are sufficient on a hit. egui releases retired textures after painting.
use super::{CaptionStyle, GamepadTexture, egui};
use egui::{Id, TextureHandle, TextureId};
use std::collections::HashMap;
use std::hash::Hash;

pub(super) type Captions = Cache<(Id, [u32; 2], u32, CaptionStyle),super::images::Image>;
pub(super) trait Resource:Clone{
    type Id;
    fn draw_id(&self)->Self::Id;
    fn cost(&self)->usize;
}
impl Resource for TextureHandle{
    type Id=TextureId;
    fn draw_id(&self)->TextureId{self.id()}
    fn cost(&self)->usize{self.byte_size()}
}
pub(super) type Entries = Cache<(GamepadTexture, [u32; 2]),super::images::Image>;

#[derive(Clone, Copy)]
pub(super) struct Budget {
    entries: usize,
    bytes: usize,
}

const MIB: usize = 1024 * 1024;
pub(super) const CAPTIONS: Budget = Budget {
    entries: 256,
    bytes: 8 * MIB,
};
pub(super) const STATIC: Budget = Budget {
    entries: 512,
    bytes: 16 * MIB,
};
pub(super) const ANIMATED: Budget = Budget {
    entries: 32,
    bytes: 2 * MIB,
};

#[derive(Clone)]
struct Entry<T> {
    // Check the original string even on a hash collision. Allocate it only on a miss.
    text: Option<Box<str>>,
    handle: Option<T>,
    bytes: usize,
    last_used: u64,
}

#[derive(Clone)]
pub(super) struct Cache<K,T=TextureHandle> {
    entries: HashMap<K, Entry<T>>,
    bytes: usize,
    clock: u64,
}

impl<K,T> Default for Cache<K,T> {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            bytes: 0,
            clock: 0,
        }
    }
}

impl<K: Eq + Hash + Copy,T:Resource> Cache<K,T> {
    /// A cached None means the primary font cannot draw this specific caption.
    pub(super) fn get(&mut self, key: K, text: Option<&str>) -> Option<Option<T::Id>> {
        let entry = self.entries.get_mut(&key)?;
        if entry.text.as_deref() != text {
            return None;
        }
        self.clock = self.clock.wrapping_add(1);
        entry.last_used = self.clock;
        Some(entry.handle.as_ref().map(Resource::draw_id))
    }

    pub(super) fn put(
        &mut self,
        key: K,
        text: Option<&str>,
        handle: Option<T>,
        budget: Budget,
    ) {
        let bytes = handle.as_ref().map_or(0, Resource::cost) + text.map_or(0, str::len);
        if bytes > budget.bytes || budget.entries == 0 {
            return;
        }
        if let Some(old) = self.entries.remove(&key) {
            self.bytes -= old.bytes;
        }
        while self.entries.len() >= budget.entries || self.bytes + bytes > budget.bytes {
            let Some((&oldest, _)) = self.entries.iter().min_by_key(|(_, entry)| entry.last_used)
            else {
                break;
            };
            if let Some(old) = self.entries.remove(&oldest) {
                self.bytes -= old.bytes;
            }
        }
        self.clock = self.clock.wrapping_add(1);
        self.entries.insert(
            key,
            Entry {
                text: text.map(Box::from),
                handle,
                bytes,
                last_used: self.clock,
            },
        );
        self.bytes += bytes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, ColorImage, Context, TextureOptions};

    fn texture(ctx: &Context, edge: usize) -> TextureHandle {
        ctx.load_texture(
            "test",
            ColorImage::filled([edge; 2], Color32::WHITE),
            TextureOptions::NEAREST,
        )
    }

    #[test]
    fn frequent_controls_survive_capacity_and_byte_eviction() {
        let ctx = Context::default();
        let mut cache = Cache::default();
        let limit = Budget {
            entries: 3,
            bytes: 96,
        };
        let hot = texture(&ctx, 2);
        let id = hot.id();
        cache.put(0, None, Some(hot), limit);
        for k in 1..=50 {
            assert_eq!(cache.get(0, None), Some(Some(id)));
            cache.put(k, None, Some(texture(&ctx, 2)), limit);
            assert!(cache.bytes <= limit.bytes && cache.entries.len() <= limit.entries);
        }
        assert_eq!(cache.get(0, None), Some(Some(id)));
        assert_eq!(cache.get(1, None), None);
        cache.put(51, None, Some(texture(&ctx, 4)), limit);
        assert_eq!(cache.bytes, 96);
        assert_eq!(cache.get(0, None), Some(Some(id)));
        cache.put(52, None, Some(texture(&ctx, 8)), limit);
        assert_eq!(cache.get(52, None), None);
        assert_eq!(cache.bytes, 96);
        cache.put(53, None, Some(texture(&ctx, 4)), limit);
        assert_eq!(cache.get(0, None), Some(Some(id)));
        assert_eq!(cache.get(51, None), None);
        assert_eq!(cache.bytes, 80);
    }

    #[test]
    fn failed_caption_keeps_text_identity_without_cloning_the_handle() {
        let mut cache = Cache::default();
        cache.put(1, Some("A"), None, CAPTIONS);
        assert_eq!(cache.get(1, Some("A")), Some(None));
        assert_eq!(cache.get(1, Some("B")), None);
        let ctx = Context::default();
        let handle = texture(&ctx, 4);
        let id = handle.id();
        cache.put(1, Some("B"), Some(handle), CAPTIONS);
        assert_eq!(cache.bytes, 65);
        assert_eq!(cache.get(1, Some("A")), None);
        assert_eq!(cache.get(1, Some("B")), Some(Some(id)));
    }
}
