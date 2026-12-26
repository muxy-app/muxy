use muxy_ui::controls::{self, WindowDragArea};
use muxy_ui::runtime::{
    AppContext, Context, FocusHandle, IntoElement, Point, Render, Window, WindowOptions,
    application, point, px,
};
use muxy_ui::theme::{ColorScheme, Metrics, Theme};
use muxy_ui::{Direction, Length, Paint, PanState, Radius, Space, Stack};
use std::cell::Cell;
use std::io::Write;
use std::rc::Rc;

gpui::actions!(gestures, [Zoom]);

#[derive(Default)]
struct Editor {
    pan: PanState,
    position: Cell<Point<f32>>,
    size: Cell<f32>,
    track: controls::SliderDrag,
}

struct Demo {
    focus: FocusHandle,
    editor: Rc<Editor>,
    theme: Rc<Theme>,
}

impl Render for Demo {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let style = &muxy_ui::Style::new(self.theme.clone(), Metrics::of_window(window));
        let editor = &self.editor;
        let start = editor.clone();
        let step = editor.clone();
        let slider = controls::slider(
            style,
            "radius",
            "Radius",
            editor.size.get(),
            (0.0, 1.0),
            move |grab, window, _| {
                start.size.set(start.track.start(grab));
                window.refresh();
            },
            move |value, window, _| {
                step.size.set(*value);
                window.refresh();
            },
        );
        let drag = editor.clone();
        let origin = editor.clone();
        let pan = editor.clone();
        let center = editor.position.get();
        let side = px(240.0);
        let radius = px(8.0 + 40.0 * editor.size.get());
        Stack::new(style)
            .id("editor")
            .fill()
            .background(Paint::Bg)
            .text_paint(Paint::Fg)
            .track_focus(&self.focus)
            .on_action(|_: &Zoom, window, _| window.zoom_window())
            .slider_drag(
                &editor.track,
                move |value, window, _| {
                    drag.size.set(*value);
                    window.refresh();
                },
                |(), _, _| {},
            )
            .direction(Direction::Column)
            .gap(Space::S4)
            .child(
                WindowDragArea::new(style, "title")
                    .on_drag(|_, window, _| window.start_window_move(), Zoom)
                    .width(Length::FULL)
                    .child("Drag the circle"),
            )
            .child(
                Stack::block(style)
                    .id("canvas")
                    .relative()
                    .size(side)
                    .clip(true)
                    .background(Paint::Surface)
                    .pan(
                        &editor.pan,
                        move |_| Some(origin.position.get()),
                        side,
                        move |position, window, _| {
                            pan.position.set(point(
                                position.x.clamp(0.0, 1.0),
                                position.y.clamp(0.0, 1.0),
                            ));
                            window.refresh();
                        },
                    )
                    .child(
                        Stack::block(style)
                            .absolute()
                            .left(side * center.x - radius)
                            .top(side * center.y - radius)
                            .size(radius * 2.0)
                            .radius(Radius::FULL)
                            .background(Paint::Accent),
                    ),
            )
            .child(slider)
    }
}

fn main() {
    application().run(|cx| {
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let open = cx.open_window(WindowOptions::default(), |window, cx| {
            cx.new(|cx| {
                let focus = cx.focus_handle();
                focus.focus(window, cx);
                Demo {
                    focus,
                    editor: Rc::new(Editor {
                        position: Cell::new(point(0.5, 0.5)),
                        size: Cell::new(0.5),
                        ..Editor::default()
                    }),
                    theme: Rc::new(Theme::from_scheme(&ColorScheme::default())),
                }
            })
        });
        cx.spawn(async move |cx| {
            if let Err(error) = open.await {
                let _ = writeln!(std::io::stderr(), "{error}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.activate(true);
    });
}
