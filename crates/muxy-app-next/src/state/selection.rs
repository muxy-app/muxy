use std::time::Duration;

use muxy_app_core::{
    PaneId,
    selection::{Grid, Point, Selection},
};
use muxy_client::RunGrid;
use rune::{Mods, Phase};

use super::{Effect, Effects, PaneRuntime, S, TimerKey, messages::Damage};

pub(crate) fn borrowed(grid: &RunGrid) -> Grid<'_> {
    Grid {
        cols: grid.size.cols,
        history: &grid.history,
        rows: &grid.rows,
    }
}

#[derive(Clone, Copy)]
pub(super) struct Drag {
    origin: Selection,
    clicks: u32,
    pointer: [f32; 2],
    delta: f64,
}

impl PaneRuntime {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub(super) fn point_at(&self, [x, y]: [f32; 2], slide: f32, nearest: bool) -> Option<Point> {
        let grid = self.displayed()?;
        if y >= 0.0 && y < slide {
            return None;
        }
        let offset = self.scroll.offset;
        let fractional = (offset.ceil() - offset) as f32;
        let last = self.height().saturating_sub(1) + usize::from(fractional > 0.0);
        let visible = ((y + fractional - slide) as usize).min(last);
        let index =
            (self.start(grid) + visible).min(grid.history.len() + grid.rows.len().checked_sub(1)?);
        Some(Point {
            row: isize::try_from(index).ok()? - isize::try_from(grid.history.len()).ok()?,
            column: (if nearest { x.round() } else { x } as u16).min(grid.size.cols),
        })
    }

    fn unit(&self, position: [f32; 2], slide: f32, clicks: u32, words: &str) -> Option<Selection> {
        let point = self.point_at(position, slide, clicks < 2)?;
        let grid = borrowed(self.displayed()?);
        Some(match clicks {
            0 | 1 => Selection::new(point, point),
            2 => Selection::word(point, grid, words),
            _ => Selection::row(point, grid),
        })
    }

    pub(super) fn select(&mut self, selection: Selection) {
        self.scroll.cancel_prompt();
        self.selection = (!selection.is_empty()).then_some(selection);
        self.selection_rows = self
            .selection
            .zip(self.displayed())
            .map_or_else(Vec::new, |(s, g)| s.rows(borrowed(g)));
    }

    pub(super) fn select_lines(&mut self, first: isize, last: isize) {
        if let Some(grid) = self.displayed() {
            self.select(Selection::new(
                Point {
                    row: first,
                    column: 0,
                },
                Point {
                    row: last,
                    column: grid.size.cols,
                },
            ));
        }
    }

    pub(super) fn preserves(&self, grid: Option<&RunGrid>) -> bool {
        self.selection
            .is_none_or(|s| grid.is_some_and(|g| s.rows(borrowed(g)) == self.selection_rows))
    }

    pub(super) fn validate_selection(&mut self) {
        if !self.preserves(self.displayed()) {
            self.clear_selection();
        }
    }

    pub(super) fn clear_selection(&mut self) {
        self.selection = None;
        self.selection_rows.clear();
        self.stop_drag();
    }

    pub(super) fn stop_drag(&mut self) {
        if self.drag.take().is_some_and(|d| d.delta != 0.0) {
            self.scroll.wanted = self.scroll.offset;
        }
    }

    pub(super) fn selected_text(&self) -> Option<String> {
        let text = self.selection?.text(borrowed(self.displayed()?));
        (!text.is_empty()).then_some(text)
    }

    fn extend(&mut self, slide: f32, words: &str) {
        let Some(d) = self.drag else { return };
        let Some(target) = self.unit(d.pointer, slide, d.clicks, words) else {
            return;
        };
        let mut selection = if target.anchor < d.origin.anchor {
            Selection::new(d.origin.head, target.anchor)
        } else {
            Selection::new(d.origin.anchor, target.head)
        };
        selection.block = d.origin.block;
        self.select(selection);
    }

    fn track_edge(&mut self, id: PaneId, pointer: [f32; 2], out: &mut Effects) {
        let height = f32::from(self.viewport.map_or(0, |f| f.size.rows));
        let Some(d) = &mut self.drag else { return };
        d.pointer = pointer;
        let y = pointer[1];
        let edge = (height / 2.0).min(1.0);
        let delta = if y < edge {
            (edge - y).ceil().min(5.0)
        } else if y > height - edge {
            -(y - height + edge).ceil().min(5.0)
        } else {
            0.0
        };
        if delta == 0.0 && d.delta != 0.0 {
            self.scroll.wanted = self.scroll.offset;
            out.push(Effect::Timer(TimerKey::Selection(id), None));
        } else if delta != 0.0 && (d.delta == 0.0 || (delta > 0.0) != (d.delta > 0.0)) {
            schedule(id, out);
        }
        d.delta = f64::from(delta);
    }
}

fn schedule(id: PaneId, out: &mut Effects) {
    out.push(Effect::Timer(
        TimerKey::Selection(id),
        Some(Duration::from_millis(50)),
    ));
}

impl S {
    pub(super) fn select_pointer(
        &mut self,
        id: PaneId,
        phase: Phase,
        gesture: super::mouse::Gesture,
        pointer: [f32; 2],
        mods: Mods,
        out: &mut Effects,
    ) {
        let Some(p) = self.pane_runtime.get_mut(&id) else {
            return;
        };
        let options = &self.terminal.options;
        let words = &options.selection_word_chars;
        let slide = gesture.slide;
        if phase == Phase::Down {
            let previous = p.selection.filter(|_| mods.shift);
            p.clear_selection();
            p.glide = None;
            let block = mods.alt || previous.is_some_and(|s| s.block);
            let clicks = if block || previous.is_some() {
                1
            } else {
                gesture.clicks
            };
            let Some(mut origin) = p.unit(pointer, slide, clicks, words) else {
                out.push(Effect::Rows(id, Damage::Rows(Vec::new())));
                return;
            };
            if let Some(selection) = previous {
                origin = Selection::new(selection.anchor, selection.anchor);
            }
            origin.block = block;
            p.drag = Some(Drag {
                origin,
                clicks,
                pointer,
                delta: 0.0,
            });
        } else if p.drag.is_none() {
            return;
        } else if !gesture.cancelled {
            p.track_edge(id, pointer, out);
        }
        if !gesture.cancelled {
            p.extend(slide, words);
        }
        if phase == Phase::Up {
            p.stop_drag();
            out.push(Effect::Timer(TimerKey::Selection(id), None));
            if p.scroll.view.is_some() {
                p.reveal(id, out);
            }
            if !gesture.cancelled && p.selection.is_some() {
                if cfg!(target_os = "linux") {
                    out.push(Effect::Primary(id));
                }
                if options
                    .copy_on_select
                    .unwrap_or(self.settings.clipboard.copy_on_select)
                    && let Some(text) = p.selected_text()
                {
                    out.push(Effect::Copy(text));
                    self.problems.notice =
                        Some((muxy_core::tr!("Copied to clipboard").into_owned(), None));
                }
            }
        }
        out.push(Effect::Rows(id, Damage::Rows(Vec::new())));
    }

    pub(super) fn scroll_selection(&mut self, id: PaneId, out: &mut Effects) {
        let Some(p) = self.pane_runtime.get_mut(&id).filter(|p| p.scrollable()) else {
            return;
        };
        let Some(d) = p.drag.filter(|d| d.delta != 0.0) else {
            return;
        };
        let before = p.scroll.offset;
        let target = (before + d.delta).max(0.0);
        if target == 0.0 {
            if before == 0.0 {
                return;
            }
            p.scroll.wanted = 0.0;
            p.scroll.offset = 0.0;
            p.scroll.pending = None;
            p.reveal(id, out);
            out.push(Effect::Rows(id, Damage::All));
        } else {
            self.scroll_to(id, target, out);
        }
        if self.pane_runtime[&id].scroll.offset.to_bits() != before.to_bits() {
            self.extend_drag(id, out);
        }
    }

    pub(super) fn extend_drag(&mut self, id: PaneId, out: &mut Effects) {
        if let Some(p) = self.pane_runtime.get_mut(&id)
            && let Some(d) = p.drag
        {
            p.extend(0.0, &self.terminal.options.selection_word_chars);
            if d.delta != 0.0 {
                schedule(id, out);
            }
        }
    }

    pub(super) fn typing(&mut self, id: PaneId, out: &mut Effects) {
        if self.terminal.options.selection_clear_on_typing
            && let Some(p) = self.pane_runtime.get_mut(&id)
            && (p.selection.is_some() || p.drag.is_some())
        {
            p.clear_selection();
            out.push(Effect::Rows(id, Damage::Rows(Vec::new())));
        }
        if self.terminal.options.scroll_on_keystroke {
            self.bottom(id, out);
        }
    }
}
