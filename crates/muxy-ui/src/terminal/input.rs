use crate::ScrollInfo;
use crate::runtime::{
    Context, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton, Pixels, Point, Window,
};
use std::ops::Range;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct TextPoint {
    pub row: isize,
    pub column: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Cell {
    pub row: u16,
    pub column: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MouseCell {
    pub cell: Cell,
    pub pixel: Option<[u32; 2]>,
    pub inside: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MouseAction {
    Press { button: MouseButton, clicks: usize },
    Motion { held: Option<MouseButton> },
    Release { button: MouseButton },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TerminalMouse {
    pub action: MouseAction,
    pub position: Point<Pixels>,
    pub modifiers: Modifiers,
    pub report: Option<MouseCell>,
    pub text: Option<TextPoint>,
    pub nearest: Option<TextPoint>,
    pub inside_content: bool,
}

#[allow(
    missing_debug_implementations,
    reason = "Keyboard events borrow a window"
)]
pub enum TerminalEvent<'a> {
    Intercept(&'a Keystroke, &'a mut Window),
    KeyDown(&'a KeyDownEvent, &'a mut Window),
    KeyUp(&'a KeyUpEvent, &'a mut Window),
    Composition {
        text: String,
        selection: Range<usize>,
    },
    Commit(String),
    Unmark,
    Focus,
    Mouse(TerminalMouse),
    SelectionLost,
    Scroll(ScrollInfo),
    ScrollbarStart,
    ScrollTo(f64),
    ScrollbarEnd,
    DroppedPaths(&'a [PathBuf]),
    LinkHover(Option<TextPoint>),
    LinkClick(TextPoint),
    RequestFrames {
        image: u32,
        keys: Vec<u64>,
    },
}

pub trait ImeHost {
    fn ime_text(&self) -> &str;
    fn ime_selection(&self) -> Option<Range<usize>>;
    fn ime_cursor(&self) -> Option<Cell>;
}

use super::{ScrollbarHost, TerminalHost};
pub trait PointerHost: TerminalHost {
    fn map_pointer(
        &self,
        action: MouseAction,
        position: Point<Pixels>,
        modifiers: Modifiers,
    ) -> TerminalMouse {
        let mut event = TerminalMouse {
            action,
            position,
            modifiers,
            report: None,
            text: None,
            nearest: None,
            inside_content: false,
        };
        let Some((bounds, cell)) = self.geometry() else {
            return event;
        };
        let Some(frame) = self.frame(cell) else {
            return event;
        };
        let x = (position.x - bounds.origin.x) / cell.width;
        let y = (position.y - bounds.origin.y) / cell.height;
        event.inside_content = bounds.contains(&position);
        event.report = Some(report(
            x,
            y,
            frame.viewport,
            self.input_state().report_pixels,
            gpui::Bounds::new(
                bounds.origin,
                gpui::size(
                    cell.width * f32::from(frame.viewport.cols),
                    cell.height * f32::from(frame.viewport.rows),
                ),
            )
            .contains(&position),
        ));
        let y = (position.y
            - bounds.origin.y
            - frame.pixel_remainder
            - cell.height * frame.slide.offset)
            / cell.height;
        if frame.slide.offset > 0.0 && y < 0.0 && position.y >= bounds.origin.y {
            return event;
        }
        let last = frame.viewport.rows.saturating_sub(1)
            + u16::from(frame.pixel_remainder < gpui::px(0.0));
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let visible = y.floor().clamp(0.0, f32::from(last)) as usize;
        let index = frame
            .first_row
            .saturating_add(visible)
            .min(frame.content_rows.saturating_sub(1).max(frame.history_rows));
        if let (Ok(index), Ok(history)) =
            (isize::try_from(index), isize::try_from(frame.history_rows))
        {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let point = |column: f32| TextPoint {
                row: index - history,
                column: column.clamp(0.0, f32::from(frame.grid.cols)) as u16,
            };
            event.text = Some(point(x.floor()));
            event.nearest = Some(point(x.round()));
        }
        event
    }

    fn pointer_at(&self, position: Point<Pixels>) -> TerminalMouse {
        self.map_pointer(
            MouseAction::Motion { held: None },
            position,
            Modifiers::default(),
        )
    }

    fn hover_link(&mut self, position: Point<Pixels>, command: bool, cx: &mut Context<Self>) {
        let at = command
            .then(|| self.pointer_at(position))
            .filter(|ev| ev.inside_content && self.input_state().visible)
            .and_then(|ev| ev.text);
        self.event(TerminalEvent::LinkHover(at), cx);
    }

    fn dispatch_pointer(&mut self, ev: TerminalMouse, cx: &mut Context<Self>) {
        let state = self.input_state();
        match ev.action {
            MouseAction::Press {
                button: MouseButton::Left,
                ..
            } => {
                if self.press_scrollbar(ev.position, cx) {
                    if state.selecting {
                        self.event(TerminalEvent::SelectionLost, cx);
                    }
                    cx.stop_propagation();
                    return;
                }
                if ev.modifiers.secondary(cx) {
                    let at = ev.text.filter(|_| ev.inside_content && state.visible);
                    self.event(TerminalEvent::LinkHover(at), cx);
                    if let Some(at) = at
                        && self.event(TerminalEvent::LinkClick(at), cx)
                    {
                        cx.stop_propagation();
                        return;
                    }
                }
            }
            MouseAction::Motion { held } => {
                if !state.visible {
                    if state.selecting {
                        self.event(TerminalEvent::SelectionLost, cx);
                    }
                    return;
                }
                if self.scrollbar_dragging() {
                    if held == Some(MouseButton::Left) {
                        self.drag_scrollbar(ev.position, cx);
                    } else {
                        self.release_scrollbar(cx);
                    }
                    return;
                }
                self.hover_scrollbar(ev.position, cx);
                let at = ev
                    .text
                    .filter(|_| ev.inside_content && held.is_none() && ev.modifiers.secondary(cx));
                self.event(TerminalEvent::LinkHover(at), cx);
            }
            MouseAction::Release {
                button: MouseButton::Left,
            } if !state.held_left => {
                if self.release_scrollbar(cx) {
                    return;
                }
                self.dispatch_pointer(
                    TerminalMouse {
                        action: MouseAction::Motion {
                            held: Some(MouseButton::Left),
                        },
                        ..ev
                    },
                    cx,
                );
            }
            _ => {}
        }
        self.event(TerminalEvent::Mouse(ev), cx);
    }

    #[cfg(feature = "test-support")]
    fn mouse_down(
        &mut self,
        ev: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let action = MouseAction::Press {
            button: ev.button,
            clicks: ev.click_count,
        };
        if matches!(ev.button, MouseButton::Navigate(_)) {
            return;
        }
        self.focus().focus(window, cx);
        self.event(TerminalEvent::Focus, cx);
        self.before_pointer(action, ev.position, cx);
        self.dispatch_pointer(self.map_pointer(action, ev.position, ev.modifiers), cx);
    }
    #[cfg(feature = "test-support")]
    fn mouse_move(&mut self, ev: &gpui::MouseMoveEvent, cx: &mut Context<Self>) {
        let action = MouseAction::Motion {
            held: ev.pressed_button,
        };
        self.before_pointer(action, ev.position, cx);
        self.dispatch_pointer(self.map_pointer(action, ev.position, ev.modifiers), cx);
    }
    #[cfg(feature = "test-support")]
    fn mouse_up(&mut self, ev: &gpui::MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let action = MouseAction::Release { button: ev.button };
        self.before_pointer(action, ev.position, cx);
        self.dispatch_pointer(self.map_pointer(action, ev.position, ev.modifiers), cx);
    }
    #[cfg(feature = "test-support")]
    fn mouse_wheel(&mut self, ev: &gpui::ScrollEvent, cx: &mut Context<Self>) {
        self.event(
            TerminalEvent::Scroll(ScrollInfo {
                position: ev.position,
                delta: ev.delta,
                modifiers: ev.modifiers,
                phase: ev.touch_phase,
                source: ev.source,
            }),
            cx,
        );
    }
}
impl<H: TerminalHost> PointerHost for H {}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn report(
    columns: f32,
    rows: f32,
    size: super::GridSize,
    physical: Option<super::CellSize>,
    inside: bool,
) -> MouseCell {
    let pixel = physical.map(|physical| {
        let axis = |cells: f32, count: u16, cell: u16| {
            let end = f32::from(count.max(1)) * f32::from(cell) - 1.0;
            (cells * f32::from(cell)).floor().clamp(0.0, end.max(0.0)) as u32
        };
        [
            axis(columns, size.cols, physical.width),
            axis(rows, size.rows, physical.height),
        ]
    });
    MouseCell {
        cell: Cell {
            column: columns
                .floor()
                .clamp(0.0, f32::from(size.cols.saturating_sub(1))) as u16,
            row: rows
                .floor()
                .clamp(0.0, f32::from(size.rows.saturating_sub(1))) as u16,
        },
        pixel,
        inside,
    }
}
