use muxy_ui::assets::Assets;
use muxy_ui::runtime::{
    AppContext, Context, IntoElement, Render, Window, WindowOptions, application,
};
use muxy_ui::theme::{ColorScheme, Metrics, Theme};
use muxy_ui::{Align, Justify, Paint, Stack, Style, TextStyle, shortcuts};
use std::io::Write;
use std::rc::Rc;

struct Example<F> {
    theme: Rc<Theme>,
    render: F,
}

impl<E: IntoElement, F: Fn(&Style) -> E + 'static> Render for Example<F> {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let style = Style::new(self.theme.clone(), Metrics::of_window(window));
        Stack::new(&style)
            .fill()
            .align(Align::Center)
            .justify(Justify::Center)
            .background(Paint::Bg)
            .text_style(TextStyle::BODY)
            .text_paint(Paint::Fg)
            .child((self.render)(&style))
    }
}

pub(super) fn run<E: IntoElement>(render: impl Fn(&Style) -> E + 'static) {
    application().with_assets(Assets::default()).run(move |cx| {
        shortcuts::register(shortcuts::defaults(), cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let open = cx.open_window(WindowOptions::default(), move |_, cx| {
            cx.new(|_| Example {
                theme: Rc::new(Theme::from_scheme(&ColorScheme::default())),
                render,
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
