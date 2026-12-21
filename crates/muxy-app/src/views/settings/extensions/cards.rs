use muxy_app_core::extensions::{Extension, Marketplace};
use muxy_app_core::settings::ExtensionsLayout;
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{
    self, Context, FluentBuilder, FontWeight, IntoElement, Pixels, SharedString, px,
};
use muxy_ui::{
    Align, BorderWidth, Cursor, Direction, Identified, Justify, Length, LiveRegion, Paint, Radius,
    Sides, Space, Stack, TextStyle,
    components::IconGlyph,
    controls::{self, Choice},
};

use super::pictures::Art;
use super::{ExtensionsView, Loading, Tab};
use crate::extensions::{
    authoring::AgentTask,
    marketplace::{About, ExtensionDetails, Sort},
    pictures::Size,
};
use crate::l10n::{tr, tr_key, translate};
use crate::model::AppModel;

pub(super) const CATEGORIES: [(Option<&str>, &str); 6] = [
    (None, tr_key!("All")),
    (Some("productivity"), tr_key!("Productivity")),
    (Some("developer-tools"), tr_key!("Developer tools")),
    (Some("git"), tr_key!("Git")),
    (Some("ai"), tr_key!("AI")),
    (Some("localization"), tr_key!("Languages")),
];

const CARD_WIDTH: f32 = 220.0;
const MAX_COLUMNS: u16 = 4;

#[derive(Clone)]
enum Open {
    Installed(Box<ExtensionDetails>),
    Marketplace(Marketplace, String),
}

pub(super) struct Entry {
    pub(super) name: String,
    version: Option<String>,
    description: String,
    about: About,
    art: Art,
    pub(super) badges: Vec<(SharedString, bool)>,
    open: Open,
    installed: Option<(Extension, bool)>,
}

pub(super) fn columns(width: Pixels, card: Pixels, gap: Pixels) -> u16 {
    if width <= px(0.0) {
        return 2;
    }
    let fit = ((width + gap) / (card + gap)).floor();
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "Clamped to 1..=MAX_COLUMNS before the cast"
    )]
    let fit = fit.clamp(1.0, f32::from(MAX_COLUMNS)) as u16;
    fit
}

pub(super) fn compact(count: u64) -> String {
    #[allow(clippy::cast_precision_loss, reason = "One decimal place is shown")]
    let scaled = |unit: u64, suffix: &str| {
        let tenths = (count as f64 / unit as f64 * 10.0).round() / 10.0;
        if tenths < 10.0 && tenths.fract() != 0.0 {
            format!("{tenths:.1}{suffix}")
        } else {
            format!("{:.0}{suffix}", tenths.round())
        }
    };
    match count {
        0..1_000 => count.to_string(),
        1_000..999_500 => scaled(1_000, "K"),
        _ => scaled(1_000_000, "M"),
    }
}

pub(super) fn grouped(count: u64) -> String {
    let digits = count.to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

impl ExtensionsView {
    pub(super) fn layout(&self, cx: &runtime::App) -> ExtensionsLayout {
        self.model
            .upgrade()
            .map_or(ExtensionsLayout::List, |model| {
                let appearance = &model.read(cx).appearance;
                if self.tab == Tab::Installed {
                    appearance.extensions_installed_layout
                } else {
                    appearance.extensions_browse_layout
                }
            })
    }

    pub(super) fn set_layout(&mut self, layout: ExtensionsLayout, cx: &mut Context<Self>) {
        let tab = self.tab;
        let changed = self.model.update(cx, |model, _| {
            let current = if tab == Tab::Installed {
                &mut model.appearance.extensions_installed_layout
            } else {
                &mut model.appearance.extensions_browse_layout
            };
            let changed = *current != layout;
            *current = layout;
            changed
        });
        if changed.unwrap_or(false) {
            let model = self.model.clone();
            cx.defer(move |cx| {
                let _ = model.update(cx, AppModel::save_appearance);
            });
        }
        cx.notify();
    }

    pub(super) fn set_category(&mut self, category: Option<&'static str>, cx: &mut Context<Self>) {
        if self.category != category {
            self.category = category;
            self.fetch(true, cx);
        }
    }

    pub(super) fn set_sort(&mut self, sort: Sort, cx: &mut Context<Self>) {
        if self.sort != sort {
            self.sort = sort;
            self.fetch(true, cx);
        }
    }

    pub(super) fn toolbar(&self, cx: &Context<Self>) -> Stack {
        let browsing = self.tab == Tab::Marketplace;
        Stack::new(&self.style())
            .direction(Direction::Column)
            .gap(Space::S5)
            .child(
                Stack::new(&self.style())
                    .align(Align::Center)
                    .wrap(true)
                    .gap(Space::S4)
                    .child(
                        Stack::new(&self.style())
                            .flexible()
                            .height(Length::CONTROL_LARGE)
                            .align(Align::Center)
                            .min_width(Length::scaled(180.0))
                            .child(controls::search(
                                &self.layout_style(),
                                "extension-search",
                                &self.search,
                            )),
                    )
                    .when(browsing, |row| row.child(self.sort_control(cx)))
                    .child(self.layout_toggle(cx)),
            )
            .when(browsing, |toolbar| toolbar.child(self.category_chips(cx)))
    }

    fn sort_control(&self, cx: &Context<Self>) -> runtime::AnyElement {
        let enabled = !self.mutating(cx);
        let choices = [
            Choice::new("popular", tr!("Popular")),
            Choice::new("recent", tr!("Recent")),
            Choice::new("name", tr!("A–Z")),
        ]
        .map(|mut choice| {
            choice.enabled = enabled;
            choice
        });
        controls::segmented(
            &self.layout_style(),
            controls::ControlSize::Medium,
            "extension-sort",
            &tr!("Sort extensions"),
            &choices,
            match self.sort {
                Sort::Popular => "popular",
                Sort::Recent => "recent",
                Sort::Name => "name",
            },
            cx.listener(|view, value: &SharedString, _, cx| {
                let sort = match value.as_ref() {
                    "recent" => Sort::Recent,
                    "name" => Sort::Name,
                    _ => Sort::Popular,
                };
                view.set_sort(sort, cx);
            }),
        )
        .max_height(self.metrics.control_medium())
        .into_any_element()
    }

    fn layout_toggle(&self, cx: &Context<Self>) -> Stack<Identified> {
        let current = self.layout(cx);
        let option = |layout: ExtensionsLayout, id: &'static str, icon: Icon, name| {
            let selected = layout == current;
            Stack::new(&self.style())
                .align(Align::Center)
                .id(id)
                .role(runtime::Role::RadioButton)
                .accessibility_id(id)
                .test_selector(move || id.into())
                .label(name)
                .toggled(if selected {
                    runtime::Toggled::True
                } else {
                    runtime::Toggled::False
                })
                .justify(Justify::Center)
                .size(self.metrics.control_medium() - px(4.0))
                .radius(Radius::SM)
                .cursor(Cursor::PointingHand)
                .when(selected, |button| button.background(Paint::AccentSoft))
                .when(!selected, |button| {
                    button.hover(|button| button.background(Paint::Hover))
                })
                .focused(|button| button.background(Paint::Hover))
                .on_activate(cx.listener(move |view, _, _, cx| {
                    view.set_layout(layout, cx);
                }))
                .child(IconGlyph::new(
                    icon,
                    self.metrics.icon_md(),
                    if selected {
                        self.theme.accent
                    } else {
                        self.theme.fg_muted
                    },
                ))
        };
        Stack::new(&self.style())
            .align(Align::Center)
            .id("extension-layout")
            .role(runtime::Role::RadioGroup)
            .label(tr!("Layout"))
            .fixed()
            .gap(Space::px(1.0))
            .padding(Space::px(1.0))
            .radius(Radius::SM)
            .background(Paint::Surface)
            .border_width(Sides::ALL, BorderWidth::Hairline)
            .border_paint(Paint::Border)
            .child(option(
                ExtensionsLayout::Grid,
                "extension-layout-grid",
                Icon::Grid,
                tr!("Grid"),
            ))
            .child(option(
                ExtensionsLayout::List,
                "extension-layout-list",
                Icon::List,
                tr!("List"),
            ))
    }

    fn category_chips(&self, cx: &Context<Self>) -> Stack<Identified> {
        let enabled = !self.mutating(cx);
        let mut chips = Stack::new(&self.style())
            .id("extension-categories")
            .role(runtime::Role::RadioGroup)
            .label(tr!("Categories"))
            .wrap(true)
            .gap(Space::S3);
        for (category, label) in CATEGORIES {
            let selected = self.category == category;
            let id =
                SharedString::from(format!("extension-category-{}", category.unwrap_or("all")));
            let selector = id.clone();
            chips = chips.child(
                Stack::new(&self.style())
                    .align(Align::Center)
                    .id(id.clone())
                    .role(runtime::Role::RadioButton)
                    .accessibility_id(id)
                    .test_selector(move || selector.to_string())
                    .label(translate(label))
                    .toggled(if selected {
                        runtime::Toggled::True
                    } else {
                        runtime::Toggled::False
                    })
                    .height(self.metrics.control_small())
                    .padding_on(Sides::HORIZONTAL, Space::S5)
                    .radius(Radius::FULL)
                    .border_width(Sides::ALL, BorderWidth::Hairline)
                    .text_style(TextStyle::FOOTNOTE)
                    .map(|chip| {
                        if selected {
                            chip.background(Paint::AccentSoft)
                                .border_paint(Paint::Accent)
                                .text_paint(Paint::Accent)
                                .text_style(TextStyle::default().weight(FontWeight::MEDIUM))
                        } else {
                            chip.background(Paint::Surface)
                                .border_paint(Paint::Border)
                                .text_paint(Paint::FgMuted)
                        }
                    })
                    .when(!enabled, |chip| chip.opacity(0.4))
                    .when(enabled, |chip| {
                        chip.cursor(Cursor::PointingHand)
                            .hover(|chip| chip.text_paint(Paint::Fg))
                            .focused(|chip| chip.border_paint(Paint::Accent))
                            .on_activate(cx.listener(move |view, _, _, cx| {
                                if !view.mutating(cx) {
                                    view.set_category(category, cx);
                                }
                            }))
                    })
                    .child(translate(label)),
            );
        }
        chips
    }

    pub(super) fn installed_entries(
        &self,
        installed: &[(Extension, bool, bool)],
        cx: &Context<Self>,
    ) -> Vec<Entry> {
        let query = self.query.to_lowercase();
        let model = self.model.upgrade();
        installed
            .iter()
            .filter(|(extension, _, _)| {
                format!("{} {}", extension.name, extension.manifest.description)
                    .to_lowercase()
                    .contains(&query)
            })
            .map(|(extension, enabled, unpacked)| {
                let mut details = ExtensionDetails::from(extension);
                details.source = self.installed_from(&extension.name, cx);
                let mut badges = Vec::new();
                if !details.source.is_official() && !*unpacked {
                    badges.push((tr!("from %@", details.source.to_string()), false));
                }
                if *unpacked {
                    badges.push((tr!("Unpacked"), false));
                } else if model
                    .as_ref()
                    .and_then(|model| model.read(cx).extension_update_version(&extension.name))
                    .is_some()
                {
                    badges.push((tr!("Update available"), true));
                }
                if !enabled {
                    badges.push((tr!("Disabled"), false));
                }
                Entry {
                    name: extension.name.clone(),
                    version: Some(extension.version.clone()),
                    description: extension.manifest.description.clone(),
                    about: details.about.clone(),
                    art: self.pictures.installed(extension),
                    badges,
                    open: Open::Installed(Box::new(details)),
                    installed: Some((extension.clone(), *unpacked)),
                }
            })
            .collect()
    }

    pub(super) fn browse_entries(&self, cx: &Context<Self>) -> Vec<Entry> {
        let model = self.model.upgrade();
        self.items
            .iter()
            .map(|item| {
                let mut badges = Vec::new();
                if item.about.official {
                    badges.push((tr!("Official"), true));
                }
                if !item.source.is_official() {
                    badges.push((tr!("from %@", item.source.to_string()), false));
                }
                if let Some(model) = &model {
                    let model = model.read(cx);
                    let registry = &model.extensions.registry;
                    if registry.extensions.contains_key(&item.name)
                        && registry.source(&item.name) == item.source
                    {
                        badges.push(if model.extension_update_version(&item.name).is_some() {
                            (tr!("Update available"), true)
                        } else {
                            (tr!("Installed"), false)
                        });
                    }
                }
                Entry {
                    name: item.name.clone(),
                    version: item.version.clone(),
                    description: item.description.clone(),
                    about: item.about.clone(),
                    art: Art::marketplace(
                        item.icon.as_ref(),
                        item.screenshots.get(..1).unwrap_or_default(),
                    ),
                    badges,
                    open: Open::Marketplace(item.source.clone(), item.name.clone()),
                    installed: None,
                }
            })
            .collect()
    }

    pub(super) fn installed_body(
        &self,
        installed: &[(Extension, bool, bool)],
        cx: &Context<Self>,
    ) -> Stack {
        let entries = self.installed_entries(installed, cx);
        if entries.is_empty() {
            return if installed.is_empty() {
                self.empty_state(
                    &tr!("No extensions installed"),
                    &tr!("Browse extensions to add tools to Muxy, or load an unpacked extension folder."),
                )
                .child(
                    Stack::new(&self.style())
                        .wrap(true)
                        .gap(Space::S4)
                        .child(self.button(
                            "extension-browse",
                            tr_key!("Browse extensions"),
                            |view, _, cx| view.switch_tab(Tab::Marketplace, cx),
                            cx,
                        ))
                        .child(self.button(
                            "extension-create-empty",
                            tr_key!("Create Extension…"),
                            |view, _, cx| view.agent_task(AgentTask::Create, cx),
                            cx,
                        )),
                )
            } else {
                self.empty_state(
                    &tr!("No matching extensions"),
                    &tr!("Try a different name or clear your search."),
                )
            };
        }
        self.entries(entries, cx)
    }

    pub(super) fn marketplace_body(&self, cx: &Context<Self>) -> Stack {
        let mut body = Stack::new(&self.style())
            .direction(Direction::Column)
            .gap(Space::S7);
        if self.loading == Some(Loading::Search) {
            body = body.child(
                Stack::block(&self.style())
                    .text_paint(Paint::FgMuted)
                    .id("extension-loading")
                    .label(tr!("Loading extensions…"))
                    .live_region(LiveRegion::Polite)
                    .child(tr!("Loading extensions…")),
            );
        }
        let entries = self.browse_entries(cx);
        if !entries.is_empty() {
            body = body.child(self.entries(entries, cx));
        } else if self.loading.is_none() && self.error.is_none() {
            body = body.child(self.empty_state(
                &tr!("No extensions found"),
                &if self.category.is_some() {
                    tr!("Try another category or a different search.")
                } else {
                    tr!("Try a different search to find extensions.")
                },
            ));
        }
        if self.has_next {
            body = body.child(Stack::new(&self.style()).justify(Justify::Center).child(
                self.button(
                    "extension-more",
                    tr_key!("Load more"),
                    |view, _, cx| {
                        view.fetch(false, cx);
                    },
                    cx,
                ),
            ));
        }
        body.child(self.marketplaces_section(cx))
    }

    fn entries(&self, entries: Vec<Entry>, cx: &Context<Self>) -> Stack {
        match self.layout(cx) {
            ExtensionsLayout::Grid => {
                let gap = self.metrics.spacing6();
                let width = self.width.get();
                let columns = columns(width, self.metrics.scaled(CARD_WIDTH), gap);
                let card = if width > px(0.0) {
                    (width - gap * f32::from(columns - 1)) / f32::from(columns)
                } else {
                    self.metrics.scaled(CARD_WIDTH)
                };
                let mut grid = muxy_ui::Grid::new(&self.style(), columns)
                    .id("extension-grid")
                    .test_selector(move || format!("extension-grid-{columns}"))
                    .gap(Space::S6)
                    .width(Length::FULL);
                for entry in entries {
                    grid = grid.child(self.card_entry(&entry, card * 0.625, cx));
                }
                Stack::block(&self.style()).child(grid)
            }
            ExtensionsLayout::List => {
                let mut rows = self
                    .card()
                    .clip(true)
                    .test_selector(|| "extension-list".into());
                for (index, entry) in entries.into_iter().enumerate() {
                    rows = rows.child(self.row_entry(&entry, index > 0, cx));
                }
                rows
            }
        }
    }

    fn entry_shell(&self, shell: Stack, entry: &Entry, cx: &Context<Self>) -> Stack<Identified> {
        let id = match &entry.open {
            Open::Installed(_) => format!("extension-row-{}", entry.name),
            Open::Marketplace(source, _) if !source.is_official() => {
                format!("extension-card-{source}-{}", entry.name)
            }
            Open::Marketplace(..) => format!("extension-card-{}", entry.name),
        };
        let open = entry.open.clone();
        let loading = matches!(&self.loading, Some(Loading::Details(name)) if *name == entry.name);
        let description = entry.description.clone();
        shell
            .id(SharedString::from(id.clone()))
            .role(runtime::Role::Button)
            .accessibility_id(id.clone())
            .test_selector(move || id.clone())
            .label(entry.name.clone())
            .value_only(
                entry
                    .badges
                    .iter()
                    .map(|(badge, _)| badge.to_string())
                    .collect::<Vec<_>>()
                    .join(", "),
            )
            .description(description)
            .cursor(Cursor::PointingHand)
            .when(loading, |shell| shell.opacity(0.6))
            .on_activate(cx.listener(move |view, _, _, cx| {
                if view.busy(cx) {
                    return;
                }
                view.completed = None;
                view.install_status = None;
                match &open {
                    Open::Installed(details) => view.open_details(details.as_ref().clone(), cx),
                    Open::Marketplace(source, name) => {
                        view.details(source.clone(), name.clone(), cx);
                    }
                }
                cx.notify();
            }))
    }

    pub(super) fn byline(about: &About) -> Option<String> {
        let parts: Vec<String> = about
            .author
            .iter()
            .map(|author| tr!("by %@", author).to_string())
            .chain(
                about
                    .downloads
                    .map(|downloads| tr!("%@ installs", compact(downloads)).to_string()),
            )
            .collect();
        (!parts.is_empty()).then(|| parts.join(" · "))
    }

    fn badges(&self, badges: &[(SharedString, bool)]) -> impl Iterator<Item = Stack> {
        badges
            .iter()
            .map(|(text, accent)| self.badge(text.clone(), *accent))
            .collect::<Vec<_>>()
            .into_iter()
    }

    fn card_entry(&self, entry: &Entry, shot: Pixels, cx: &Context<Self>) -> Stack<Identified> {
        let byline = Self::byline(&entry.about);
        let screenshot = self.screenshot_fill(
            entry.art.screenshots.first(),
            Size::Card,
            |image| image.radius_on(Sides::TOP, Radius::LG),
            cx,
        );
        let card = controls::card(&self.style()).flex_layout(Direction::Column);
        self.entry_shell(card, entry, cx)
            .hover(|card| card.border_paint(Paint::Accent))
            .focused(|card| card.border_paint(Paint::Accent))
            .child(
                Stack::block(&self.style())
                    .fixed()
                    .width(Length::FULL)
                    .height(shot)
                    .radius_on(Sides::TOP, Radius::LG)
                    .background(Paint::Hover)
                    .border_width(Sides::BOTTOM, BorderWidth::Hairline)
                    .border_paint(Paint::Border)
                    .child(screenshot),
            )
            .child(
                Stack::new(&self.style())
                    .direction(Direction::Column)
                    .flexible()
                    .gap(Space::S4)
                    .padding(Space::S6)
                    .child(
                        Stack::new(&self.style())
                            .align(Align::Center)
                            .gap(Space::S5)
                            .min_width(Length::ZERO)
                            .child(self.icon_tile(
                                entry.art.icon.as_ref(),
                                self.metrics.scaled(32.0),
                                cx,
                            ))
                            .child(
                                Stack::new(&self.style())
                                    .direction(Direction::Column)
                                    .flexible()
                                    .min_width(Length::ZERO)
                                    .child(
                                        Stack::block(&self.style())
                                            .text_style(
                                                TextStyle::default().weight(FontWeight::SEMIBOLD),
                                            )
                                            .truncate()
                                            .child(entry.name.clone()),
                                    )
                                    .when_some(byline, |names, byline| {
                                        names.child(
                                            Stack::block(&self.style())
                                                .text_style(TextStyle::FOOTNOTE)
                                                .text_paint(Paint::FgMuted)
                                                .truncate()
                                                .child(byline),
                                        )
                                    }),
                            ),
                    )
                    .child(
                        Stack::block(&self.style())
                            .flexible()
                            .text_style(TextStyle::FOOTNOTE)
                            .text_paint(Paint::FgMuted)
                            .line_clamp(2)
                            .child(entry.description.clone()),
                    )
                    .when(!entry.badges.is_empty(), |body| {
                        body.child(
                            Stack::new(&self.style())
                                .wrap(true)
                                .gap(Space::S3)
                                .children(self.badges(&entry.badges)),
                        )
                    }),
            )
    }

    fn row_entry(&self, entry: &Entry, separator: bool, cx: &Context<Self>) -> Stack<Identified> {
        let byline = Self::byline(&entry.about);
        let agent = entry.installed.as_ref().and_then(|(extension, unpacked)| {
            self.agent_button("extension-row-agent", extension, *unpacked, cx)
        });
        self.entry_shell(Stack::new(&self.style()), entry, cx)
            .align(Align::Center)
            .gap(Space::S6)
            .padding_on(Sides::HORIZONTAL, Space::S7)
            .padding_on(Sides::VERTICAL, Space::S6)
            .when(separator, |row| {
                row.border_width(Sides::TOP, BorderWidth::Hairline)
                    .border_paint(Paint::Border)
            })
            .hover(|row| row.background(Paint::Hover))
            .focused(|row| row.background(Paint::AccentSoft))
            .child(self.icon_tile(entry.art.icon.as_ref(), self.metrics.scaled(40.0), cx))
            .child(
                Stack::new(&self.style())
                    .direction(Direction::Column)
                    .flexible()
                    .min_width(Length::ZERO)
                    .gap(Space::S2)
                    .child(
                        Stack::new(&self.style())
                            .align(Align::Center)
                            .wrap(true)
                            .gap(Space::S4)
                            .child(
                                Stack::block(&self.style())
                                    .text_style(TextStyle::default().weight(FontWeight::SEMIBOLD))
                                    .min_width(Length::ZERO)
                                    .max_width(Length::FULL)
                                    .truncate()
                                    .child(entry.name.clone()),
                            )
                            .when_some(entry.version.clone(), |title, version| {
                                title.child(
                                    Stack::block(&self.style())
                                        .text_style(TextStyle::FOOTNOTE)
                                        .text_paint(Paint::FgMuted)
                                        .child(format!("v{version}")),
                                )
                            })
                            .children(self.badges(&entry.badges)),
                    )
                    .when_some(byline, |text, byline| {
                        text.child(
                            Stack::block(&self.style())
                                .text_style(TextStyle::FOOTNOTE)
                                .text_paint(Paint::FgMuted)
                                .truncate()
                                .child(byline),
                        )
                    })
                    .child(
                        Stack::block(&self.style())
                            .text_style(TextStyle::FOOTNOTE)
                            .text_paint(Paint::FgMuted)
                            .line_clamp(2)
                            .child(entry.description.clone()),
                    ),
            )
            .children(agent.map(|button| {
                button
                    .fixed()
                    .on_press(runtime::MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
            }))
            .child(IconGlyph::new(
                Icon::ChevronRight,
                self.metrics.icon_sm(),
                self.theme.fg_muted,
            ))
    }
}
