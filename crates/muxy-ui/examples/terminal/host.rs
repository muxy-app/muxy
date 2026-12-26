use super::source::{Buffer, Run};
use muxy_ui::runtime::{
    Bounds, Context, FocusHandle, IntoElement, MouseButton, Pixels, Point, Render, Size, Window, px,
};
use muxy_ui::terminal::{
    Cell, CellSize, Composition, Counter, GridLimits, ImeHost, InputState, MouseAction,
    OverlayColor, ProfileSpan, ScrollMetrics, Slide, TerminalEvent, TerminalFrame, TerminalGrid,
    TerminalHost, TerminalLayout, TerminalMouse, TerminalProfiler, TerminalScrollbar,
    TerminalState, TerminalStyle,
};
use muxy_ui::theme::{ColorScheme, Metrics, Theme};
use muxy_ui::{Stack, Style};
use std::ops::Range;
use std::rc::Rc;
use std::time::Instant;

pub(super) type Demo = Buffer<Host>;

#[derive(Default)]
pub(super) struct Measurements {
    pub hits: usize,
    pub misses: usize,
}

thread_local! {
    pub(super) static COUNTS: std::cell::RefCell<Measurements> = std::cell::RefCell::default();
}

pub(super) struct Profile;

impl TerminalProfiler for Profile {
    type Span = ();
    fn span(_: ProfileSpan) {}
    fn count(metric: Counter, amount: usize) {
        COUNTS.with_borrow_mut(|counts| match metric {
            Counter::RowCacheHit => counts.hits += amount,
            Counter::RowCacheMiss => counts.misses += amount,
            _ => {}
        });
    }
    fn bypass_row_cache() -> bool {
        false
    }
}

pub(super) struct Host {
    state: TerminalState<Run>,
    focus: FocusHandle,
    theme: Rc<Theme>,
    scrollbar: TerminalScrollbar,
    pub style: TerminalStyle,
    pub layout: Option<TerminalLayout>,
    pub composition: Composition,
    pub slide: Slide,
    pub selecting: bool,
    pub covered: bool,
    pub cancelled: usize,
    pub events: Vec<TerminalMouse>,
    pub scroll: Vec<f64>,
    pub ends: usize,
    pub reclaim: bool,
}

impl Demo {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut style = TerminalStyle {
            font_size: px(14.0),
            font_families: vec![".SystemUIFontMonospaced".into()],
            ..TerminalStyle::default()
        };
        style.palette.selection_foreground = Some(OverlayColor::Rgb(0xff_ff_ff));
        style.palette.selection_background = Some(OverlayColor::Rgb(0x22_44_66));
        Self {
            rows: vec![vec![
                Run::new("界", 2),
                Run::new("e\u{301}", 1),
                " terminal".into(),
            ]],
            ghosts: Vec::new(),
            selected: Some((0, 0..3)),
            host: Host {
                state: TerminalState::new(cx),
                focus,
                theme: Rc::new(Theme::from_scheme(&ColorScheme::default())),
                scrollbar: TerminalScrollbar::new(cx.background_executor().now()),
                style,
                layout: None,
                composition: Composition::default(),
                slide: Slide::default(),
                selecting: false,
                covered: false,
                cancelled: 0,
                events: Vec::new(),
                scroll: Vec::new(),
                ends: 0,
                reclaim: false,
            },
        }
    }
}

impl ImeHost for Demo {
    fn ime_text(&self) -> &str {
        &self.host.composition.text
    }
    fn ime_selection(&self) -> Option<Range<usize>> {
        Some(self.host.composition.selection.clone())
    }
    fn ime_cursor(&self) -> Option<Cell> {
        Some(Cell { column: 3, row: 0 })
    }
}

impl TerminalHost for Demo {
    type Profiler = Profile;
    fn terminal_state(&self) -> &TerminalState<Run> {
        &self.host.state
    }
    fn background_alpha(&self) -> f32 {
        1.0
    }
    fn geometry(&self) -> Option<(Bounds<Pixels>, Size<Pixels>)> {
        self.host.layout.map(|l| (l.content, l.cell))
    }
    fn focus(&self) -> &FocusHandle {
        &self.host.focus
    }
    fn scrollbar(&self) -> &TerminalScrollbar {
        &self.host.scrollbar
    }
    fn scrollbar_mut(&mut self) -> &mut TerminalScrollbar {
        &mut self.host.scrollbar
    }
    fn before_pointer(&mut self, _: MouseAction, _: Point<Pixels>, _: &mut Context<Self>) {
        if std::mem::take(&mut self.host.reclaim) {
            self.host.slide = Slide::default();
        }
    }
    #[cfg(target_os = "macos")]
    fn native_position(
        &mut self,
        _: muxy_ui::native_scroll::ScrollPosition,
        _: &mut Context<Self>,
    ) {
    }
    fn terminal_style(&self) -> &TerminalStyle {
        &self.host.style
    }
    fn grid_limits(&self) -> GridLimits {
        GridLimits {
            max_cols: 80,
            max_rows: 3,
        }
    }
    fn input_state(&self) -> InputState {
        InputState {
            visible: !self.host.covered,
            selecting: self.host.selecting,
            held_left: false,
            accepts_drops: false,
            report_pixels: Some(CellSize {
                width: 20,
                height: 40,
            }),
        }
    }
    fn scroll_metrics(&self, _: u16) -> ScrollMetrics {
        ScrollMetrics {
            enabled: true,
            rows: 3,
            scrollable_rows: 27.0,
            requested_rows: self.host.scroll.last().copied().unwrap_or_default(),
            revision: 0,
        }
    }
    fn prepaint(&mut self, _: Instant, _: &Window, _: &mut Context<Self>) {}
    fn frame(&self, _: Size<Pixels>) -> Option<TerminalFrame<'_, Self>> {
        let mut frame = self.visible(0, 3, px(0.0));
        frame.slide = self.host.slide;
        Some(frame)
    }
    fn layout_changed(&mut self, layout: TerminalLayout, _: &mut Context<Self>) {
        self.host.layout = Some(layout);
    }
    fn images_idle(&mut self, _: &mut Context<Self>) {}
    fn event(&mut self, event: TerminalEvent<'_>, _: &mut Context<Self>) -> bool {
        match event {
            TerminalEvent::Mouse(ev) => {
                match ev.action {
                    MouseAction::Press {
                        button: MouseButton::Left,
                        ..
                    } => self.host.selecting = true,
                    MouseAction::Release {
                        button: MouseButton::Left,
                    } => self.host.selecting = false,
                    _ => {}
                }
                self.host.events.push(ev);
            }
            TerminalEvent::SelectionLost => {
                self.host.selecting = false;
                self.host.cancelled += 1;
            }
            TerminalEvent::Composition { text, selection } => {
                self.host.composition = Composition { text, selection }
            }
            TerminalEvent::Commit(text) => {
                self.rows[0].push(Run::new(&text, 1));
                self.host.composition = Composition::default();
                self.terminal_state().source_changed(self);
            }
            TerminalEvent::ScrollTo(offset) => self.host.scroll.push(offset),
            TerminalEvent::ScrollbarEnd => self.host.ends += 1,
            _ => {}
        }
        false
    }
}

impl Render for Demo {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = Style::new(self.host.theme.clone(), Metrics::of_window(window));
        let header = Stack::block(&style)
            .id("header")
            .height(px(24.))
            .stop_mouse_buttons();
        TerminalGrid::new(&style, "example", self, window, cx)
            .children([header])
            .finish()
            .fill()
    }
}
