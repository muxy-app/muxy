use std::borrow::Cow;

use muxy_app_core::extensions::Extension;
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{
    self, AnyElement, Color, Context, FluentBuilder, FontWeight, IntoElement, Pixels, SharedString,
    px,
};
use muxy_ui::{
    Align, BorderWidth, Cursor, Direction, Identified, Justify, Length, Paint, Radius, Sides,
    Space, Stack, TextStyle, accessibility, components::IconGlyph,
};

use super::pictures::Art;
use super::{ExtensionsView, Mutation, permissions_note};
use crate::extensions::{
    marketplace::{self, ExtensionDetails},
    pictures::Size,
};
use crate::l10n::{tr, tr_key, translate};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Section {
    Overview,
    Updates,
    Permissions,
    Settings,
    Logs,
}

impl Section {
    fn label(self) -> &'static str {
        match self {
            Self::Overview => tr_key!("Overview"),
            Self::Updates => tr_key!("Updates"),
            Self::Permissions => tr_key!("Permissions"),
            Self::Settings => tr_key!("Settings"),
            Self::Logs => tr_key!("Logs"),
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Overview => "overview",
            Self::Updates => "updates",
            Self::Permissions => "permissions",
            Self::Settings => "settings",
            Self::Logs => "logs",
        }
    }
}

const TWO_COLUMNS: f32 = 640.0;
const INFO_WIDTH: f32 = 220.0;

fn shown<'a>(
    details: &'a ExtensionDetails,
    local: Option<&(Extension, bool, bool)>,
) -> Cow<'a, ExtensionDetails> {
    let Some((extension, _, _)) = local else {
        return Cow::Borrowed(details);
    };
    let mut shown = ExtensionDetails::from(extension);
    shown.source = details.source.clone();
    shown.about.downloads = details.about.downloads;
    shown.about.official = details.about.official;
    Cow::Owned(shown)
}

impl ExtensionsView {
    fn local<'a>(
        &self,
        details: &ExtensionDetails,
        installed: &'a [(Extension, bool, bool)],
        cx: &runtime::App,
    ) -> Option<&'a (Extension, bool, bool)> {
        installed.iter().find(|(extension, _, unpacked)| {
            extension.name == details.name
                && (*unpacked || self.installed_from(&extension.name, cx) == details.source)
        })
    }

    fn art(&self, details: &ExtensionDetails, local: Option<&(Extension, bool, bool)>) -> Art {
        local.map_or_else(
            || Art::marketplace(details.icon.as_ref(), &details.screenshots),
            |(extension, _, _)| self.pictures.installed(extension),
        )
    }

    pub(super) fn current_section(&self) -> Option<Section> {
        if let Some(section) = self
            .jumped
            .filter(|jumped| self.sections.iter().any(|(section, _)| section == jumped))
        {
            return Some(section);
        }
        let scroll = &self.detail_scroll;
        let at_end = scroll.max_offset().y > px(0.0)
            && -scroll.offset().y >= scroll.max_offset().y - px(1.0);
        if at_end {
            return self.sections.last().map(|(section, _)| *section);
        }
        let top = scroll.top_item();
        self.sections
            .iter()
            .take_while(|(_, index)| *index <= top)
            .last()
            .or(self.sections.first())
            .map(|(section, _)| *section)
    }

    pub(super) fn detail_bar(
        &self,
        details: &ExtensionDetails,
        installed: &[(Extension, bool, bool)],
        cx: &Context<Self>,
    ) -> Stack {
        let local = self.local(details, installed, cx);
        let shown = shown(details, local);
        let art = self.art(details, local);
        Stack::new(&self.style())
            .direction(Direction::Column)
            .gap(Space::S6)
            .child(
                Stack::new(&self.style()).child(
                    self.button(
                        "extension-back",
                        tr_key!("Extensions"),
                        |view, _, cx| view.close_details(cx),
                        cx,
                    )
                    .label(tr!("Back to Extensions"))
                    .direction(Direction::RowReverse)
                    .gap(Space::S3)
                    .child(IconGlyph::new(
                        Icon::ChevronLeft,
                        self.metrics.icon_sm(),
                        self.theme.fg_muted,
                    )),
                ),
            )
            .child(self.detail_hero(&details.name, &shown, &art, local, cx))
            .when(self.sections.len() > 1, |bar| {
                bar.child(self.section_links(cx))
            })
    }

    #[allow(clippy::too_many_lines, reason = "One header's declarative layout")]
    fn detail_hero(
        &self,
        name: &str,
        details: &ExtensionDetails,
        art: &Art,
        local: Option<&(Extension, bool, bool)>,
        cx: &Context<Self>,
    ) -> Stack {
        let version = details
            .version
            .as_ref()
            .or(details.current_version.as_ref());
        let mut badges: Vec<(SharedString, bool)> = Vec::new();
        if details.about.official {
            badges.push((tr!("Official"), true));
        }
        if !details.source.is_official() && !local.is_some_and(|(_, _, unpacked)| *unpacked) {
            badges.push((tr!("from %@", details.source.to_string()), false));
        }
        if let Some((_, enabled, unpacked)) = local {
            badges.push(if *enabled {
                (tr!("Enabled"), true)
            } else {
                (tr!("Disabled"), false)
            });
            if *unpacked {
                badges.push((tr!("Unpacked"), false));
            }
        }
        let action = if let Some((_, enabled, _)) = local {
            let enabled = *enabled;
            let owner = name.to_owned();
            self.styled_button(
                "extension-enable",
                if enabled {
                    tr_key!("Disable")
                } else {
                    tr_key!("Enable")
                },
                !enabled,
                move |view, _, cx| view.enable(&owner, !enabled, cx),
                cx,
            )
        } else {
            self.styled_button(
                "extension-install",
                tr_key!("Install"),
                true,
                |view, _, cx| view.install(cx),
                cx,
            )
        };
        let byline = Self::byline(&details.about);
        let actions = Stack::new(&self.style())
            .align(Align::Center)
            .fixed()
            .gap(Space::S3)
            .when_some(local, |actions, (extension, _, unpacked)| {
                actions.children(self.manage_actions(extension, *unpacked, cx))
            })
            .child(action);
        let (inline, trailing) = if self.compact() {
            (Some(actions), None)
        } else {
            (None, Some(actions))
        };
        Stack::new(&self.style())
            .align(Align::Start)
            .gap(Space::S7)
            .child(self.icon_tile(art.icon.as_ref(), self.metrics.scaled(56.0), cx))
            .child(
                Stack::new(&self.style())
                    .direction(Direction::Column)
                    .flexible()
                    .min_width(Length::ZERO)
                    .gap(Space::S2)
                    .child(
                        Stack::new(&self.style())
                            .align(Align::Baseline)
                            .gap(Space::S4)
                            .min_width(Length::ZERO)
                            .child(
                                Stack::block(&self.style())
                                    .text_style(TextStyle::DISPLAY.weight(FontWeight::SEMIBOLD))
                                    .min_width(Length::ZERO)
                                    .truncate()
                                    .child(accessibility::label(
                                        "extension-detail-name",
                                        name.to_owned(),
                                    )),
                            )
                            .when_some(version, |heading, version| {
                                heading.child(
                                    Stack::block(&self.style())
                                        .fixed()
                                        .text_paint(Paint::FgMuted)
                                        .child(accessibility::label(
                                            "extension-detail-version",
                                            format!("v{version}"),
                                        )),
                                )
                            }),
                    )
                    .when_some(byline, |column, byline| {
                        column.child(
                            Stack::block(&self.style())
                                .text_style(TextStyle::FOOTNOTE)
                                .text_paint(Paint::FgMuted)
                                .child(byline),
                        )
                    })
                    .child(
                        Stack::block(&self.style())
                            .text_paint(Paint::FgMuted)
                            .line_clamp(2)
                            .child(accessibility::label(
                                "extension-detail-description",
                                details.description.clone(),
                            )),
                    )
                    .when(!badges.is_empty(), |column| {
                        column.child(
                            Stack::new(&self.style())
                                .wrap(true)
                                .gap(Space::S3)
                                .padding_on(Sides::TOP, Space::S2)
                                .children(
                                    badges
                                        .into_iter()
                                        .map(|(text, accent)| self.badge(text, accent)),
                                ),
                        )
                    })
                    .children(inline.map(|actions| {
                        Stack::new(&self.style())
                            .padding_on(Sides::TOP, Space::S4)
                            .child(actions)
                    })),
            )
            .children(trailing)
    }

    fn section_links(&self, cx: &Context<Self>) -> Stack<Identified> {
        let current = self.current_section();
        let mut links = Stack::new(&self.style())
            .id("extension-sections")
            .role(runtime::Role::TabList)
            .label(tr!("Sections"))
            .wrap(true)
            .gap(Space::S2);
        for (section, index) in self.sections.iter().copied() {
            let selected = current == Some(section);
            let id = format!("extension-section-link-{}", section.id());
            let selector = id.clone();
            links = links.child(
                Stack::new(&self.style())
                    .align(Align::Center)
                    .id(SharedString::from(id.clone()))
                    .role(runtime::Role::Tab)
                    .accessibility_id(id)
                    .test_selector(move || selector.clone())
                    .label(translate(section.label()))
                    .selected(selected)
                    .height(self.metrics.control_medium())
                    .padding_on(Sides::HORIZONTAL, Space::S5)
                    .radius(Radius::SM)
                    .text_style(TextStyle::FOOTNOTE)
                    .cursor(Cursor::PointingHand)
                    .map(|link| {
                        if selected {
                            link.background(Paint::AccentSoft)
                                .text_paint(Paint::Accent)
                                .text_style(TextStyle::default().weight(FontWeight::MEDIUM))
                        } else {
                            link.text_paint(Paint::FgMuted)
                                .hover(|link| link.background(Paint::Hover).text_paint(Paint::Fg))
                        }
                    })
                    .focused(|link| link.background(Paint::Hover))
                    .on_activate(cx.listener(move |view, _, _, cx| {
                        view.detail_scroll.scroll_to_top_of_item(index);
                        view.jumped = Some(section);
                        cx.notify();
                    }))
                    .child(translate(section.label())),
            );
        }
        links
    }

    pub(super) fn detail_children(
        &self,
        details: &ExtensionDetails,
        installed: &[(Extension, bool, bool)],
        cx: &Context<Self>,
    ) -> Vec<(Option<Section>, AnyElement)> {
        let local = self.local(details, installed, cx);
        let shown = shown(details, local);
        let art = self.art(details, local);
        let mut children = vec![(
            Some(Section::Overview),
            self.overview(&shown, &art, local, cx).into_any_element(),
        )];
        if let Some((extension, _, false)) = local {
            children.push((
                Some(Section::Updates),
                self.update_section(extension, details, cx)
                    .into_any_element(),
            ));
        }
        children.push((
            Some(Section::Permissions),
            self.section(&tr!("Requested permissions"), self.permissions_body(&shown))
                .into_any_element(),
        ));
        let Some((extension, _, _)) = local else {
            return children;
        };
        if let Some(model) = self.model.upgrade() {
            let model = model.read(cx);
            let stored = model
                .extensions
                .settings
                .get(&extension.name)
                .cloned()
                .unwrap_or_default();
            let lines: Vec<String> = model
                .extensions
                .logs
                .tail(&extension.name)
                .map(str::to_owned)
                .collect();
            let background = extension
                .manifest
                .background
                .is_some()
                .then(|| model.background_running(&extension.name));
            children.push((
                None,
                self.rules_section(&extension.name, model, cx)
                    .into_any_element(),
            ));
            if let Some(settings) = self.settings_section(extension, &stored, cx) {
                children.push((Some(Section::Settings), settings.into_any_element()));
            }
            children.push((
                Some(Section::Logs),
                self.logs_section(extension, &lines, background, cx)
                    .into_any_element(),
            ));
        }
        children
    }

    fn manage_actions(
        &self,
        extension: &Extension,
        unpacked: bool,
        cx: &Context<Self>,
    ) -> Vec<Stack<Identified>> {
        let name = extension.name.clone();
        let mut actions = vec![self.icon_button(
            "extension-reload",
            tr_key!("Reload"),
            Icon::Refresh,
            false,
            |view, _, cx| view.reload(cx),
            cx,
        )];
        if let Some((label, task)) = self.agent_action(extension, unpacked, cx) {
            actions.push(self.icon_button(
                &format!("extension-agent-{name}"),
                label,
                Icon::Sparkles,
                false,
                move |view, _, cx| view.agent_task(task.clone(), cx),
                cx,
            ));
        }
        if unpacked {
            let folder = self
                .model
                .upgrade()
                .and_then(|model| model.read(cx).extension_source(&name).ok())
                .unwrap_or_else(|| extension.directory.clone());
            actions.push(self.icon_button(
                "extension-reveal-folder",
                crate::opener::reveal_key(),
                Icon::Folder,
                false,
                move |view, _, cx| view.reveal(folder.clone(), cx),
                cx,
            ));
            let owner = name.clone();
            actions.push(self.icon_button(
                "extension-publish",
                tr_key!("Publish…"),
                Icon::CircleArrowUp,
                false,
                move |view, _, cx| view.publish(&owner, cx),
                cx,
            ));
        }
        if let Some(url) = self
            .published
            .as_ref()
            .filter(|(published, _)| *published == name)
            .map(|(_, url)| url.clone())
        {
            actions.push(self.icon_button(
                "extension-open-pull-request",
                tr_key!("Open Pull Request"),
                Icon::External,
                false,
                move |view, _, _| {
                    if let Err(error) = crate::opener::open_url(&url, None) {
                        view.error = Some(error.to_string());
                    }
                },
                cx,
            ));
        }
        actions.push(self.icon_button(
            "extension-remove",
            if unpacked {
                tr_key!("Unload folder")
            } else {
                tr_key!("Uninstall")
            },
            Icon::Trash,
            true,
            move |view, _, cx| view.remove(&name, cx),
            cx,
        ));
        actions
    }

    fn overview(
        &self,
        details: &ExtensionDetails,
        art: &Art,
        local: Option<&(Extension, bool, bool)>,
        cx: &Context<Self>,
    ) -> Stack {
        let width = self.width.get();
        let wide = width >= self.metrics.scaled(TWO_COLUMNS);
        let gap = self.metrics.spacing7();
        let info_width = self.metrics.scaled(INFO_WIDTH);
        let gallery_width = match (width > px(0.0), wide) {
            (false, _) => self.metrics.scaled(480.0),
            (true, true) => width - info_width - gap,
            (true, false) => width,
        };
        let review = local.is_some_and(|(_, enabled, _)| !enabled);
        let info = self.info(details, cx);
        Stack::new(&self.style()).direction(Direction::Column)
            .gap(Space::px(f32::from(gap)))
            .when(review, |overview| {
                overview.child(
                    Stack::block(&self.style())
                        .text_paint(Paint::FgMuted)
                        .child(accessibility::label(
                            "extension-review-permissions",
                            tr!("Review the permissions below, then enable this extension to use it."),
                        )),
                )
            })
            .child(
                Stack::new(&self.style())
                    .when(wide, |row| row.direction(Direction::Row).align(Align::Start))
                    .when(!wide, |row| row.direction(Direction::Column))
                    .gap(Space::px(f32::from(gap)))
                    .when(!art.screenshots.is_empty(), |row| {
                        row.child(self.gallery(art, gallery_width, cx))
                    })
                    .child(if wide && !art.screenshots.is_empty() {
                        info.width(info_width).fixed()
                    } else {
                        info.width(Length::FULL)
                    }),
            )
    }

    #[allow(clippy::too_many_lines, reason = "One gallery's declarative layout")]
    fn gallery(&self, art: &Art, width: Pixels, cx: &Context<Self>) -> Stack {
        let count = art.screenshots.len();
        let index = self.screenshot.min(count.saturating_sub(1));
        let solid = Color {
            a: 1.0,
            ..self.theme.raised()
        };
        let step = |id: &'static str, icon: Icon, name: SharedString, to: usize| {
            Stack::new(&self.style())
                .align(Align::Center)
                .id(id)
                .role(runtime::Role::Button)
                .accessibility_id(id)
                .test_selector(move || id.into())
                .label(name)
                .absolute()
                .top(width * 0.3125 - self.metrics.scaled(14.0))
                .justify(Justify::Center)
                .size(Length::scaled(28.0))
                .radius(Radius::FULL)
                .background(solid)
                .border_width(Sides::ALL, BorderWidth::Hairline)
                .border_paint(Paint::Border)
                .cursor(Cursor::PointingHand)
                .hover(|button| button.background(Paint::Hover))
                .focused(|button| button.border_paint(Paint::Accent))
                .on_activate(cx.listener(move |view, _, _, cx| {
                    view.screenshot = to;
                    cx.notify();
                }))
                .child(IconGlyph::new(icon, self.metrics.icon_sm(), self.theme.fg))
        };
        let main = Stack::block(&self.style())
            .id("extension-screenshot")
            .relative()
            .width(Length::FULL)
            .height(width * 0.625)
            .radius_on(Sides::TOP, Radius::LG)
            .when(count < 2, |main| main.radius_on(Sides::BOTTOM, Radius::LG))
            .background(Paint::Hover)
            .child(self.screenshot_fill(
                art.screenshots.get(index),
                Size::Full,
                |image| {
                    let image = image.radius_on(Sides::TOP, Radius::LG);
                    if count < 2 {
                        image.radius_on(Sides::BOTTOM, Radius::LG)
                    } else {
                        image
                    }
                },
                cx,
            ))
            .when(count > 1, |main| {
                main.child(
                    step(
                        "extension-screenshot-previous",
                        Icon::ChevronLeft,
                        tr!("Previous screenshot"),
                        (index + count - 1) % count,
                    )
                    .left(Space::S5),
                )
                .child(
                    step(
                        "extension-screenshot-next",
                        Icon::ChevronRight,
                        tr!("Next screenshot"),
                        (index + 1) % count,
                    )
                    .right(Space::S5),
                )
                .child(
                    Stack::block(&self.style())
                        .absolute()
                        .bottom(Space::S5)
                        .right(Space::S5)
                        .padding_on(Sides::HORIZONTAL, Space::S4)
                        .padding_on(Sides::VERTICAL, Space::S1)
                        .radius(Radius::SM)
                        .background(solid)
                        .text_style(TextStyle::FOOTNOTE)
                        .text_paint(Paint::Fg)
                        .child(accessibility::label(
                            "extension-screenshot-position",
                            tr!("%@ of %@", (index + 1).to_string(), count.to_string()),
                        )),
                )
            });
        let thumb_width = self.metrics.scaled(88.0);
        let strip = (count > 1).then(|| {
            muxy_ui::Scroll::new(&self.style(), "extension-screenshot-strip")
                .axis(muxy_ui::ScrollAxis::Horizontal)
                .gap(Space::S4)
                .padding(Space::S5)
                .children(art.screenshots.iter().enumerate().map(|(at, source)| {
                    let selected = at == index;
                    let id = format!("extension-screenshot-{at}");
                    Stack::block(&self.style())
                        .id(SharedString::from(id.clone()))
                        .role(runtime::Role::Button)
                        .accessibility_id(id)
                        .label(tr!("Screenshot %@", (at + 1).to_string()))
                        .selected(selected)
                        .fixed()
                        .width(thumb_width)
                        .height(thumb_width * 0.625)
                        .radius(Radius::SM)
                        .background(Paint::Hover)
                        .border_width(Sides::ALL, BorderWidth::Thick)
                        .border_paint(if selected {
                            self.theme.accent
                        } else {
                            muxy_ui::color::transparent_black()
                        })
                        .cursor(Cursor::PointingHand)
                        .when(!selected, |thumb| {
                            thumb.opacity(0.75).hover(|thumb| thumb.opacity(1.0))
                        })
                        .focused(|thumb| thumb.border_paint(Paint::Accent))
                        .on_activate(cx.listener(move |view, _, _, cx| {
                            view.screenshot = at;
                            cx.notify();
                        }))
                        .child(self.screenshot_fill(
                            Some(source),
                            Size::Card,
                            |image| image.radius(Radius::SM),
                            cx,
                        ))
                }))
        });
        self.card()
            .flexible()
            .min_width(Length::ZERO)
            .flex_layout(Direction::Column)
            .child(main)
            .children(strip)
    }

    fn info(&self, details: &ExtensionDetails, cx: &Context<Self>) -> Stack<Identified> {
        let about = &details.about;
        let version = details
            .version
            .as_ref()
            .or(details.current_version.as_ref());
        let fact = |label: SharedString, value: AnyElement| {
            Stack::new(&self.style())
                .direction(Direction::Column)
                .gap(Space::S1)
                .child(
                    Stack::block(&self.style())
                        .text_style(TextStyle::FOOTNOTE)
                        .text_paint(Paint::FgMuted)
                        .child(label),
                )
                .child(value)
        };
        let text = |value: String| {
            Stack::block(&self.style())
                .min_width(Length::ZERO)
                .truncate()
                .child(value)
                .into_any_element()
        };
        let link = |id: &'static str, label: &'static str, url: &String| {
            let url = url.clone();
            self.button(
                id,
                label,
                move |view, _, _| {
                    if let Err(error) = crate::opener::open_url(&url, None) {
                        view.error = Some(error.to_string());
                    }
                },
                cx,
            )
            .child(IconGlyph::new(
                Icon::ArrowUpRight,
                self.metrics.icon_xs(),
                self.theme.fg_muted,
            ))
        };
        let links: Vec<_> = [
            about
                .homepage
                .as_ref()
                .map(|url| link("extension-homepage", tr_key!("Homepage"), url)),
            about
                .repository
                .as_ref()
                .map(|url| link("extension-repository", tr_key!("Repository"), url)),
        ]
        .into_iter()
        .flatten()
        .collect();
        self.card()
            .id("extension-info")
            .flex_layout(Direction::Column)
            .gap(Space::S6)
            .padding(Space::S7)
            .when_some(version, |info, version| {
                info.child(fact(tr!("Version"), text(version.clone())))
            })
            .when_some(about.downloads, |info, downloads| {
                info.child(fact(
                    tr!("Installs"),
                    text(super::cards::grouped(downloads)),
                ))
            })
            .when_some(about.author.clone(), |info, author| {
                info.child(fact(tr!("Author"), text(author)))
            })
            .when(!about.categories.is_empty(), |info| {
                info.child(fact(
                    tr!("Categories"),
                    Stack::new(&self.style())
                        .wrap(true)
                        .gap(Space::S3)
                        .children(
                            about
                                .categories
                                .iter()
                                .map(|category| self.badge(category.replace('-', " "), false)),
                        )
                        .into_any_element(),
                ))
            })
            .when(!links.is_empty(), |info| {
                info.child(
                    Stack::new(&self.style())
                        .wrap(true)
                        .gap(Space::S4)
                        .children(links),
                )
            })
    }

    fn update_section(
        &self,
        extension: &Extension,
        details: &ExtensionDetails,
        cx: &Context<Self>,
    ) -> Stack {
        let source = self.installed_from(&extension.name, cx);
        let removed = !self
            .model
            .upgrade()
            .is_some_and(|model| model.read(cx).extensions.registry.has_marketplace(&source));
        let available =
            marketplace::available_update(extension, &source, details).filter(|_| !removed);
        let owner = extension.name.clone();
        let checked = source.clone();
        let actions = Stack::new(&self.style())
            .wrap(true)
            .gap(Space::S4)
            .when(!removed, |actions| {
                actions.child(self.button(
                    "extension-check-update",
                    tr_key!("Check for updates"),
                    move |view, _, cx| {
                        marketplace::refresh();
                        view.details(checked.clone(), owner.clone(), cx);
                    },
                    cx,
                ))
            })
            .when(available.is_some(), |actions| {
                actions.child(self.button(
                    "extension-update",
                    tr_key!("Update"),
                    |view, _, cx| view.install(cx),
                    cx,
                ))
            });
        let message = if removed {
            tr!(
                "Add the %@ marketplace again to get updates for this extension.",
                source.to_string()
            )
        } else if let Some(version) = available {
            tr!("Version %@ is available.", version)
        } else if self.completed == Some(Mutation::Update) {
            tr!("Extension updated.")
        } else if details.current_version.is_some() {
            tr!("This extension is up to date.")
        } else {
            tr!("Check the marketplace for a newer version.")
        };
        let mut content = Stack::new(&self.style())
            .direction(Direction::Column)
            .gap(Space::S4)
            .text_paint(Paint::FgMuted)
            .child(accessibility::label("extension-update-status", message));
        if available.is_some() {
            let added: Vec<_> = details
                .permissions
                .iter()
                .flatten()
                .filter(|permission| !extension.manifest.permissions.contains(*permission))
                .map(String::as_str)
                .collect();
            if !added.is_empty() {
                content = content.child(accessibility::label(
                    "extension-update-permissions",
                    tr!(
                        "New permissions: %@. After updating, review the permissions and enable the extension again.",
                        added.join(", ")
                    ),
                ));
            }
        }
        self.section_with_actions(&tr!("Updates"), actions, content)
    }

    fn permissions_body(&self, details: &ExtensionDetails) -> Stack {
        let permissions = details.permissions.as_ref();
        let mut permission_tags = Stack::new(&self.style()).wrap(true).gap(Space::S4);
        for permission in permissions.into_iter().flatten() {
            permission_tags = permission_tags.child(
                self.badge(permission.clone(), false)
                    .id(SharedString::from(format!(
                        "extension-permission-{permission}"
                    )))
                    .role(runtime::Role::Label)
                    .value_only(permission.clone()),
            );
        }
        Stack::new(&self.style())
            .direction(Direction::Column)
            .gap(Space::S6)
            .child(permission_tags)
            .when_some(permissions_note(permissions), |body, note| {
                body.child(
                    Stack::block(&self.style())
                        .text_paint(Paint::FgMuted)
                        .child(accessibility::label("extension-permissions-note", note)),
                )
            })
            .child(
                Stack::block(&self.style())
                    .text_style(TextStyle::FOOTNOTE)
                    .text_paint(Paint::FgMuted)
                    .child(tr!(
                        "Commands and file or Git changes ask for permission when used."
                    )),
            )
    }
}
