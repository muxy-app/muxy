use muxy_ui::components::IconGlyph;
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{
    self, AnyElement, Context, FluentBuilder, IntoElement, Role, SharedString, Window,
};
use muxy_ui::{
    Align, BorderWidth, ClickInfo, Cursor, Direction, Identified, Justify, Length, LiveRegion,
    Paint, Radius, Sides, Space, Spacer, Stack, TextStyle, accessibility, controls, navigation,
};

use super::{Category, SettingsEvent, SettingsView};
use crate::l10n::{tr, tr_key, translate};

impl Category {
    fn sections(self) -> &'static [&'static str] {
        match self {
            Self::Keyboard => &[tr_key!("Shortcuts")],
            Self::LocalServer => &[],
            _ => super::fields::sections(self),
        }
    }
}

impl SettingsView {
    pub(crate) fn select_category(
        &mut self,
        category: Category,
        section: Option<&'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.finish_slider(cx);
        self.recording = None;
        self.cancel_quick_recording(cx);
        if section.is_none()
            && self.category == category
            && self.query.is_empty()
            && !self.expanded.remove(&category)
        {
            self.expanded.insert(category);
        }
        self.category = category;
        self.section = section;
        self.query.clear();
        self.results.reset();
        self.search.update(cx, |search, cx| search.set_text("", cx));
        self.focus.focus(window, cx);
        if category == Category::LocalServer {
            cx.emit(SettingsEvent::ReadServer);
        }
        if category == Category::Extensions {
            cx.emit(SettingsEvent::CheckExtensionUpdates);
        }
        cx.notify();
    }

    fn disclosure(&self, category: Category, cx: &mut Context<Self>) -> AnyElement {
        navigation::disclosure(
            &self.layout_style(),
            SharedString::from(format!("settings-disclosure-{}", category.label())),
            self.expanded.contains(&category),
            cx.listener(move |view, _, _, cx| view.toggle_sections(category, cx)),
        )
        .test_selector(move || format!("settings-disclosure-{}", category.label()))
        .into_any_element()
    }

    fn toggle_sections(&mut self, category: Category, cx: &mut Context<Self>) {
        if !self.expanded.remove(&category) {
            self.expanded.insert(category);
        }
        cx.notify();
    }

    fn categories(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut categories = Stack::new(&self.layout_style())
            .id("settings-category-tabs")
            .role(Role::TabList)
            .label(tr!("Settings"))
            .gap(Space::S1)
            .map(|nav| {
                if self.compact {
                    nav.wrap(true)
                } else {
                    nav.direction(Direction::Column)
                }
            });
        for category in Category::ALL {
            let selected = self.query.is_empty() && self.category == category;
            let expanded = self.expanded.contains(&category);
            categories = categories.child(
                navigation::item(
                    &self.layout_style(),
                    SharedString::from(format!("settings-category-{}", category.label())),
                    translate(category.label()),
                    selected,
                    cx.listener(move |view, _, window, cx| {
                        view.select_category(category, None, window, cx);
                    }),
                )
                .test_selector(move || format!("settings-category-{}", category.label()))
                .when(category == Category::General, |row| {
                    row.track_focus(&self.navbar_focus)
                })
                .child(self.disclosure(category, cx))
                .child(translate(category.label())),
            );
            if !self.compact && !category.sections().is_empty() {
                let view = cx.weak_entity();
                categories = categories.child(
                    accessibility::action(
                        &self.layout_style(),
                        format!("settings-disclosure-{}", category.label()),
                        tr!("Sections of %@", &translate(category.label())),
                        move |_, _, cx| {
                            let _ = view.update(cx, |view, cx| view.toggle_sections(category, cx));
                        },
                    )
                    .expanded(expanded),
                );
            }
            if expanded && !self.compact {
                for &section in category.sections() {
                    if category == Category::Terminal
                        && section == tr_key!("Migration")
                        && self.snapshot.terminal.diagnostics.is_empty()
                    {
                        continue;
                    }
                    categories = categories.child(
                        navigation::subitem(
                            &self.layout_style(),
                            SharedString::from(format!(
                                "settings-subcategory-{}-{section}",
                                category.label()
                            )),
                            translate(section),
                            selected && self.section == Some(section),
                            cx.listener(move |view, _, window, cx| {
                                view.select_category(category, Some(section), window, cx);
                            }),
                        )
                        .test_selector(move || format!("settings-subcategory-{section}"))
                        .child(translate(section)),
                    );
                }
            }
        }
        categories.into_any_element()
    }

    fn header_background(&self, id: &'static str) -> Stack<Identified> {
        let focus = self.focus.clone();
        Stack::block(&self.layout_style()).id(id).on_press(
            runtime::MouseButton::Left,
            move |_, window, cx| {
                focus.focus(window, cx);
            },
        )
    }

    pub(super) fn navigation(&self, cx: &mut Context<Self>) -> AnyElement {
        Stack::new(&self.layout_style())
            .direction(Direction::Column)
            .test_selector(|| "settings-navigation".into())
            .fixed()
            .map(|nav| {
                if self.compact {
                    nav.width(Length::FULL)
                        .border_width(Sides::BOTTOM, BorderWidth::Hairline)
                } else {
                    nav.width(Length::scaled(248.0))
                        .height(Length::FULL)
                        .border_width(Sides::RIGHT, BorderWidth::Hairline)
                }
            })
            .background(Paint::Sunken)
            .border_paint(Paint::Border)
            .child(
                self.header_background("settings-sidebar-titlebar")
                    .height(Space::S6)
                    .fixed(),
            )
            .child(
                Stack::new(&self.layout_style())
                    .direction(Direction::Column)
                    .min_height(Length::ZERO)
                    .flexible()
                    .padding_on(Sides::HORIZONTAL, Space::S6)
                    .gap(Space::S6)
                    .child(
                        Stack::new(&self.layout_style())
                            .fixed()
                            .height(Length::CONTROL_LARGE)
                            .align(Align::Center)
                            .child(controls::search(
                                &self.layout_style(),
                                "settings-search",
                                &self.search,
                            )),
                    )
                    .child(
                        muxy_ui::Scroll::new(&self.layout_style(), "settings-categories")
                            .block()
                            .min_height(Length::ZERO)
                            .child(self.categories(cx)),
                    )
                    .when(!self.compact, |nav| {
                        nav.child(Spacer::new(&self.layout_style()))
                    })
                    .when(!self.compact, |nav| {
                        nav.child(
                            Stack::block(&self.layout_style())
                                .border_width(Sides::TOP, BorderWidth::Hairline)
                                .border_paint(Paint::Border)
                                .padding_on(Sides::VERTICAL, Space::scaled(14.0))
                                .padding_on(Sides::HORIZONTAL, Space::S4)
                                .text_style(TextStyle::FOOTNOTE)
                                .text_paint(Paint::FgMuted)
                                .child(tr!(
                                    "%@  Focus navbar",
                                    self.snapshot
                                        .settings
                                        .keymap
                                        .binding("settings.focus_navbar")
                                        .map_or(String::new(), ToString::to_string)
                                )),
                        )
                    })
                    .when(self.compact, |nav| nav.padding_on(Sides::BOTTOM, Space::S6)),
            )
            .into_any_element()
    }

    fn header(&self, cx: &mut Context<Self>) -> AnyElement {
        let tour = self.header_button(
            "settings-welcome-tour",
            &tr!("Welcome Tour"),
            cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::ShowWelcomeTour)),
        );
        let agent = self.header_button(
            "settings-ask-agent",
            &tr!("Ask Agent…"),
            cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::AskAgent)),
        );
        if !self.results.editable {
            return Stack::new(&self.layout_style())
                .align(Align::Center)
                .height(Length::scaled(56.0))
                .fixed()
                .justify(Justify::End)
                .gap(Space::S4)
                .child(agent)
                .child(tour)
                .into_any_element();
        }
        let file = self.configuration_file();
        self.header_background("settings-content-titlebar")
            .flex_layout(Direction::Row)
            .height(Length::scaled(56.0))
            .fixed()
            .align(Align::Center)
            .justify(Justify::SpaceBetween)
            .gap(Space::S6)
            .child(
                Stack::block(&self.layout_style())
                    .radius(Radius::SM)
                    .padding_on(Sides::HORIZONTAL, Space::scaled(7.0))
                    .padding_on(Sides::VERTICAL, Space::S2)
                    .text_style(TextStyle::HEADLINE)
                    .text_paint(Paint::Accent)
                    .background(Paint::AccentSoft)
                    .child(if self.category == Category::LocalServer {
                        tr!("Local Server")
                    } else {
                        tr!("User")
                    }),
            )
            .child(
                Stack::new(&self.layout_style())
                    .align(Align::Center)
                    .fixed()
                    .gap(Space::S4)
                    .child(agent)
                    .child(tour)
                    .child(self.header_button(
                        "settings-open-configuration",
                        &tr!("Edit in %@", file),
                        cx.listener(move |_, _, _, cx| {
                            cx.emit(SettingsEvent::OpenConfiguration(file));
                        }),
                    )),
            )
            .into_any_element()
    }

    fn header_button(
        &self,
        id: &'static str,
        label: &str,
        on_click: impl Fn(&ClickInfo, &mut Window, &mut runtime::App) + 'static,
    ) -> Stack<Identified> {
        controls::Button::new(&self.layout_style(), id, label)
            .kind(controls::ButtonKind::Outlined)
            .size(controls::ControlSize::Small)
            .test_selector(move || id.into())
            .on_activate(on_click)
    }

    fn dismissible_error(
        &self,
        id: &'static str,
        error: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        Stack::new(&self.layout_style())
            .align(Align::Center)
            .test_selector(move || format!("settings-{id}-error"))
            .gap(Space::S4)
            .child(
                self.note(error, true)
                    .flexible()
                    .min_width(Length::ZERO)
                    .id(SharedString::from(format!("settings-{id}-error")))
                    .label(error.to_owned())
                    .live_region(LiveRegion::Assertive),
            )
            .child(
                Stack::new(&self.layout_style())
                    .align(Align::Center)
                    .id(SharedString::from(format!("settings-dismiss-{id}-error")))
                    .role(Role::Button)
                    .accessibility_id(format!("settings-dismiss-{id}-error"))
                    .label(tr!("Dismiss"))
                    .test_selector(move || format!("settings-dismiss-{id}-error"))
                    .fixed()
                    .justify(Justify::Center)
                    .size(self.metrics.control_small())
                    .radius(Radius::px(f32::from(self.metrics.radius_sm())))
                    .cursor(Cursor::PointingHand)
                    .hover(|button| button.background(Paint::Hover))
                    .focused(|button| button.background(Paint::Hover))
                    .tooltip(tr!("Dismiss"))
                    .on_activate(cx.listener(move |view, _, _, cx| {
                        view.dismiss_error(id, cx);
                    }))
                    .child(IconGlyph::new(
                        Icon::X,
                        self.metrics.icon_sm(),
                        self.theme.fg_muted,
                    )),
            )
            .into_any_element()
    }

    pub(super) fn content(&self, cx: &mut Context<Self>) -> AnyElement {
        let inset = if self.compact {
            self.layout_metrics.spacing8()
        } else {
            self.layout_metrics.spacing10()
        };
        for anchor in self.picker_anchors.values() {
            anchor.bounds.set(None);
        }
        if self.category == Category::Extensions
            && self.query.is_empty()
            && let Some(extensions) = &self.extensions
        {
            return Stack::block(&self.layout_style())
                .width(Length::FULL)
                .min_width(Length::ZERO)
                .min_height(Length::ZERO)
                .height(Length::FULL)
                .padding_on(Sides::HORIZONTAL, Space::px(f32::from(inset)))
                .when(cfg!(target_os = "linux"), |content| {
                    content.padding_on(Sides::TOP, Space::S10)
                })
                .child(extensions.clone())
                .into_any_element();
        }
        let view = cx.entity();
        Stack::new(&self.layout_style())
            .direction(Direction::Column)
            .relative()
            .width(Length::FULL)
            .min_width(Length::ZERO)
            .min_height(Length::ZERO)
            .height(Length::FULL)
            .padding_on(Sides::HORIZONTAL, Space::px(f32::from(inset)))
            .child(self.header(cx))
            .children(
                ["application", "configuration"]
                    .into_iter()
                    .filter_map(|id| {
                        self.errors
                            .get(id)
                            .map(|error| self.dismissible_error(id, error, cx))
                    }),
            )
            .child(
                Stack::block(&self.layout_style())
                    .id("settings-sections")
                    .test_selector(|| "settings-sections".into())
                    .flexible()
                    .min_width(Length::ZERO)
                    .min_height(Length::ZERO)
                    .clip(true)
                    .child(
                        muxy_ui::VirtualList::new(
                            &self.layout_style(),
                            &self.results.state,
                            move |index, _, cx| view.update(cx, |view, cx| view.result(index, cx)),
                        )
                        .fill(),
                    ),
            )
            .child(
                Stack::block(&self.layout_style())
                    .test_selector(|| "settings-scrollbar".into())
                    .absolute()
                    .right(Length::px(3.0))
                    .top(Length::scaled(76.0))
                    .bottom(Length::px(8.0))
                    .child(
                        self.results
                            .state
                            .scrollbar(&self.scrollbar, self.theme.fg_alpha(0.18)),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn layout_content(
        &mut self,
        size: runtime::Size<runtime::Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.compact = size.width < self.layout_metrics.scaled(660.0);
        self.refresh_results(size.height, cx);
        Stack::new(&self.layout_style())
            .test_selector(|| "settings-container".into())
            .fill()
            .when(self.compact, |row| row.direction(Direction::Column))
            .child(if self.compact {
                self.navigation(cx)
            } else {
                muxy_ui::CachedRegion::new(&self.layout_style(), self.navigation_view.clone())
                    .width(Length::scaled(248.0))
                    .height(Length::FULL)
                    .fixed()
                    .into_any_element()
            })
            .child(
                muxy_ui::CachedRegion::new(&self.layout_style(), self.content_view.clone())
                    .flexible()
                    .height(Length::FULL),
            )
            .into_any_element()
    }
}
