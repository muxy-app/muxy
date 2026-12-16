use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use muxy_app_core::PaneId;
use muxy_desktop_core::boot::{Update, Work};
use muxy_protocol::{GraphicImage, Graphics, ImageFrame, Playback, PlaybackState};
use rune::Pixels;

use super::messages::{Damage, Msg};
use super::{Effect, Effects, PaneRuntime, S, TimerKey};
use crate::terminal::Picture;

type Key = (u32, u64);
const MAX_REQUESTS: usize = 4;

#[derive(Default)]
pub(super) struct Images {
    frames: BTreeMap<Key, Pixels>,
    drawn: BTreeMap<u32, Pixels>,
    players: BTreeMap<u32, Player>,
    pending: BTreeMap<u32, Vec<u64>>,
    missing: BTreeMap<Key, Option<Duration>>,
    lost: BTreeSet<Key>,
    loading: Option<Arc<Batch>>,
    unacked: Option<u64>,
    pub pictures: Vec<Picture>,
}

pub(crate) struct Batch(Vec<(Key, String, u32, u32)>);

impl Batch {
    fn read(self: Arc<Self>, id: PaneId) -> Msg {
        let pixels = self
            .0
            .iter()
            .map(|(_, name, w, h)| {
                let len = (*w as usize).checked_mul(*h as usize)?.checked_mul(4)?;
                muxy_protocol::shared_memory::take(name, len, |rgba| {
                    Pixels::from_rgba(*w, *h, rgba.to_vec())
                })
                .ok()
            })
            .collect();
        Msg::Pixels(id, self, pixels)
    }

    pub(super) fn start(
        self: Arc<Self>,
        id: PaneId,
        handle: Option<rune::AppHandle<crate::desktop::Desktop>>,
    ) -> Option<Msg> {
        if let Some(handle) = handle {
            let batch = self.clone();
            if rune::task::spawn_background("terminal-images", move || {
                crate::desktop::post(&handle, batch.read(id));
            })
            .is_ok()
            {
                return None;
            }
        }
        Some(self.read(id))
    }
}

impl PaneRuntime {
    pub(super) fn sync_images(&mut self, id: PaneId, time: f64, out: &mut Effects) {
        let live = self.live();
        let Some(screen) = &self.screen else { return };
        let current = &screen.grid().graphics;
        let frozen = self.scroll.view.as_ref().map(|v| &v.graphics);
        let graphics = frozen.unwrap_or(current);
        if self.images.is_none() && graphics.images.is_empty() && current.images.is_empty() {
            return;
        }
        let cache = self.images.get_or_insert_with(Box::default);
        cache.collect(id, current, frozen, out);
        if cache.loading.is_none()
            && let Some(seq) = cache.unacked.take()
            && let Some((epoch, channel)) = live
        {
            out.push(epoch.send(Work::Ack(channel, seq)));
        }
        let now = Duration::from_secs_f64(time);
        let next = cache.prepare(graphics, now, |image, keys| {
            let Some((epoch, channel)) = live else {
                return false;
            };
            out.push(epoch.send(Work::ImageFrames {
                pane: id,
                channel,
                image,
                keys,
            }));
            true
        });
        out.push(Effect::Timer(
            TimerKey::Images(id),
            next.map(|due| due.saturating_sub(now)),
        ));
        if graphics.images.is_empty() && current.images.is_empty() && cache.loading.is_none() {
            self.images = None;
        }
    }

    pub(super) fn wait_for_pixels(&mut self, seq: u64) -> bool {
        if let Some(cache) = &mut self.images
            && cache.loading.is_some()
        {
            cache.unacked = Some(seq);
            return true;
        }
        false
    }
}

impl S {
    pub(super) fn image_reply(&mut self, epoch: super::Epoch, update: Update, out: &mut Effects) {
        if let Update::ImageFrames {
            pane,
            image,
            keys,
            result,
        } = update
            && let Some(p) = self.pane_runtime.get_mut(&pane)
            && p.live().is_some_and(|(owner, _)| owner == epoch)
            && let Some(cache) = &mut p.images
        {
            cache.receive(image, &keys, result.ok(), self.frame_time);
            self.refresh_images(pane, out);
        }
    }

    pub(super) fn refresh_images(&mut self, id: PaneId, out: &mut Effects) {
        if let Some(pane) = self.pane_runtime.get_mut(&id)
            && pane.images.is_some()
            && (pane.live().is_some() || pane.viewport.is_some())
        {
            pane.sync_images(id, self.frame_time, out);
            out.push(Effect::Rows(id, Damage::Rows(Vec::new())));
        }
    }

    pub(super) fn pixels(
        &mut self,
        id: PaneId,
        batch: &Arc<Batch>,
        pixels: Vec<Option<Pixels>>,
        out: &mut Effects,
    ) {
        let Some(cache) = self
            .pane_runtime
            .get_mut(&id)
            .and_then(|p| p.images.as_mut())
        else {
            return;
        };
        if !cache
            .loading
            .as_ref()
            .is_some_and(|b| Arc::ptr_eq(b, batch))
        {
            return;
        }
        cache.loading = None;
        for ((key, ..), frame) in batch.0.iter().zip(pixels) {
            if let Some(frame) = frame {
                cache.frames.insert(*key, frame);
            } else {
                cache.lost.insert(*key);
            }
        }
        self.refresh_images(id, out);
    }
}

impl Images {
    fn collect(
        &mut self,
        id: PaneId,
        current: &Graphics,
        frozen: Option<&Graphics>,
        out: &mut Effects,
    ) {
        let images = || {
            current
                .images
                .iter()
                .chain(frozen.into_iter().flat_map(|g| &g.images))
        };
        let listed: BTreeSet<_> = images()
            .flat_map(|i| i.frame_keys().map(|k| (i.id, k)))
            .collect();
        self.lost.retain(|k| listed.contains(k));
        self.missing.retain(|k, _| listed.contains(k));
        let mut batch = BTreeMap::new();
        for image in images() {
            let Some(key) = image.shown_key().map(|k| (image.id, k)) else {
                continue;
            };
            if self.frames.contains_key(&key) {
                continue;
            }
            if !image.rgba.is_empty() {
                self.frames.insert(
                    key,
                    Pixels::from_shared(image.width, image.height, image.rgba.clone()),
                );
            } else if let Some(shared) = &image.shared
                && self.loading.is_none()
                && !self.lost.contains(&key)
            {
                batch.insert(key, (key, shared.name.clone(), image.width, image.height));
            }
        }
        if !batch.is_empty() {
            let batch = Arc::new(Batch(batch.into_values().collect()));
            self.loading = Some(batch.clone());
            out.push(Effect::ReadPixels(id, batch));
        }
        self.drawn
            .retain(|id, _| frozen.unwrap_or(current).images.iter().any(|i| i.id == *id));
        self.frames.retain(|k, _| listed.contains(k));
    }

    pub(super) fn receive(
        &mut self,
        image: u32,
        keys: &[u64],
        frames: Option<Vec<ImageFrame>>,
        time: f64,
    ) {
        if self.pending.get(&image).map(Vec::as_slice) != Some(keys) {
            return;
        }
        self.pending.remove(&image);
        let retry = frames
            .is_none()
            .then(|| Duration::from_secs_f64(time) + Duration::from_secs(1));
        let frames = frames.unwrap_or_default();
        if !frames.iter().any(|f| keys.contains(&f.key)) {
            self.missing
                .extend(keys.iter().map(|&k| ((image, k), retry)));
        }
        for f in frames {
            let pixels = self
                .frames
                .entry((image, f.key))
                .or_insert_with(|| Pixels::from_shared(f.width, f.height, f.rgba));
            if !keys.contains(&f.key) {
                self.drawn.insert(image, pixels.clone());
            }
        }
    }

    fn prepare(
        &mut self,
        graphics: &Graphics,
        now: Duration,
        mut fetch: impl FnMut(u32, Vec<u64>) -> bool,
    ) -> Option<Duration> {
        self.missing.retain(|_, due| due.is_none_or(|t| t > now));
        let mut next = self.missing.values().copied().flatten().min();
        self.players.retain(|id, _| {
            graphics
                .images
                .iter()
                .any(|i| i.id == *id && !i.frames.is_empty())
        });
        let mut waiting = false;
        for image in &graphics.images {
            let id = image.id;
            let ready = |key| self.frames.contains_key(&(id, key));
            let reading = |key| {
                image.shared.is_some()
                    && image.shown_key() == Some(key)
                    && !self.lost.contains(&(id, key))
            };
            if self.pending.len() < MAX_REQUESTS && !self.pending.contains_key(&id) {
                let mut keys = Vec::new();
                for k in image.frame_keys() {
                    if !ready(k)
                        && !reading(k)
                        && !self.missing.contains_key(&(id, k))
                        && !keys.contains(&k)
                    {
                        keys.push(k);
                    }
                }
                if !keys.is_empty() && fetch(id, keys.clone()) {
                    self.pending.insert(id, keys);
                }
            }
            let key = if image.frames.is_empty() {
                image.generation
            } else {
                let player = self
                    .players
                    .entry(id)
                    .or_insert_with(|| Player::new(image.playback, now));
                let (index, due) = player.advance(image, now, ready);
                next = next.into_iter().chain(due).min();
                image.frames[index].key
            };
            if let Some(pixels) = self.frames.get(&(id, key)) {
                self.drawn.insert(id, pixels.clone());
            } else if !self.drawn.contains_key(&id)
                && (reading(key) || self.pending.contains_key(&id))
            {
                waiting = true;
            }
        }
        if !waiting {
            self.pictures = graphics
                .placements
                .iter()
                .filter_map(|p| {
                    let pixels = self.drawn.get(&p.image)?;
                    Some(Picture::new(p, graphics.cell, pixels))
                })
                .collect();
            self.pictures.sort_by_key(|p| p.z);
        }
        next
    }
}

struct Player {
    playback: Playback,
    index: usize,
    since: Duration,
    loops: u32,
}

impl Player {
    fn new(playback: Playback, now: Duration) -> Self {
        Self {
            playback,
            index: playback.frame as usize,
            since: now,
            loops: 0,
        }
    }

    fn advance(
        &mut self,
        image: &GraphicImage,
        now: Duration,
        arrived: impl Fn(u64) -> bool,
    ) -> (usize, Option<Duration>) {
        let frames = &image.frames;
        let playback = image.playback;
        if self.playback.frame != playback.frame {
            *self = Self::new(playback, now);
        } else if self.playback != playback {
            if self.playback.state == PlaybackState::Stopped {
                self.since = now;
            }
            self.playback = playback;
            self.loops = 0;
        }
        self.index = self.index.min(frames.len().saturating_sub(1));
        let moving = matches!(
            playback.state,
            PlaybackState::Running | PlaybackState::Loading
        );
        if !moving
            || frames.iter().all(|frame| frame.gap == 0)
            || (playback.loops > 0 && self.loops >= playback.loops)
        {
            return (self.index, None);
        }
        let gap = |index: usize| Duration::from_millis(frames[index].gap.into());
        let due = self.since + gap(self.index);
        if now < due {
            return (self.index, Some(due));
        }
        let mut index = self.index;
        let mut loops = self.loops;
        loop {
            index = (index + 1) % frames.len();
            if index == 0 {
                if playback.state == PlaybackState::Loading {
                    return (self.index, None);
                }
                loops += 1;
                if playback.loops > 0 && loops >= playback.loops {
                    self.loops = loops;
                    return (self.index, None);
                }
            }
            if frames[index].gap > 0 {
                break;
            }
        }
        if !arrived(frames[index].key) {
            return (self.index, None);
        }
        self.index = index;
        self.loops = loops;
        self.since = now;
        (index, Some(now + gap(index)))
    }
}
