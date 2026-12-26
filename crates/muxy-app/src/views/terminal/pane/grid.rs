use super::{MouseButton, PaneEvent, PaneState, Selection, TerminalPane};
use muxy_app_core::settings;
use muxy_protocol as wire;
use muxy_ui::runtime::{self, Context, Pixels, Window, px};
use muxy_ui::terminal::{
    self as ui, GridSource, MouseAction, ScrollbarHost, TerminalEvent as Event, TerminalHost,
    TerminalProfiler,
};
use std::ops::Range;
use std::sync::Arc;
use std::time::Instant;

pub(in crate::views::terminal) fn shape(shape: wire::CursorShape) -> ui::CursorShape {
    match shape {
        wire::CursorShape::Block => ui::CursorShape::Block,
        wire::CursorShape::Bar => ui::CursorShape::Bar,
        wire::CursorShape::Underline => ui::CursorShape::Underline,
        wire::CursorShape::Hollow => ui::CursorShape::Hollow,
        wire::CursorShape::Unrecognized(n) => ui::CursorShape::Unrecognized(n),
    }
}
fn color(value: wire::Color) -> ui::PaletteColor {
    match value {
        wire::Color::Default => ui::PaletteColor::Default,
        wire::Color::Indexed(i) => ui::PaletteColor::Indexed(i),
        wire::Color::Rgb(r, g, b) => ui::PaletteColor::Rgb(u32::from_be_bytes([0, r, g, b])),
    }
}
pub(in crate::views::terminal) fn cell_style(s: wire::Style) -> ui::CellStyle {
    ui::CellStyle {
        fg: color(s.fg),
        bg: color(s.bg),
        bold: s.bold,
        italic: s.italic,
        faint: s.faint,
        overline: s.overline,
        strikethrough: s.strikethrough,
        inverse: s.inverse,
        invisible: s.invisible,
        underline_color: color(s.underline_color),
        underline: match s.underline {
            wire::Underline::None => ui::Underline::None,
            wire::Underline::Single => ui::Underline::Single,
            wire::Underline::Double => ui::Underline::Double,
            wire::Underline::Curly => ui::Underline::Curly,
            wire::Underline::Dotted => ui::Underline::Dotted,
            wire::Underline::Dashed => ui::Underline::Dashed,
        },
    }
}
fn adjust(value: settings::CellHeight) -> ui::CellAdjustment {
    match value {
        settings::CellHeight::Natural => ui::CellAdjustment::Natural,
        settings::CellHeight::Percent(n) => ui::CellAdjustment::Percent(n),
        settings::CellHeight::Pixels(n) => ui::CellAdjustment::Pixels(n),
    }
}
fn size(value: wire::Size) -> ui::GridSize {
    ui::GridSize {
        cols: value.cols,
        rows: value.rows,
    }
}
fn cell(value: wire::CellSize) -> ui::CellSize {
    ui::CellSize {
        width: value.width,
        height: value.height,
    }
}

#[derive(Debug)]
struct Shared(String);
impl ui::SharedPixels for Shared {
    fn load(&self, width: u32, height: u32) -> Option<muxy_ui::Bitmap> {
        let len = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        wire::shared_memory::take(&self.0, len, |pixels| {
            muxy_ui::Bitmap::from_rgba(width, height, pixels.to_vec())
        })
        .ok()?
    }
}

pub(in crate::views::terminal) fn graphics(source: &wire::Graphics) -> ui::Graphics {
    ui::Graphics {
        cell: cell(source.cell),
        images: source
            .images
            .iter()
            .map(|image| ui::GraphicImage {
                id: image.id,
                generation: image.generation,
                width: image.width,
                height: image.height,
                pixels: if !image.rgba.is_empty() {
                    ui::ImagePixels::Inline(image.rgba.clone())
                } else if let Some(shared) = &image.shared {
                    ui::ImagePixels::Shared(Arc::new(Shared(shared.name.clone())))
                } else {
                    ui::ImagePixels::Deferred
                },
                frames: image
                    .frames
                    .iter()
                    .map(|f| ui::GraphicFrame {
                        key: f.key,
                        gap: f.gap,
                    })
                    .collect(),
                playback: ui::Playback {
                    frame: image.playback.frame,
                    loops: image.playback.loops,
                    state: match image.playback.state {
                        wire::PlaybackState::Stopped => ui::PlaybackState::Stopped,
                        wire::PlaybackState::Loading => ui::PlaybackState::Loading,
                        wire::PlaybackState::Running => ui::PlaybackState::Running,
                        wire::PlaybackState::Unrecognized(n) => ui::PlaybackState::Unrecognized(n),
                    },
                },
            })
            .collect(),
        placements: source
            .placements
            .iter()
            .map(|p| ui::GraphicPlacement {
                image: p.image,
                id: p.id,
                column: p.column,
                row: p.row,
                offset: p.offset,
                size: p.size,
                source: p.source,
                z: p.z,
            })
            .collect(),
    }
}

impl TerminalPane {
    pub(super) fn refresh_style(&mut self) {
        let s = &self.terminal;
        let o = &s.options;
        let target = &mut self.appearance;
        target.font_size = px(s.font_size);
        target.cell_height = adjust(s.cell_height);
        target.padding_x = o.padding_x.map(px);
        target.padding_y = o.padding_y.map(px);
        target.padding_balance = o.padding_balance;
        target.padding_color = match o.padding_color {
            settings::PaddingColor::Background => ui::PaddingColor::Background,
            settings::PaddingColor::Extend => ui::PaddingColor::Extend,
            settings::PaddingColor::ExtendAlways => ui::PaddingColor::ExtendAlways,
        };
        target.background_opacity_cells = o.background_opacity_cells;
        if target.font_families != s.font_families {
            target.font_families.clone_from(&s.font_families);
        }
        if self.font_snapshot.as_ref() != Some(&s.font) {
            let font = &s.font;
            target.font = ui::FontOptions {
                bold: font.bold.clone(),
                italic: font.italic.clone(),
                bold_italic: font.bold_italic.clone(),
                features: font.features.clone(),
                cell_width: adjust(font.cell_width),
                thicken: font.thicken,
                thicken_strength: font.thicken_strength,
                codepoints: font
                    .codepoints
                    .iter()
                    .map(|m| ui::FontMap {
                        start: m.start,
                        end: m.end,
                        family: m.family.clone().into(),
                    })
                    .collect(),
            };
            self.font_snapshot = Some(font.clone());
        }
    }

    pub(in crate::views::terminal) fn refresh_images(&mut self, cx: &mut Context<Self>) -> bool {
        self.graphics = self.grid.as_ref().map(|g| graphics(&g.graphics));
        self.update_images(cx)
    }

    pub(super) fn update_images(&self, cx: &mut Context<Self>) -> bool {
        let page = self.scroll.view.as_ref().map(|_| &self.scroll.graphics);
        match (self.graphics.as_ref(), page) {
            (Some(live), Some(page)) => self.renderer.update(&[live, page], cx),
            (Some(g), None) | (None, Some(g)) => self.renderer.update(&[g], cx),
            _ => self.renderer.update(&[], cx),
        }
    }
}

impl GridSource for TerminalPane {
    type Run = wire::Run;
    fn row(&self, index: usize) -> &[Self::Run] {
        self.displayed_grid()
            .and_then(|grid| grid.content_row(index))
            .unwrap_or_default()
    }
    fn ghost_row(&self, index: usize) -> &[Self::Run] {
        self.slide.ghost(index)
    }
    fn run_text<'r>(&self, run: &'r Self::Run) -> &'r str {
        &run.text
    }
    fn run_width(&self, run: &Self::Run) -> u16 {
        run.width
    }
    fn run_style(&self, run: &Self::Run) -> ui::CellStyle {
        cell_style(run.style)
    }
    fn selected_columns(&self, index: usize) -> Option<Range<u16>> {
        let grid = self.displayed_grid()?;
        let row = isize::try_from(index).ok()? - isize::try_from(grid.history.len()).ok()?;
        Some(self.selection?.columns(row, grid))
    }
    fn search_highlights(&self, index: usize) -> impl Iterator<Item = ui::SearchHighlight> {
        self.find
            .as_ref()
            .zip(self.displayed_grid())
            .into_iter()
            .flat_map(move |(find, grid)| find.results.highlights(grid, index))
            .map(|(found, current)| ui::SearchHighlight {
                columns: found.start..found.end,
                current,
            })
    }
}
impl ui::ImeHost for TerminalPane {
    fn ime_text(&self) -> &str {
        &self.composition.text
    }
    fn ime_selection(&self) -> Option<Range<usize>> {
        (self.state == PaneState::Live).then(|| self.composition.selection.clone())
    }
    fn ime_cursor(&self) -> Option<ui::Cell> {
        let grid = self.grid.as_ref()?;
        Some(ui::Cell {
            row: grid.cursor.row.min(grid.size.rows.saturating_sub(1)),
            column: grid.cursor.col.min(grid.size.cols.saturating_sub(1)),
        })
    }
}

pub(crate) struct Profiler;
impl TerminalProfiler for Profiler {
    type Span = muxy_desktop_core::profiler::Span;
    fn span(metric: ui::ProfileSpan) -> Self::Span {
        use crate::profiler::Metric;
        use ui::ProfileSpan as Span;
        crate::profiler::span(match metric {
            Span::TerminalRender => Metric::TerminalRender,
            Span::TerminalPrepaint => Metric::TerminalPrepaint,
            Span::TerminalPrepare => Metric::TerminalPrepare,
            Span::TerminalPaint => Metric::TerminalPaint,
            Span::NativeScrollSync => Metric::NativeScrollSync,
        })
    }
    fn count(metric: ui::Counter, amount: usize) {
        use crate::profiler::Metric;
        use ui::Counter;
        crate::profiler::count(
            match metric {
                Counter::RowCacheHit => Metric::RowCacheHit,
                Counter::RowCacheMiss => Metric::RowCacheMiss,
                Counter::PaintQuads => Metric::PaintQuads,
                Counter::PaintDots => Metric::PaintDots,
                Counter::PaintLayers => Metric::PaintLayers,
                Counter::PaintPaths => Metric::PaintPaths,
            },
            amount,
        );
    }
    fn bypass_row_cache() -> bool {
        crate::profiler::bypass_row_cache()
    }
}

impl TerminalHost for TerminalPane {
    type Profiler = Profiler;
    fn terminal_state(&self) -> &ui::TerminalState<wire::Run> {
        &self.renderer
    }
    fn terminal_style(&self) -> &ui::TerminalStyle {
        &self.appearance
    }
    fn focus(&self) -> &runtime::FocusHandle {
        &self.focus
    }
    fn background_alpha(&self) -> f32 {
        self.background_alpha()
    }
    fn geometry(&self) -> Option<(runtime::Bounds<Pixels>, runtime::Size<Pixels>)> {
        self.geometry
    }
    fn grid_limits(&self) -> ui::GridLimits {
        ui::GridLimits {
            max_cols: wire::MAX_COLS,
            max_rows: wire::MAX_ROWS,
        }
    }
    fn scrollbar(&self) -> &ui::TerminalScrollbar {
        &self.scrollbar
    }
    fn scrollbar_mut(&mut self) -> &mut ui::TerminalScrollbar {
        &mut self.scrollbar
    }
    fn input_state(&self) -> ui::InputState {
        ui::InputState {
            visible: self.native_visible,
            selecting: self.selecting.is_some(),
            accepts_drops: self.state == PaneState::Live,
            held_left: self.held_buttons.contains(&MouseButton::Left),
            report_pixels: self
                .sent_cell_size
                .filter(|(channel, _)| {
                    self.channel() == Some(*channel) && self.input_modes.mouse_pixels
                })
                .map(|(_, size)| cell(size)),
        }
    }
    fn scroll_metrics(&self, rows: u16) -> ui::ScrollMetrics {
        let rows = if rows == 0 {
            self.viewport
                .or_else(|| self.grid.as_ref().map(|g| g.size))
                .map_or(0, |s| s.rows)
        } else {
            rows
        };
        ui::ScrollMetrics {
            rows,
            enabled: self.scrolls_history() && self.grid.is_some(),
            scrollable_rows: self.scrollable_rows(rows),
            requested_rows: self.scroll.requested_rows(),
            revision: self.scroll.revision,
        }
    }
    fn prepaint(&mut self, now: Instant, window: &Window, cx: &mut Context<Self>) {
        self.sync_cursor_blink(window, cx);
        self.sample_slide(now);
    }
    fn frame(&self, cell: runtime::Size<Pixels>) -> Option<ui::TerminalFrame<'_, Self>> {
        let grid = self.displayed_grid()?;
        let live = self.scroll.view.is_none();
        let cursor = grid.cursor;
        Some(ui::TerminalFrame {
            source: self,
            grid: size(grid.size),
            viewport: size(self.viewport.unwrap_or(grid.size)),
            first_row: self.visible_start(grid),
            history_rows: grid.history.len(),
            content_rows: grid.history.len() + grid.rows.len(),
            pixel_remainder: px(self.scroll.pixel_remainder(f32::from(cell.height))),
            slide: self.slide.snapshot(),
            selection: self.selection.map(Selection::normalized),
            link: if self.link_hover.target.is_some() {
                &self.link_hover.spans
            } else {
                &[]
            },
            cursor: live.then(|| ui::Cursor {
                cell: ui::Cell {
                    row: cursor.row,
                    column: cursor.col,
                },
                shape: shape(cursor.shape),
                visible: cursor.visible,
                focused: self.focused,
                blink_visible: self.cursor_blink.visible,
            }),
            thicken: if self.terminal.font.thicken {
                f32::from(self.terminal.font.thicken_strength) / 255.0
            } else {
                0.0
            },
            cursor_thickness: adjust(self.terminal.options.cursor_thickness),
            graphics: if live {
                self.graphics.as_ref()
            } else {
                Some(&self.scroll.graphics)
            },
            live_graphics: if live { None } else { self.graphics.as_ref() },
            fetch_images: self.state == PaneState::Live,
        })
    }
    fn layout_changed(&mut self, layout: ui::TerminalLayout, cx: &mut Context<Self>) {
        self.set_header_background(layout.header_background, cx);
        self.cell_height = f32::from(layout.cell.height);
        self.set_viewport(
            wire::Size {
                cols: layout.viewport.cols,
                rows: layout.viewport.rows,
            },
            cx,
        );
        self.geometry = Some((layout.content, layout.cell));
        let size = wire::CellSize {
            width: layout.physical_cell.width,
            height: layout.physical_cell.height,
        };
        if let Some(channel) = self.channel()
            && self.sent_cell_size != Some((channel, size))
        {
            self.sent_cell_size = Some((channel, size));
            cx.emit(PaneEvent::CellSize(channel, size));
        }
    }
    fn images_idle(&mut self, cx: &mut Context<Self>) {
        if let Some((channel, seq)) = self.unacked.take()
            && self.channel() == Some(channel)
        {
            cx.emit(PaneEvent::Ack(channel, seq));
        }
    }
    #[cfg(target_os = "macos")]
    fn native_position(
        &mut self,
        position: muxy_ui::native_scroll::ScrollPosition,
        cx: &mut Context<Self>,
    ) {
        self.native_position(position, cx);
    }
    fn before_pointer(
        &mut self,
        action: MouseAction,
        position: runtime::Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let inside = self.native_visible
            && self
                .geometry
                .is_some_and(|(bounds, _)| bounds.contains(&position));
        let reclaim = match action {
            MouseAction::Press { .. } => true,
            MouseAction::Motion { .. } => inside,
            MouseAction::Release { button } => {
                button == MouseButton::Left
                    && !self.held_buttons.contains(&button)
                    && !self.scrollbar_dragging()
                    && inside
            }
        };
        if reclaim {
            self.reclaim_size(cx);
        }
    }
    fn event(&mut self, event: Event<'_>, cx: &mut Context<Self>) -> bool {
        match event {
            Event::Intercept(key, window) => {
                if self.focus.is_focused(window) {
                    self.keyboard.pending = None;
                }
                self.key_binding(key, false, window, cx);
            }
            Event::KeyDown(event, window) => self.terminal_key_down(event, window, cx),
            Event::KeyUp(event, window) => self.terminal_key_up(event, window, cx),
            Event::Composition { text, selection } => {
                self.keyboard.pending = None;
                self.composition = ui::Composition { text, selection };
                self.scroll_to_bottom(cx);
                cx.notify();
            }
            Event::Unmark => {
                self.keyboard.pending = None;
                let old = std::mem::take(&mut self.composition);
                self.send_text(&old.text, cx);
                if !old.text.is_empty() {
                    cx.notify();
                }
            }
            Event::Commit(text) => {
                let old = std::mem::take(&mut self.composition);
                if !old.text.is_empty() {
                    self.keyboard.pending = None;
                }
                self.send_text(&text, cx);
                if !old.text.is_empty() {
                    cx.notify();
                }
            }
            Event::Focus => cx.emit(PaneEvent::Focused),
            Event::Mouse(event) => match event.action {
                MouseAction::Press { button, clicks } => self.press(event, button, clicks, cx),
                MouseAction::Motion { held } => self.motion(event, held, cx),
                MouseAction::Release { button } => self.release(event, button, cx),
            },
            Event::SelectionLost => self.stop_selecting(),
            Event::Scroll(event) => self.wheel(&event, cx),
            Event::ScrollbarStart => self.prepare_saved_history(cx),
            Event::ScrollTo(rows) => self.scroll_to(rows, cx),
            Event::ScrollbarEnd => self.settle_scroll(cx),
            Event::DroppedPaths(paths) => self.drop_paths(paths, cx),
            Event::LinkHover(point) => self.resolve_hover(point, cx),
            Event::LinkClick(_) => return self.open_hovered(cx),
            Event::RequestFrames { image, keys } => cx.emit(PaneEvent::ImageFrames { image, keys }),
        }
        false
    }
}
