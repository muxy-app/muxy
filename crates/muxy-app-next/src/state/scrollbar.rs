use std::time::Duration;

use muxy_app_core::PaneId;
use muxy_protocol::MouseButton;
use muxy_ui_next::{ScrollThumb, motion, theme::Metrics};
use rune::{Color, El, Phase};

use super::{
    Effect, Effects, PaneRuntime, S, TimerKey, messages::Damage, mouse::Pointer, scroll::maximum,
};

#[derive(Default)]
pub(super) struct Bar {
    shown: bool,
    hover: bool,
    grab: Option<f32>,
}

impl Bar {
    fn reveal(&mut self, id: PaneId, out: &mut Effects) {
        self.shown = true;
        out.push(Effect::Timer(
            TimerKey::Thumb(id),
            Some(motion::SCROLL_REVEAL),
        ));
    }

    pub(super) fn visible(&self) -> bool {
        self.shown || self.active()
    }

    fn active(&self) -> bool {
        self.hover || self.grab.is_some()
    }
}

impl PaneRuntime {
    pub(super) fn reports_wheel(&self, enabled: bool) -> bool {
        enabled
            && self.live().is_some()
            && self
                .modes
                .is_some_and(|m| m.mouse_tracking || m.alternate_scroll)
    }

    pub(super) fn reveal(&mut self, id: PaneId, out: &mut Effects) {
        self.bar.reveal(id, out);
        let settle = self.scroll.view.is_some()
            && self.scroll.wanted < 1.0
            && self.bar.grab.is_none()
            && self.drag.is_none();
        out.push(Effect::Timer(
            TimerKey::Settle(id),
            settle.then_some(Duration::from_millis(200)),
        ));
    }
}

impl S {
    fn thumb(&self, id: PaneId) -> Option<ScrollThumb> {
        let p = self.pane_runtime.get(&id)?;
        if !p.scrollable() || p.reports_wheel(self.terminal.options.mouse_reporting) {
            return None;
        }
        let f = p.viewport?;
        let m = Metrics::new(self.settings.appearance.interface_size.multiplier());
        ScrollThumb::new(
            m,
            [f.width, f.height],
            f.size.rows,
            maximum(p.displayed()?, p.height()),
            p.scroll.wanted,
        )
    }

    pub(crate) fn scrollbar(&self, id: PaneId, colors: [Color; 2]) -> Option<El> {
        let bar = &self.pane_runtime.get(&id)?.bar;
        if !bar.visible() {
            return None;
        }
        Some(self.thumb(id)?.draw(colors, bar.active()))
    }

    pub(super) fn hide_bar(&mut self, id: PaneId, out: &mut Effects) {
        if let Some(p) = self.pane_runtime.get_mut(&id)
            && std::mem::take(&mut p.bar.shown)
            && !p.bar.active()
        {
            out.push(Effect::Rows(id, Damage::Rows(Vec::new())));
        }
    }

    pub(super) fn settle(&mut self, id: PaneId, out: &mut Effects) {
        if let Some(p) = self.pane_runtime.get(&id)
            && p.bar.grab.is_none()
            && p.drag.is_none()
            && p.scroll.prompt.is_none()
            && p.preserves(p.grid())
            && p.scroll.wanted < 1.0
        {
            self.bottom(id, out);
        }
    }

    pub(super) fn scrollbar_input(
        &mut self,
        id: PaneId,
        kind: Pointer,
        [x, y]: [f32; 2],
        out: &mut Effects,
    ) -> bool {
        let thumb = self.thumb(id);
        let Some(p) = self.pane_runtime.get_mut(&id) else {
            return false;
        };
        let bar = &mut p.bar;
        let near = thumb.as_ref().is_some_and(|t| t.contains(x, y));
        match kind {
            Pointer::Hover(_) | Pointer::Leave => {
                let hover = near && matches!(kind, Pointer::Hover(_));
                if bar.hover != hover {
                    bar.hover = hover;
                    bar.reveal(id, out);
                    out.push(Effect::Rows(id, Damage::Rows(Vec::new())));
                }
                return hover;
            }
            Pointer::Drag(phase, MouseButton::Left, _) => {
                if phase == Phase::Up && bar.grab.take().is_some() {
                    bar.hover = near;
                    p.reveal(id, out);
                    out.push(Effect::Rows(id, Damage::Rows(Vec::new())));
                    return true;
                }
                let Some(t) = thumb else { return false };
                if phase == Phase::Down && near && (bar.shown || bar.hover) {
                    let page = t.page(y);
                    if page == 0.0 {
                        bar.grab = Some(y - t.top);
                        p.glide = None;
                        out.push(Effect::Rows(id, Damage::Rows(Vec::new())));
                    } else {
                        let target = p.scroll.wanted + page;
                        self.scroll_to(id, target, out);
                    }
                } else if phase == Phase::Move
                    && let Some(grab) = bar.grab
                {
                    self.scroll_to(id, t.position(y - grab), out);
                } else {
                    return false;
                }
            }
            _ => return false,
        }
        true
    }
}

pub(super) struct Glide {
    from: f64,
    target: f64,
    started: f64,
}

impl S {
    pub(super) fn wheel(&mut self, id: PaneId, delta: f64, discrete: bool, out: &mut Effects) {
        let Some(p) = self.pane_runtime.get_mut(&id) else {
            return;
        };
        let from = p.scroll.wanted;
        if !discrete {
            self.scroll_to(id, from + delta, out);
            return;
        }
        let base = p
            .glide
            .as_ref()
            .filter(|g| (g.target - from) * delta > 0.0)
            .map_or(from, |g| g.target);
        let mut target = (base + delta).max(0.0);
        if let Some(grid) = p.displayed().filter(|g| g.history_fresh) {
            target = target.min(maximum(grid, p.height()));
        }
        p.glide = Some(Glide {
            from,
            target,
            started: self.frame_time,
        });
        out.push(Effect::Timer(TimerKey::Glide(id), Some(Duration::ZERO)));
    }

    pub(super) fn glide(&mut self, id: PaneId, out: &mut Effects) {
        let Some(p) = self.pane_runtime.get_mut(&id).filter(|p| p.scrollable()) else {
            return;
        };
        let Some(g) = p.glide.take() else { return };
        let remaining =
            (1.0 - (self.frame_time - g.started) / f64::from(motion::SCROLL_TIME)).clamp(0.0, 1.0);
        let rows = g.target + (g.from - g.target) * remaining.powi(3);
        if remaining > 0.0 {
            p.glide = Some(g);
            out.push(Effect::Timer(TimerKey::Glide(id), Some(Duration::ZERO)));
        }
        if let Some(screen) = &p.screen {
            p.scroll.move_to(screen.grid(), rows);
            p.reveal(id, out);
            self.resolve_scroll(id, out);
        }
    }
}
