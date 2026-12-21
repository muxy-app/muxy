use crate::l10n::{tr, tr_key, translate};
use crate::{
    model::{AppModel, project_icons},
    views::{
        form,
        overlays::{Mark, Overlay, OverlayView, clamp},
    },
};
use muxy_app_core::ProjectId;
use muxy_ui::popover::Popover;
use muxy_ui::runtime::{
    self, AnyElement, AppContext, Context, Entity, FluentBuilder, Focusable, IntoElement, Pixels,
    Point, Role, SharedString, Window, px, size,
};
use muxy_ui::{
    Align, Cursor, Justify, Length, LiveRegion, Paint, Radius, Space, Stack, accessibility,
    components::IconGlyph,
    icon::{Icon, Orbit},
    text_input::TextInput,
};

pub(crate) struct Icons {
    _events: runtime::Subscription,
    project: ProjectId,
    input: Entity<TextInput>,
    position: Point<Pixels>,
    matches: Vec<&'static Orbit>,
    error: Option<String>,
}

impl AppModel {
    pub(crate) fn open_project_icons(
        &mut self,
        project: ProjectId,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            TextInput::new(
                muxy_ui::controls::ControlSize::Small.input_style(&self.style()),
                cx,
            )
            .with_placeholder_key(tr_key!("Search icons…"))
            .with_accessibility_id("settings-field-project-symbol-search")
        });
        input.focus_handle(cx).focus(window, cx);
        let events = form::bind(
            &input,
            |model, cx| {
                if let Some(Overlay::ProjectIcons(picker)) = &model.overlay
                    && let Some(entry) = picker.matches.first()
                {
                    model.choose_project_icon(Some(entry.icon), cx);
                }
            },
            |model, input, cx| {
                if let Some(Overlay::ProjectIcons(picker)) = &mut model.overlay {
                    picker.matches = muxy_ui::icon::matching(input.read(cx).text());
                    picker.error = None;
                }
                cx.notify();
            },
            cx,
        );
        self.open_overlay(
            Overlay::ProjectIcons(Icons {
                _events: events,
                project,
                input,
                position,
                matches: muxy_ui::icon::matching(""),
                error: None,
            }),
            cx,
        );
        cx.notify();
    }

    fn choose_project_icon(&mut self, icon: Option<Icon>, cx: &mut Context<Self>) {
        let Some(Overlay::ProjectIcons(picker)) = &self.overlay else {
            return;
        };
        let project = picker.project;
        if self.edit_project(
            |state| state.set_project_icon(project, icon.map(project_icons::value)),
            cx,
        ) {
            self.dismiss_overlay(cx);
        } else if let Some(Overlay::ProjectIcons(picker)) = &mut self.overlay {
            picker.error.clone_from(&self.error);
        }
    }
}

impl OverlayView for Icons {
    fn render(
        &self,
        mark: Option<Mark>,
        model: &AppModel,
        window: &Window,
        cx: &mut Context<AppModel>,
    ) -> AnyElement {
        render(self, mark, model, window, cx)
    }

    fn marks_bounds(&self, _: &AppModel) -> bool {
        true
    }
}

fn render(
    picker: &Icons,
    mark: Option<Mark>,
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let m = model.metrics;
    let theme = &model.theme;
    let selected = model
        .state
        .project(picker.project)
        .and_then(|project| project.icon.as_deref());
    let width = m
        .scaled(300.0)
        .min((window.viewport_size().width - px(16.0)).max(px(0.0)));
    let height = m
        .scaled(376.0)
        .min((window.viewport_size().height - px(16.0)).max(px(0.0)));
    let origin = clamp(picker.position, size(width, height), window.viewport_size());
    Popover::new(&model.style())
        .surface()
        .id("project-symbol-picker")
        .role(Role::Dialog)
        .accessibility_id("project-symbol-picker")
        .label(tr!("Icon"))
        .test_selector(|| "project-symbol-picker".into())
        .absolute()
        .left(origin.x)
        .top(origin.y)
        .width(width)
        .height(height)
        .on_key_down(cx.listener(|model, event: &runtime::KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" {
                model.dismiss_overlay(cx);
            }
        }))
        .on_press(runtime::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .children(mark.map(|mark| mark.of(model)))
        .child(Popover::new(&model.style()).header().child(tr!("Icon")))
        .child(
            Popover::new(&model.style())
                .body()
                .flexible()
                .min_height(Length::ZERO)
                .child(
                    muxy_ui::controls::TextField::new(
                        &model.style(),
                        "project-symbol-search",
                        &picker.input,
                    )
                    .size(muxy_ui::controls::ControlSize::Small),
                )
                .child(symbols(picker, selected, model, cx))
                .children(picker.error.as_ref().map(|error| {
                    Stack::block(&model.style())
                        .id("project-symbol-error")
                        .text_paint(Paint::Danger)
                        .label(error.clone())
                        .live_region(LiveRegion::Assertive)
                        .child(error.clone())
                })),
        )
        .child(Popover::new(&model.style()).divider())
        .child(
            Popover::new(&model.style())
                .row("remove-project-icon", selected.is_some(), false)
                .role(Role::Button)
                .accessibility_id("remove-project-icon")
                .label(tr!("Remove Icon"))
                .disabled(selected.is_none())
                .test_selector(|| "remove-project-icon".into())
                .when(selected.is_some(), |button| {
                    button.on_activate(
                        cx.listener(|model, _, _, cx| model.choose_project_icon(None, cx)),
                    )
                })
                .child(IconGlyph::new(
                    Icon::XCircle,
                    m.font_caption(),
                    theme.fg_muted,
                ))
                .child(tr!("Remove Icon")),
        )
        .into_any_element()
}

fn symbols(
    picker: &Icons,
    selected: Option<&str>,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> muxy_ui::Scroll {
    let style = &model.style();
    muxy_ui::Scroll::new(style, "project-symbols-scroll")
        .block()
        .test_selector(|| "project-symbols-scroll".into())
        .flexible()
        .min_height(Length::ZERO)
        .child(
            Stack::new(style).wrap(true).gap(Space::S4).children(
                picker
                    .matches
                    .iter()
                    .copied()
                    .map(|entry| icon_button(entry, selected, model, cx)),
            ),
        )
        .when(picker.matches.is_empty(), |grid| {
            grid.child(
                Stack::block(style)
                    .text_paint(Paint::FgMuted)
                    .child(accessibility::label(
                        "project-symbols-empty",
                        tr!("No icons found"),
                    )),
            )
        })
}

fn icon_button(
    entry: &'static Orbit,
    selected: Option<&str>,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let m = model.metrics;
    let theme = &model.theme;
    let icon = entry.icon;
    let name = entry.name;
    let active = selected.and_then(project_icons::from_value) == Some(icon);
    let id = SharedString::from(format!("project-symbol-{name}"));
    Stack::new(&model.style())
        .align(Align::Center)
        .id(id.clone())
        .role(Role::Button)
        .accessibility_id(id)
        .label(translate(entry.title))
        .selected(active)
        .test_selector(move || format!("project-symbol-{name}"))
        .size(m.control_large())
        .fixed()
        .justify(Justify::Center)
        .radius(Radius::SM)
        .cursor(Cursor::PointingHand)
        .when(active, |button| button.background(Paint::AccentSoft))
        .hover(|style| style.background(Paint::Hover))
        .tooltip(translate(entry.title))
        .child(IconGlyph::new(
            icon,
            m.font_title_large(),
            if active { theme.accent } else { theme.fg },
        ))
        .on_activate(cx.listener(move |model, _, _, cx| {
            model.choose_project_icon(Some(icon), cx);
        }))
        .into_any_element()
}
