use muxy_ui::form::Form;
use muxy_ui::runtime::{
    AppContext, Context, Entity, FocusHandle, IntoElement, Render, Window, WindowOptions,
    application, px,
};
use muxy_ui::theme::{ColorScheme, Metrics, Theme};
use muxy_ui::{
    CachedRegion, Direction, KeystrokeRecorder, Length, Paint, Responsive, Space, Stack, Style,
    VirtualList, VirtualListState,
};
use std::io::Write;
use std::rc::Rc;
use std::time::Instant;

struct Timing(muxy_ui::RenderPhase, Instant);

impl Drop for Timing {
    fn drop(&mut self) {
        let _ = writeln!(
            std::io::stderr(),
            "{:?} took {:?}",
            self.0,
            self.1.elapsed()
        );
    }
}

struct Log {
    rows: VirtualListState,
    theme: Rc<Theme>,
}

impl Render for Log {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let style = Style::new(self.theme.clone(), Metrics::of_window(window));
        let row_style = style.clone();
        VirtualList::new(&style, &self.rows, move |index, _, _| {
            Stack::new(&row_style)
                .width(Length::FULL)
                .padding(Space::S4)
                .child(format!("Entry {}", index + 1))
                .into_any_element()
        })
        .fill()
    }
}

struct Browser {
    focus: FocusHandle,
    _recorder: KeystrokeRecorder,
    last_key: String,
    log: Entity<Log>,
}

impl Render for Browser {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = Style::new(self.log.read(cx).theme.clone(), Metrics::of_window(window));
        let log = self.log.clone();
        let key = self.last_key.clone();
        let content = style.clone();
        let browser = Stack::new(&style)
            .id("browser")
            .track_focus(&self.focus)
            .fill()
            .background(Paint::Bg)
            .text_paint(Paint::Fg)
            .child(
                Responsive::new(
                    &style,
                    move |size, _| {
                        let direction = if size.width < px(600.0) {
                            Direction::Column
                        } else {
                            Direction::Row
                        };
                        Stack::new(&content)
                            .fill()
                            .direction(direction)
                            .padding(Space::S5)
                            .child(Form::new(&content).section_heading("latest", &key))
                            .child(
                                CachedRegion::new(&content, log)
                                    .id("entries")
                                    .role(muxy_ui::runtime::Role::List)
                                    .label("Entries")
                                    .flexible(),
                            )
                            .into_any_element()
                    },
                    || {},
                )
                .id("log")
                .role(muxy_ui::runtime::Role::Group)
                .label("Key log"),
            );
        muxy_ui::profile(browser, |phase| Timing(phase, Instant::now()))
    }
}

fn main() {
    application().run(|cx| {
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let open = cx.open_window(WindowOptions::default(), |window, cx| {
            cx.new(|cx: &mut Context<Browser>| {
                let focus = cx.focus_handle();
                focus.focus(window, cx);
                let owner = cx.weak_entity();
                let recorder = KeystrokeRecorder::new(&focus, cx, move |key, cx| {
                    let _ = owner.update(cx, |browser, cx| {
                        browser.last_key.clone_from(&key.key);
                        cx.notify();
                    });
                });
                Browser {
                    focus,
                    _recorder: recorder,
                    last_key: "Press a key".into(),
                    log: cx.new(|_| Log {
                        rows: VirtualListState::new(1_000, px(120.0)),
                        theme: Rc::new(Theme::from_scheme(&ColorScheme::default())),
                    }),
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
