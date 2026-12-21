use muxy_ui::assets::Assets;
use muxy_ui::controls::{Button, ButtonKind, IconButton};
use muxy_ui::icon::Icon;
use muxy_ui::popover::Popover;
use muxy_ui::runtime::{
    AppContext, Context, FocusHandle, IntoElement, Render, Window, WindowOptions, application,
};
use muxy_ui::shortcuts::KeyHint;
use muxy_ui::theme::{ColorScheme, Metrics, Theme};
use muxy_ui::{Align, Justify, Length, Paint, Stack, Style, shortcuts};
use std::io::Write;
use std::rc::Rc;

struct Preferences {
    theme: Rc<Theme>,
    focus: FocusHandle,
    enabled: bool,
}

impl Render for Preferences {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = &Style::new(self.theme.clone(), Metrics::of_window(window));
        let panel = Popover::new(style);
        let state = if self.enabled { "On" } else { "Off" };
        let toggle = Button::new(style, "toggle", "Toggle")
            .kind(ButtonKind::Primary)
            .on_activate(cx.listener(|view, _, _, cx| {
                view.enabled = !view.enabled;
                cx.notify();
            }));
        let close = IconButton::new(style, "close", "Close", Icon::X)
            .on_activate(|_, _, cx| cx.quit())
            .tooltip("Close");
        Stack::new(style)
            .fill()
            .background(Paint::Surface)
            .align(Align::Center)
            .justify(Justify::Center)
            .child(
                panel
                    .modal(
                        window.viewport_size(),
                        "preferences",
                        "Preferences",
                        Length::scaled(340.0),
                    )
                    .contain_focus(&self.focus)
                    .child(
                        panel
                            .header()
                            .justify(Justify::SpaceBetween)
                            .child("Preferences")
                            .child(close),
                    )
                    .child(panel.body().child(format!("Notifications  {state}")))
                    .child(
                        panel
                            .footer()
                            .child(KeyHint::new(style, "⇥", style.metrics.control_small()))
                            .child("Tab to move")
                            .child(toggle),
                    ),
            )
    }
}

fn main() {
    application().with_assets(Assets::default()).run(|cx| {
        shortcuts::register(shortcuts::defaults(), cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let open = cx.open_window(WindowOptions::default(), |window, cx| {
            cx.new(|cx| {
                let focus = cx.focus_handle();
                focus.focus(window, cx);
                Preferences {
                    theme: Rc::new(Theme::from_scheme(&ColorScheme::default())),
                    focus,
                    enabled: true,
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
