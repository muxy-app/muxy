use muxy_ui::runtime::{
    AppContext, Context, IntoElement, Render, Role, Window, WindowOptions, application,
};
use muxy_ui::theme::{ColorScheme, Metrics, Theme};
use muxy_ui::{Align, Cursor, Justify, Length, Paint, Radius, Stack, Style, TextStyle};
use std::io::Write;
use std::rc::Rc;

struct Counter {
    theme: Rc<Theme>,
    count: usize,
}

impl Render for Counter {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = Style::new(self.theme.clone(), Metrics::of_window(window));
        Stack::new(&style)
            .width(Length::FULL)
            .height(Length::FULL)
            .align(Align::Center)
            .justify(Justify::Center)
            .background(Paint::Bg)
            .text_style(TextStyle::HEADLINE)
            .text_paint(Paint::Fg)
            .child(
                Stack::new(&style)
                    .id("counter")
                    .role(Role::Button)
                    .label(format!("Increment counter, currently {}", self.count))
                    .width(Length::scaled(160.0))
                    .height(Length::scaled(44.0))
                    .align(Align::Center)
                    .justify(Justify::Center)
                    .radius(Radius::MD)
                    .background(Paint::Surface)
                    .hover(|button| button.background(Paint::AccentSoft))
                    .active(|button| button.opacity(0.7))
                    .cursor(Cursor::PointingHand)
                    .on_click(cx.listener(|counter, _, _, cx| {
                        counter.count += 1;
                        cx.notify();
                    }))
                    .child(format!("Count {}   +", self.count)),
            )
    }
}

fn main() {
    application().run(|cx| {
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let open = cx.open_window(WindowOptions::default(), |_, cx| {
            cx.new(|_| Counter {
                theme: Rc::new(Theme::from_scheme(&ColorScheme::default())),
                count: 0,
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
