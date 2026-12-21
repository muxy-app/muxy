pub mod contrast;
mod element;
#[cfg(feature = "test-support")]
pub use element::images::ImageProbe;
mod ime;
mod scrollbar;
pub mod slide;
mod state;
mod surface;
pub use ime::{Composition, TerminalInput};
pub use input::PointerHost;
pub use scrollbar::{ScrollbarHost, TerminalScrollbar};
pub use slide::SlideClock;
pub use state::TerminalState;
mod images;
mod input;
mod profiler;
mod style;

pub use images::{
    GraphicFrame, GraphicImage, GraphicPlacement, Graphics, ImageFrame, ImagePixels, Playback,
    PlaybackState, SharedPixels,
};
pub use input::{Cell, ImeHost, MouseAction, MouseCell, TerminalEvent, TerminalMouse, TextPoint};
pub use profiler::{Counter, ProfileSpan, TerminalProfiler};
pub use style::{
    CellAdjustment, CellStyle, CursorShape, FontMap, FontOptions, OverlayColor, PaddingColor,
    PaletteColor, TerminalPalette, TerminalStyle, Underline,
};

use crate::runtime::{
    Bounds, Context, ElementId, Entity, FocusHandle, IntoElement, Pixels, Size, Window, px,
};
use crate::{Identified, Stack, Style};
use std::ops::Range;
use std::time::Instant;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GridSize {
    pub cols: u16,
    pub rows: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GridLimits {
    pub max_cols: u16,
    pub max_rows: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CellSize {
    pub width: u16,
    pub height: u16,
}

impl Default for CellSize {
    fn default() -> Self {
        Self {
            width: 8,
            height: 16,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TerminalLayout {
    pub content: Bounds<Pixels>,
    pub cell: Size<Pixels>,
    pub physical_cell: CellSize,
    pub viewport: GridSize,
    pub header_background: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollMetrics {
    pub enabled: bool,
    pub rows: u16,
    pub scrollable_rows: f64,
    pub requested_rows: f64,
    pub revision: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Independent pointer and surface state"
)]
pub struct InputState {
    pub visible: bool,
    pub selecting: bool,
    pub accepts_drops: bool,
    pub held_left: bool,
    pub report_pixels: Option<CellSize>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Cursor {
    pub cell: Cell,
    pub shape: CursorShape,
    pub visible: bool,
    pub focused: bool,
    pub blink_visible: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Slide {
    pub offset: f32,
    pub ghost_rows: u16,
}

impl Slide {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn visible(self) -> u16 {
        (self.offset.ceil() as u16).min(self.ghost_rows)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SearchHighlight {
    pub columns: Range<u16>,
    pub current: bool,
}

pub trait GridSource {
    type Run: PartialEq + Clone + 'static;

    fn row(&self, index: usize) -> &[Self::Run];
    fn ghost_row(&self, index: usize) -> &[Self::Run];
    fn run_text<'r>(&self, run: &'r Self::Run) -> &'r str;
    fn run_width(&self, run: &Self::Run) -> u16;
    fn run_style(&self, run: &Self::Run) -> CellStyle;
    fn selected_columns(&self, index: usize) -> Option<Range<u16>>;
    fn search_highlights(&self, index: usize) -> impl Iterator<Item = SearchHighlight>;
}

#[derive(Debug)]
pub struct TerminalFrame<'a, S: GridSource> {
    pub source: &'a S,
    pub grid: GridSize,
    pub viewport: GridSize,
    pub first_row: usize,
    pub history_rows: usize,
    pub content_rows: usize,
    pub pixel_remainder: Pixels,
    pub slide: Slide,
    pub selection: Option<Range<TextPoint>>,
    pub link: &'a [(isize, Range<u16>)],
    pub cursor: Option<Cursor>,
    pub thicken: f32,
    pub cursor_thickness: CellAdjustment,
    pub graphics: Option<&'a Graphics>,
    pub live_graphics: Option<&'a Graphics>,
    pub fetch_images: bool,
}

#[derive(Debug)]
pub struct FrameRow<'a, R> {
    pub slot: usize,
    pub offset: i32,
    pub index: Option<usize>,
    pub runs: &'a [R],
    pub selected: Option<Range<u16>>,
    pub collect_glyphs: bool,
}

impl<'a, S: GridSource> TerminalFrame<'a, S> {
    pub fn rows(&self) -> impl Iterator<Item = FrameRow<'a, S::Run>> + '_ {
        let count = usize::from(self.viewport.rows) + usize::from(self.pixel_remainder < px(0.0));
        let thick = self.thicken > 0.0;
        let ghosts = (0..self.slide.visible()).map(move |above| FrameRow {
            slot: count + usize::from(above),
            offset: -1 - i32::from(above),
            index: None,
            runs: self.source.ghost_row(usize::from(above)),
            selected: None,
            collect_glyphs: thick,
        });
        let available = self.content_rows.saturating_sub(self.first_row);
        let visible = (0..=self.viewport.rows)
            .take(count.min(available))
            .map(move |row| {
                let slot = usize::from(row);
                let index = self.first_row + slot;
                FrameRow {
                    slot,
                    offset: i32::from(row),
                    index: Some(index),
                    runs: self.source.row(index),
                    selected: self
                        .selection
                        .as_ref()
                        .and_then(|_| self.source.selected_columns(index))
                        .filter(|columns| !columns.is_empty()),
                    collect_glyphs: thick || self.cursor.is_some_and(|c| c.cell.row == row),
                }
            });
        ghosts.chain(visible)
    }
}

pub trait TerminalHost: GridSource + ImeHost + Sized + 'static {
    type Profiler: TerminalProfiler;

    fn terminal_state(&self) -> &TerminalState<Self::Run>;
    fn background_alpha(&self) -> f32;
    fn geometry(&self) -> Option<(Bounds<Pixels>, Size<Pixels>)>;
    fn focus(&self) -> &FocusHandle;
    fn scrollbar(&self) -> &TerminalScrollbar;
    fn scrollbar_mut(&mut self) -> &mut TerminalScrollbar;
    fn before_pointer(
        &mut self,
        action: MouseAction,
        position: gpui::Point<Pixels>,
        cx: &mut Context<Self>,
    );
    #[cfg(target_os = "macos")]
    fn native_position(
        &mut self,
        position: crate::native_scroll::ScrollPosition,
        cx: &mut Context<Self>,
    );
    fn terminal_style(&self) -> &TerminalStyle;
    fn grid_limits(&self) -> GridLimits;
    fn input_state(&self) -> InputState;
    fn scroll_metrics(&self, viewport_rows: u16) -> ScrollMetrics;
    fn prepaint(&mut self, now: Instant, window: &Window, cx: &mut Context<Self>);
    fn frame(&self, cell: Size<Pixels>) -> Option<TerminalFrame<'_, Self>>;
    fn layout_changed(&mut self, layout: TerminalLayout, cx: &mut Context<Self>);
    fn images_idle(&mut self, cx: &mut Context<Self>);
    fn event(&mut self, event: TerminalEvent<'_>, cx: &mut Context<Self>) -> bool;
}

pub struct TerminalGrid<H: TerminalHost> {
    surface: Stack<Identified>,
    canvas: crate::runtime::AnyElement,
    host: Entity<H>,
}

impl<H: TerminalHost> TerminalGrid<H> {
    pub fn new(
        style: &Style,
        id: impl Into<ElementId>,
        host: &mut H,
        window: &mut Window,
        cx: &mut Context<H>,
    ) -> Self {
        surface::setup(host, window, cx);
        let entity = cx.entity();
        let surface = Stack::new(style)
            .id(id)
            .direction(crate::Direction::Column)
            .track_focus(host.focus());
        let surface = surface::listeners(surface, host, cx);
        Self {
            surface,
            canvas: Stack::block(style)
                .flexible()
                .min_height(px(0.0))
                .clip(true)
                .child(element::terminal(
                    entity.clone(),
                    &host.terminal_style().palette,
                ))
                .into_any_element(),
            host: entity,
        }
    }

    pub fn finish(self) -> Stack<Identified> {
        self.surface.child(self.canvas)
    }

    #[must_use]
    pub fn children(mut self, children: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.surface = self.surface.children(children);
        self
    }
}

impl<H: TerminalHost> std::fmt::Debug for TerminalGrid<H> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TerminalGrid")
            .field("host", &self.host.entity_id())
            .finish_non_exhaustive()
    }
}
