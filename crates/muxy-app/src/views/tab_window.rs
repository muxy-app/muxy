use muxy_app_core::{Tab, TabWindowId};
use muxy_core::shortcuts::ShortcutId;
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{
    self, AnyElement, Color, Context, FluentBuilder, FocusHandle, FontWeight, IntoElement,
    MouseButton, Render, Role, SharedString, Subscription, WeakEntity, Window,
};
use muxy_ui::{
    Align, ClickInfo, Cursor, Direction, FontFamily, Justify, Length, Paint, Radius, Sides, Space,
    Stack, TextStyle,
};

use super::overlays::Overlay;
use super::{move_drag, overlays, splits, titlebar};
use crate::l10n::tr;
use crate::model::AppModel;
use crate::model::tab_windows::Surface;

pub(crate) struct TabWindowView {
    model: WeakEntity<AppModel>,
    id: TabWindowId,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl TabWindowView {
    pub(crate) fn new(
        model: WeakEntity<AppModel>,
        id: TabWindowId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        #[cfg(target_os = "macos")]
        if let Some(drag) = muxy_ui::window_drag::WindowDrag::new(window) {
            let _ = model.update(cx, |model, _| model.tab_windows.set_drag(id, drag));
        }
        let activation = cx.observe_window_activation(window, |view: &mut Self, window, cx| {
            let (id, active) = (view.id, window.is_window_active());
            let _ = view
                .model
                .update(cx, |model, cx| model.tab_window_activated(id, active, cx));
        });
        let bounds = cx.observe_window_bounds(window, |view: &mut Self, window, cx| {
            let id = view.id;
            let _ = view
                .model
                .update(cx, |model, cx| model.tab_window_moved(id, window, cx));
        });
        let appearance = cx.observe_window_appearance(window, |_, _, cx| cx.notify());
        cx.on_release(|view: &mut Self, cx| {
            let id = view.id;
            let _ = view
                .model
                .update(cx, |model, cx| model.tab_window_closed(id, cx));
        })
        .detach();
        Self {
            model,
            id,
            focus: cx.focus_handle(),
            _subscriptions: vec![activation, bounds, appearance],
        }
    }
}

impl Render for TabWindowView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let id = self.id;
        let focus = self.focus.clone();
        self.model
            .update(cx, |model, cx| {
                model.drawing(Surface::Tab(id), |model| {
                    model.render_tab_window(id, &focus, window, cx)
                })
            })
            .unwrap_or_else(|_| muxy_ui::empty())
    }
}

impl AppModel {
    fn render_tab_window(
        &mut self,
        id: TabWindowId,
        focus: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(tab) = self.window_tab(id).and_then(|tab| self.tab(tab)).cloned() else {
            return muxy_ui::empty();
        };
        self.metrics.apply_to_window(window);
        self.prepare_tab_window(id, &tab, window, cx);

        let menu = self.tab_windows.overlay == Surface::Tab(id)
            && matches!(self.overlay, Some(Overlay::Menu(_)));
        let bare = self.headers_on_top(&tab);
        let body = splits::tab_window_body(&tab, self, cx);
        let content = super::workspace::action_handlers(&self.style(), cx)
            .when_some(self.split_resize.cursor(window), Stack::window_cursor)
            .on_press_capture(cx.listener(move |model, _, _, _| {
                model.enter_surface(Surface::Tab(id));
            }))
            .capture_key_down(cx.listener(move |model, event, window, cx| {
                model.enter_surface(Surface::Tab(id));
                model.cancel_drag_on_escape(event, window, cx);
            }))
            .track_focus(focus)
            .relative()
            .direction(Direction::Column)
            .fill()
            .background(Paint::Bg)
            .text_paint(Paint::Fg)
            .text_style(TextStyle::default().family(FontFamily::Ui))
            .text_style(TextStyle::default().line_height(Length::relative(1.2)))
            .when(!bare, |content| {
                content.child(titlebar(id, &tab, self, window, cx)).child(
                    Stack::block(&self.style())
                        .height(Length::px(1.0))
                        .fixed()
                        .background(Paint::Border),
                )
            })
            .child(
                Stack::block(&self.style())
                    .test_selector(|| "tab-window-content".into())
                    .flexible()
                    .min_height(Length::ZERO)
                    .clip(true)
                    .child(body),
            )
            .child(move_drag::pane_input(self, cx))
            .children(
                bare.then(|| window_controls(id, self, window, cx))
                    .flatten(),
            )
            .children(move_drag::overlay(self, window, cx))
            .when(menu, |content| {
                content.child(titlebar::overlay(
                    &self.style(),
                    overlays::layer(self, window, cx),
                    window,
                ))
            });
        #[cfg(target_os = "linux")]
        let content = titlebar::frame::render(content, &self.style(), None, None, window);
        content.into_any_element()
    }

    fn prepare_tab_window(
        &mut self,
        id: TabWindowId,
        tab: &Tab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let here = window.window_handle().window_id();
        #[cfg(target_os = "linux")]
        self.tab_windows
            .set_controls(id, titlebar::linux::controls_width(window, self.metrics));
        self.validate_layout_drag(cx);
        self.settle_move(cx);
        self.layout_drag.geometry.clear(here);
        self.move_drag.zones.note_window(window);
        #[cfg(target_os = "macos")]
        window.set_traffic_light_position(titlebar::traffic_light_position(
            self.metrics,
            window.scale_factor(),
        ));
        let title = self.tab_window_title(tab.id, cx);
        if self.tab_windows.retitle(id, &title) {
            window.set_window_title(&title);
        }
        let descriptors = self.ensure_webview_panes(window, cx);
        let coverage = self.coverage();
        self.present_page_panes(&descriptors, coverage.hides_webviews(), false, window, cx);
        let requested = self.tab_windows.key_window() == Some(id)
            && self.overlay.is_none()
            && self.focus_owner.wants_active_pane();
        if requested {
            self.focus_owner.settle();
        }
        if (self.tab_windows.take_focus(id) || requested) && self.overlay.is_none() {
            self.focus_active(window, cx);
        }
    }
}

fn titlebar(
    id: TabWindowId,
    tab: &Tab,
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let m = model.metrics;
    let leading = if cfg!(target_os = "macos") {
        m.traffic_light_width()
    } else {
        m.spacing5()
    };
    let weak = cx.weak_entity();
    let drag = titlebar::background_with(
        &model.style(),
        "tab-window-titlebar",
        move |_, window, cx| {
            let _ = weak.update(cx, |model, _| model.begin_tab_window_move(id, window));
        },
    )
    .flexible()
    .min_width(Length::ZERO)
    .height(Length::FULL)
    .align(Align::Center)
    .padding_on(Sides::LEFT, Space::px(f32::from(leading)))
    .child(title(tab, model, cx));
    let bar = Stack::new(&model.style())
        .align(Align::Center)
        .test_selector(|| "tab-window-titlebar".into())
        .fixed()
        .height(m.title_bar_height())
        .child(drag)
        .child(
            Stack::new(&model.style())
                .align(Align::Center)
                .fixed()
                .gap(Space::S2)
                .padding_on(Sides::HORIZONTAL, Space::S3)
                .child(button(
                    "tab-window-return",
                    Icon::Window,
                    &tr!("Move to Main Window"),
                    Some(ShortcutId::MoveTabToMainWindow),
                    model,
                    cx.listener(move |model, _, _, cx| model.return_tab_window(id, None, cx)),
                )),
        );
    #[cfg(target_os = "linux")]
    if let Some(controls) = titlebar::linux::controls(
        window,
        &model.style(),
        cx.listener(move |model, _, _, cx| model.close_tab_window(id, cx)),
    ) {
        return bar
            .child(
                controls
                    .border_width(Sides::LEFT, muxy_ui::BorderWidth::Hairline)
                    .border_paint(Paint::Border),
            )
            .into_any_element();
    }
    #[cfg(not(target_os = "linux"))]
    let _ = window;
    bar.into_any_element()
}

fn window_controls(
    id: TabWindowId,
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> Option<AnyElement> {
    #[cfg(target_os = "linux")]
    {
        let controls = titlebar::linux::controls(
            window,
            &model.style(),
            cx.listener(move |model, _, _, cx| model.close_tab_window(id, cx)),
        )?;
        Some(
            Stack::new(&model.style())
                .align(Align::Center)
                .absolute()
                .top(Length::ZERO)
                .right(Length::ZERO)
                .height(model.metrics.title_bar_height())
                .child(controls)
                .into_any_element(),
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (id, model, window, cx);
        None
    }
}

pub(crate) fn title(tab: &Tab, model: &AppModel, cx: &Context<AppModel>) -> AnyElement {
    let project = model
        .tab_project(tab.id)
        .map_or_default(|project| project.name.clone());
    let title = SharedString::from(model.webview_title(tab, cx).to_owned());
    let color = tab
        .color
        .as_ref()
        .and_then(|color| muxy_ui::theme::parse_hex(color.as_str()))
        .map(Color::from);
    Stack::new(&model.style())
        .align(Align::Center)
        .gap(Space::S3)
        .min_width(Length::ZERO)
        .when_some(color, |row, color| {
            row.child(
                Stack::block(&model.style())
                    .size(Length::scaled(8.0))
                    .fixed()
                    .radius(Radius::FULL)
                    .background(color),
            )
        })
        .child(
            Stack::block(&model.style())
                .test_selector(|| "tab-window-title".into())
                .truncate()
                .text_style(TextStyle::default().weight(FontWeight::SEMIBOLD))
                .text_style(TextStyle::BODY)
                .child(title),
        )
        .child(
            Stack::block(&model.style())
                .test_selector(|| "tab-window-project".into())
                .fixed()
                .text_style(TextStyle::FOOTNOTE)
                .text_paint(Paint::FgMuted)
                .child(project),
        )
        .into_any_element()
}

pub(crate) fn button(
    id: &'static str,
    icon: Icon,
    label: &SharedString,
    shortcut: Option<ShortcutId>,
    model: &AppModel,
    on_click: impl Fn(&ClickInfo, &mut Window, &mut runtime::App) + 'static,
) -> AnyElement {
    let m = model.metrics;
    let hover = model.theme.fg.opacity(0.08);
    Stack::new(&model.style())
        .align(Align::Center)
        .id(id)
        .test_selector(move || id.into())
        .role(Role::Button)
        .label(label.clone())
        .justify(Justify::Center)
        .size(m.control_medium())
        .radius(Radius::MD)
        .cursor(Cursor::PointingHand)
        .hover(move |style| style.background(hover))
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(on_click)
        .child(muxy_ui::components::IconGlyph::new(
            icon,
            m.icon_md(),
            model.theme.fg_muted,
        ))
        .tooltip(shortcut.map_or_else(|| label.clone(), |id| model.tooltip(label.clone(), id)))
        .into_any_element()
}
