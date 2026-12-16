use muxy_app_core::PaneId;
use muxy_desktop_core::boot::Work;
use muxy_protocol::{Modifiers, MouseAction, MouseButton, MouseEvent, ScrollDirection};
use rune::{El, Mods, Phase, PointerButton, Tx};

use super::{Effects, Msg, S, Win, effects, input, messages::SessionCmd};
use crate::desktop::Desktop;

#[derive(Default)]
pub(super) struct Swipe {
    last: f64,
    dx: f32,
    travel_y: f32,
    fired: bool,
}

impl Swipe {
    fn feed(&mut self, p: &rune::WheelEvent) -> Option<bool> {
        let now = p.time.unwrap_or_default();
        if !p.momentum && (p.phase == rune::GesturePhase::Began || now - self.last > 0.3) {
            *self = Self::default();
        }
        self.last = now;
        self.dx += p.dx;
        self.travel_y += p.dy.abs();
        if self.fired || self.dx.abs() < 90.0 || self.dx.abs() < self.travel_y * 2.0 {
            return None;
        }
        self.fired = true;
        Some(self.dx < 0.0)
    }
}

#[derive(Default)]
pub(super) struct Mouse {
    hover: Option<[f32; 2]>,
    drag: Option<(MouseButton, bool)>,
    last: Option<MouseEvent>,
    wheel: f32,
}

impl Mouse {
    pub(super) fn release(&mut self) -> Option<MouseEvent> {
        let mouse = std::mem::take(self);
        Some(MouseEvent {
            action: MouseAction::Release,
            button: Some(mouse.drag.filter(|(_, sent)| *sent)?.0),
            scroll: None,
            ..mouse.last?
        })
    }

    pub(super) fn modes_changed(&mut self, tracking: bool) {
        self.wheel = 0.0;
        if self.drag.is_none() || !tracking && self.drag.is_some_and(|(_, sent)| sent) {
            *self = Self::default();
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Gesture {
    pub clicks: u32,
    pub slide: f32,
    pub cancelled: bool,
    pub window: [f32; 2],
}

#[derive(Clone, Copy)]
pub(crate) enum Pointer {
    Hover(f32),
    Modifier(f32),
    Drag(Phase, MouseButton, Gesture),
    Leave,
    Wheel(f32, bool, rune::GesturePhase),
}

fn swipe(d: &mut Desktop, p: &rune::WheelEvent, tx: &mut Tx) -> bool {
    if d.model.terminal.options.swipe_switches_tabs
        && p.ticks.is_none()
        && p.ticks_x.is_none()
        && p.unrouted_dy.is_none()
    {
        let tracker = &mut d.model.windows.entry(Win::Main).or_default().swipe;
        if let Some(next) = tracker.feed(p) {
            effects::dispatch(d, Msg::Tab(Win::Main, super::tabs::TabCmd::Cycle(next)), tx);
            return true;
        }
        if tracker.fired {
            return true;
        }
    }
    false
}

fn mouse_button(button: PointerButton) -> Option<MouseButton> {
    match button {
        PointerButton::Primary => Some(MouseButton::Left),
        PointerButton::Secondary => Some(MouseButton::Right),
        PointerButton::Middle => Some(MouseButton::Middle),
        _ => None,
    }
}

fn move_gesture(press: Mods) -> bool {
    press.logo || cfg!(target_os = "macos") && press.cmd
}

pub(crate) fn bind(host: El, win: Win, id: PaneId, [cw, ch]: [f32; 2]) -> El {
    let send = move |d: &mut Desktop, tx: &mut Tx, kind, x, y, mods| {
        let down = matches!(kind, Pointer::Drag(Phase::Down, ..));
        if down && !input::focus(d, id, tx) {
            return;
        }
        let Some(f) = d.model.frame(id) else { return };
        let point = [x, y, (x - f.x) / cw, (y - f.y) / ch];
        let cmd = SessionCmd::Mouse(id, kind, point, mods);
        if !effects::dispatch(d, Msg::Session(win, cmd), tx) && !down {
            tx.live_only();
        }
    };
    let shift = move |d: &Desktop| {
        d.paint
            .get(&(win, id))
            .map_or(0.0, crate::terminal::PanePaint::shift)
    };
    let host = host.on_physical_input(move |d: &mut Desktop, event, tx| {
        if let rune::PhysicalInput::Modifiers(mods) = event {
            send(d, tx, Pointer::Modifier(shift(d)), 0.0, 0.0, *mods);
            return true;
        }
        false
    });
    host.pointer_buttons([PointerButton::Secondary, PointerButton::Middle])
        .on_hover_change(move |d, hover, tx| {
            if !hover {
                send(d, tx, Pointer::Leave, 0.0, 0.0, tx.mods());
            }
        })
        .on_pointer_move_local(move |d, p, tx| {
            if p.pressing {
                tx.live_only();
            } else {
                send(d, tx, Pointer::Hover(shift(d)), p.x, p.y, tx.mods());
            }
        })
        .on_drag(move |d, p, tx| {
            let Some(button) = mouse_button(tx.button()) else {
                return;
            };
            let moving = button == MouseButton::Left && move_gesture(p.press_mods());
            if moving
                && (crate::view::move_drag::track(d, super::moves::Moving::Pane(id), p, tx)
                    || p.phase != Phase::Up)
            {
                return;
            }
            let mods = if p.phase == Phase::Down {
                p.press_mods()
            } else {
                tx.mods()
            };
            let gesture = Gesture {
                clicks: p.clicks,
                slide: shift(d),
                cancelled: p.cancelled(),
                window: p.window_point(),
            };
            if moving {
                send(
                    d,
                    tx,
                    Pointer::Drag(Phase::Down, button, gesture),
                    p.start_x,
                    p.start_y,
                    p.press_mods(),
                );
            }
            send(
                d,
                tx,
                Pointer::Drag(p.phase, button, gesture),
                p.x,
                p.y,
                mods,
            );
        })
        .on_wheel(move |d: &mut Desktop, p, tx| {
            if win == Win::Main && swipe(d, &p, tx) {
                return true;
            }
            let options = &d.model.terminal.options;
            let pixels = p.unrouted_dy.unwrap_or(p.dy);
            let delta = p.ticks.map_or(pixels / ch * options.scroll_precision, |n| {
                n * options.scroll_discrete
            });
            let discrete = p.ticks.is_some() && !p.precise && !p.momentum;
            send(
                d,
                tx,
                Pointer::Wheel(delta, discrete, p.phase),
                p.x,
                p.y,
                p.mods,
            );
            true
        })
}

impl S {
    pub(crate) fn terminal_menu(&mut self, id: PaneId, at: rune::PointerPress, row: Option<isize>) {
        if let Some(win) = super::pane_runtime::host(&self.state, id)
            && let Some(ui) = self.windows.get_mut(&win)
        {
            ui.pane_context = Some((id, row));
            ui.pane_menu.open(Some(at));
        }
    }

    pub(super) fn mouse(
        &mut self,
        id: PaneId,
        kind: Pointer,
        [px, py, x, y]: [f32; 4],
        mods: Mods,
        out: &mut Effects,
    ) {
        if let Pointer::Modifier(slide) = kind {
            if let Some(at) = self.pane_runtime.get(&id).and_then(|p| p.mouse.hover) {
                self.link(id, Some(at), slide, mods, None, out);
            }
            return;
        }
        if !matches!(kind, Pointer::Leave) {
            self.reclaim_size(id, out);
        }
        let bar =
            !matches!(kind, Pointer::Wheel(..)) && self.scrollbar_input(id, kind, [px, py], out);
        let (position, slide, click) = match kind {
            Pointer::Hover(shift) if !bar => (Some([x, y]), shift, None),
            Pointer::Drag(Phase::Down, MouseButton::Left, g) if !bar => {
                (Some([x, y]), g.slide, Some(g.window))
            }
            _ => (None, 0.0, None),
        };
        if !matches!(kind, Pointer::Drag(Phase::Up, ..))
            && let Some(p) = self.pane_runtime.get_mut(&id)
        {
            p.mouse.hover = position;
            if (position.is_some() || p.link.is_some())
                && self.link(id, position, slide, mods, click, out)
            {
                return;
            }
        }
        if bar {
            return;
        }
        if let Pointer::Wheel(delta, discrete, phase) = kind
            && let Some(p) = self.pane_runtime.get_mut(&id)
            && p.scrollable()
            && (mods.shift || !p.reports_wheel(self.terminal.options.mouse_reporting))
        {
            p.mouse.wheel = 0.0;
            if !discrete && phase == rune::GesturePhase::Began {
                p.glide = None;
            }
            if delta != 0.0 {
                self.wheel(id, f64::from(delta), discrete, out);
            } else if phase == rune::GesturePhase::Ended && p.scroll.view.is_some() {
                p.reveal(id, out);
            }
            return;
        }
        if let Pointer::Drag(phase, button, gesture) = kind
            && let Some(p) = self.pane_runtime.get_mut(&id)
        {
            if phase == Phase::Down {
                let report = !mods.shift
                    && self.terminal.options.mouse_reporting
                    && p.live().is_some()
                    && p.modes.is_some_and(|m| m.mouse_tracking);
                p.mouse.drag = Some((button, report));
                if report && (p.selection.is_some() || p.drag.is_some()) {
                    p.clear_selection();
                    out.push(super::Effect::Rows(
                        id,
                        super::messages::Damage::Rows(Vec::new()),
                    ));
                }
            }
            if p.mouse.drag == Some((button, false)) {
                if phase == Phase::Up {
                    p.mouse.drag = None;
                }
                match button {
                    MouseButton::Left => self.select_pointer(id, phase, gesture, [x, y], mods, out),
                    MouseButton::Right if phase == Phase::Down => {
                        p.stop_drag();
                        let row = p.point_at([x, y], gesture.slide, false).map(|p| p.row);
                        let [x, y] = gesture.window;
                        self.terminal_menu(id, rune::PointerPress { x, y }, row);
                        out.push(super::Effect::RedrawShared);
                    }
                    MouseButton::Middle if cfg!(target_os = "linux") && phase == Phase::Down => {
                        if let Some((epoch, channel)) = p.live() {
                            out.push(super::Effect::PastePrimary(id, epoch, channel));
                        }
                    }
                    _ => {}
                }
                return;
            }
        }
        self.report_mouse(id, kind, [x, y], mods, out);
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn report_mouse(
        &mut self,
        id: PaneId,
        kind: Pointer,
        [x, y]: [f32; 2],
        mods: Mods,
        out: &mut Effects,
    ) {
        let Some(pane) = self.pane_runtime.get_mut(&id) else {
            return;
        };
        let Some(frame) = pane.viewport.filter(|_| pane.live().is_some()) else {
            return;
        };
        let flags = pane.modes.unwrap_or_default();
        let mouse = &mut pane.mouse;
        let enabled = self.terminal.options.mouse_reporting && !mods.shift;
        let report = enabled && flags.mouse_tracking;
        let (cols, rows) = (frame.size.cols, frame.size.rows);
        let mut count = 1;
        let mut scroll = None;
        let (action, button) = match kind {
            Pointer::Wheel(delta, ..) => {
                if delta * mouse.wheel < 0.0 {
                    mouse.wheel = 0.0;
                }
                let lines = (mouse.wheel + delta).clamp(-100.0, 100.0);
                mouse.wheel = lines.fract();
                count = lines.abs() as u8;
                if count == 0 {
                    return;
                }
                scroll = Some(if lines > 0.0 {
                    ScrollDirection::Up
                } else {
                    ScrollDirection::Down
                });
                (MouseAction::Scroll, None)
            }
            Pointer::Drag(Phase::Down, b, _) => (MouseAction::Press, Some(b)),
            Pointer::Drag(Phase::Up, b, _) if mouse.drag.take() == Some((b, true)) => {
                (MouseAction::Release, Some(b))
            }
            Pointer::Drag(Phase::Move, b, _) if report && mouse.drag == Some((b, true)) => {
                (MouseAction::Motion, Some(b))
            }
            Pointer::Hover(_)
                if report
                    && mouse.drag.is_none()
                    && (0.0..f32::from(cols)).contains(&x)
                    && (0.0..f32::from(rows)).contains(&y) =>
            {
                (MouseAction::Motion, None)
            }
            _ => return,
        };
        let axis = |pos: f32, n: u16, cell: u16| {
            let unit = f32::from(cell);
            (pos * unit).clamp(0.0, f32::from(n) * unit - 1.0) as u32
        };
        let event = MouseEvent {
            action,
            button,
            scroll,
            column: (x as u16).min(cols - 1),
            row: (y as u16).min(rows - 1),
            pixel: flags.mouse_pixels.then(|| {
                [
                    axis(x, cols, frame.cell.width),
                    axis(y, rows, frame.cell.height),
                ]
            }),
            modifiers: Modifiers {
                shift: mods.shift,
                alt: mods.alt,
                ctrl: mods.ctrl || !cfg!(target_os = "macos") && mods.cmd,
            },
        };
        if mouse.last.replace(event) != Some(event) || action != MouseAction::Motion {
            if matches!(action, MouseAction::Scroll | MouseAction::Press) {
                self.bottom(id, out);
            }
            for _ in 0..count {
                self.write(id, |c, _| Some(Work::Mouse(c, event)), out);
            }
        }
    }
}
