use std::sync::Arc;

use muxy_app_core::qr::{QUIET_ZONE, QrCode};
use muxy_core::shortcuts::ShortcutId;
use muxy_ui::components::IconGlyph;
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{
    self, AnyElement, Context, FluentBuilder, FontWeight, IntoElement, SharedString, Window,
};
use muxy_ui::{
    Align, BorderWidth, ClickInfo, Cursor, Direction, Justify, Length, LiveRegion, Paint, Radius,
    Sides, Space, Stack, TextStyle, accessibility, controls,
};

use super::art::kit::units;
use super::art::{STORE_QR_MODULE, chord_text, key_caps};
use crate::l10n::tr;
use crate::model::AppModel;
use crate::model::onboarding::{APP_STORE_URL, Offer, OfferState, PLAY_STORE_URL, Step};

pub(super) fn body(
    step: Step,
    art_shown: bool,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> Stack {
    match step {
        Step::Welcome => welcome(model),
        Step::Server => server(model),
        Step::Projects => projects(model, cx),
        Step::Extensions => extensions(model, cx),
        Step::Agents => agents(model),
        Step::Composer => composer(model),
        Step::Remote => remote(model, cx),
        Step::Mobile => mobile(art_shown, model, cx),
        Step::Shortcuts => shortcuts(model),
    }
}

fn intro(title: SharedString, text: SharedString, model: &AppModel) -> Stack {
    Stack::new(&model.style())
        .direction(Direction::Column)
        .gap(Space::S4)
        .child(
            Stack::block(&model.style())
                .test_selector(|| "onboarding-title".into())
                .text_style(TextStyle::HERO.line_height(Length::scaled(30.0)))
                .text_style(TextStyle::default().weight(FontWeight::BOLD))
                .text_paint(Paint::Fg)
                .child(accessibility::label("onboarding-title", title)),
        )
        .child(
            Stack::block(&model.style())
                .text_style(TextStyle::EMPHASIS.line_height(Length::scaled(19.0)))
                .text_paint(Paint::FgMuted)
                .child(accessibility::label("onboarding-text", text)),
        )
}

fn column(model: &AppModel) -> Stack {
    Stack::new(&model.style())
        .direction(Direction::Column)
        .gap(Space::S8)
}

fn point(icon: Icon, title: SharedString, text: SharedString, model: &AppModel) -> Stack {
    let m = model.metrics;
    let theme = &model.theme;
    Stack::new(&model.style())
        .align(Align::Start)
        .gap(Space::S6)
        .child(
            Stack::new(&model.style())
                .align(Align::Center)
                .fixed()
                .justify(Justify::Center)
                .size(Length::scaled(28.0))
                .radius(Radius::MD)
                .background(Paint::AccentSoft)
                .child(IconGlyph::new(icon, m.icon_md(), theme.accent)),
        )
        .child(
            Stack::new(&model.style())
                .direction(Direction::Column)
                .flexible()
                .min_width(Length::ZERO)
                .gap(Space::S1)
                .child(
                    Stack::block(&model.style())
                        .text_style(TextStyle::BODY.weight(FontWeight::SEMIBOLD))
                        .text_paint(Paint::Fg)
                        .child(title),
                )
                .child(
                    Stack::block(&model.style())
                        .text_style(TextStyle::FOOTNOTE.line_height(Length::scaled(15.0)))
                        .text_paint(Paint::FgMuted)
                        .child(text),
                ),
        )
}

fn points(items: impl IntoIterator<Item = Stack>, model: &AppModel) -> Stack {
    Stack::new(&model.style())
        .direction(Direction::Column)
        .gap(Space::S7)
        .children(items)
}

fn confirmation(text: SharedString, model: &AppModel) -> Stack {
    let m = model.metrics;
    Stack::new(&model.style())
        .align(Align::Center)
        .gap(Space::S3)
        .min_width(Length::ZERO)
        .child(IconGlyph::new(
            Icon::CheckCircle,
            m.icon_md(),
            model.theme.diff_add,
        ))
        .child(
            Stack::block(&model.style())
                .min_width(Length::ZERO)
                .truncate()
                .text_style(TextStyle::FOOTNOTE)
                .text_paint(Paint::Fg)
                .child(text),
        )
}

fn problem(text: SharedString, model: &AppModel) -> AnyElement {
    Stack::block(&model.style())
        .id("onboarding-problem")
        .test_selector(|| "onboarding-problem".into())
        .text_style(TextStyle::FOOTNOTE.line_height(Length::scaled(15.0)))
        .text_paint(Paint::Danger)
        .label(text.clone())
        .live_region(LiveRegion::Assertive)
        .child(text)
        .into_any_element()
}

fn action(
    id: &'static str,
    button: controls::Button,
    model: &AppModel,
    on_click: impl Fn(&ClickInfo, &mut Window, &mut runtime::App) + 'static,
) -> impl IntoElement {
    let style = &model.style();
    Stack::block(style)
        .fixed()
        .test_selector(move || id.into())
        .child(
            button
                .target(style, format!("settings-button-{id}"))
                .on_activate(on_click),
        )
}

fn welcome(model: &AppModel) -> Stack {
    column(model)
        .child(intro(
            tr!("Welcome to Muxy"),
            tr!(
                "Terminals that keep running, organized around your projects. This short tour shows you around and sets up the essentials."
            ),
            model,
        ))
        .child(points(
            [
                point(
                    Icon::Puzzle,
                    tr!("Set up the essentials"),
                    tr!("Add a project and the extensions most people start with."),
                    model,
                ),
                point(
                    Icon::Sparkles,
                    tr!("See what makes it different"),
                    tr!("Background terminals, AI agents, remote servers, and your phone."),
                    model,
                ),
                point(
                    Icon::Clock,
                    tr!("About a minute"),
                    tr!("Skip whenever you like. You can replay it from the command palette."),
                    model,
                ),
            ],
            model,
        ))
}

fn server(model: &AppModel) -> Stack {
    column(model)
        .child(intro(
            tr!("Your terminals live on a server"),
            tr!(
                "A small background program, muxy-server, runs every terminal. This app, the muxy command, and your phone are all clients of it."
            ),
            model,
        ))
        .child(points(
            [
                point(
                    Icon::Minimize,
                    tr!("Quit whenever you like"),
                    tr!("Close the window or quit the app, and your terminals keep running."),
                    model,
                ),
                point(
                    Icon::Copy,
                    tr!("One terminal, any client"),
                    tr!("Open the same terminal from several apps at once."),
                    model,
                ),
                point(
                    Icon::Sparkles,
                    tr!("Nothing to manage"),
                    tr!("The server starts by itself when an app needs it."),
                    model,
                ),
            ],
            model,
        ))
}

fn projects(model: &AppModel, cx: &mut Context<AppModel>) -> Stack {
    let added = model
        .onboarding
        .tour
        .as_ref()
        .and_then(|tour| tour.added_project.clone());
    column(model)
        .child(intro(
            tr!("Everything starts with a project"),
            tr!(
                "A project is a folder with its own tabs, splits, and worktrees. Switch with a click, and everything is where you left it."
            ),
            model,
        ))
        .child(
            Stack::new(&model.style()).align(Align::Center)
                .gap(Space::S6)
                .child(action(
                    "onboarding-add-project",
                    controls::Button::secondary(&tr!("Add a Project…")),
                    model,
                    cx.listener(|model, _, window, cx| {
                        model.add_project_from_onboarding(window, cx);
                    }),
                ))
                .children(added.map(|name| confirmation(tr!("%@ added", name), model))),
        )
        .child(points(
            [
                point(
                    Icon::Palette,
                    tr!("Make it yours"),
                    tr!("Right-click a project to change its icon, color, or logo."),
                    model,
                ),
                point(
                    Icon::Branch,
                    tr!("Worktrees built in"),
                    tr!(
                        "Press %@ to give a branch its own tabs and terminals.",
                        chord_text(ShortcutId::NewWorktree, model).as_str()
                    ),
                    model,
                ),
                point(
                    Icon::LayoutSplit2x2,
                    tr!("Layouts you can share"),
                    tr!("Keep a layout in .muxy/layouts to reopen the same workspace."),
                    model,
                ),
            ],
            model,
        ))
}

fn extensions(model: &AppModel, cx: &mut Context<AppModel>) -> Stack {
    let unavailable = model
        .onboarding
        .offers
        .iter()
        .any(|offer| matches!(offer.state, OfferState::Unavailable(_)));
    let all_enabled = model
        .onboarding
        .offers
        .iter()
        .all(|offer| model.extensions.registry.enabled(offer.name).is_some());
    let to_install = model.offers_to_install();
    let installing = model.onboarding.installing();
    let label = if installing {
        tr!("Installing…")
    } else {
        tr!("Install & Enable")
    };
    let button = controls::Button::primary(&label).enabled(to_install > 0);
    column(model)
        .gap(Space::S7)
        .child(intro(
            tr!("Add the essentials"),
            tr!("Most people start with these two. Find more anytime in Settings → Extensions."),
            model,
        ))
        .child(
            Stack::new(&model.style())
                .direction(Direction::Column)
                .gap(Space::S4)
                .children(
                    (0..model.onboarding.offers.len()).map(|index| offer_card(index, model, cx)),
                ),
        )
        .child(
            Stack::block(&model.style())
                .text_style(TextStyle::CAPTION.line_height(Length::scaled(14.0)))
                .text_paint(Paint::FgMuted)
                .child(tr!(
                    "Commands and file or Git changes ask for permission when used."
                )),
        )
        .child(
            Stack::new(&model.style())
                .align(Align::Center)
                .gap(Space::S4)
                .when(!all_enabled, |row| {
                    row.child(action(
                        "onboarding-install",
                        button,
                        model,
                        cx.listener(|model, _, _, cx| model.install_offers(cx)),
                    ))
                })
                .when(unavailable, |row| {
                    row.child(action(
                        "onboarding-retry",
                        controls::Button::secondary(&tr!("Try Again")),
                        model,
                        cx.listener(|model, _, _, cx| model.retry_offers(cx)),
                    ))
                }),
        )
}

fn offer_card(index: usize, model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    let m = model.metrics;
    let theme = &model.theme;
    let Some(offer) = model.onboarding.offers.get(index) else {
        return muxy_ui::empty();
    };
    let name = offer.name;
    let (icon, title, summary) = if name == "files" {
        (
            Icon::Folder,
            tr!("Files"),
            tr!("Browse and open your project's files beside your terminals."),
        )
    } else {
        (
            Icon::Branch,
            tr!("Git"),
            tr!("Stage, commit, and manage pull requests in a Source Control panel."),
        )
    };
    let enabled = model.extensions.registry.enabled(name).is_some();
    let permissions = offer.details.as_ref().map(|details| {
        details.permissions.as_ref().map_or_else(
            || tr!("The marketplace did not list this extension's permissions."),
            |permissions| {
                if permissions.is_empty() {
                    tr!("No permissions requested.")
                } else {
                    let list = permissions
                        .iter()
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                        .join(" · ");
                    tr!("Asks for: %@", list)
                }
            },
        )
    });
    let trailing = offer_control(offer, &title, enabled, model, cx);
    let error = match &offer.state {
        OfferState::Failed(error) | OfferState::Unavailable(error) => Some(error.clone()),
        _ => None,
    };
    Stack::new(&model.style())
        .direction(Direction::Column)
        .test_selector(move || format!("onboarding-offer-card-{name}"))
        .gap(Space::S3)
        .padding(Space::S6)
        .radius(Radius::LG)
        .border_width(Sides::ALL, BorderWidth::Hairline)
        .border_paint(Paint::Border)
        .background(Paint::Sunken)
        .child(
            Stack::new(&model.style())
                .align(Align::Center)
                .gap(Space::S5)
                .child(IconGlyph::new(icon, m.icon_lg(), theme.accent))
                .child(
                    Stack::block(&model.style())
                        .flexible()
                        .min_width(Length::ZERO)
                        .text_style(TextStyle::EMPHASIS.weight(FontWeight::SEMIBOLD))
                        .text_paint(Paint::Fg)
                        .child(title),
                )
                .child(Stack::block(&model.style()).fixed().child(trailing)),
        )
        .child(
            Stack::block(&model.style())
                .text_style(TextStyle::FOOTNOTE.line_height(Length::scaled(15.0)))
                .text_paint(Paint::FgMuted)
                .child(summary),
        )
        .children(permissions.map(|permissions| {
            Stack::block(&model.style())
                .text_style(TextStyle::CAPTION.line_height(Length::scaled(14.0)))
                .text_paint(Paint::FgMuted)
                .child(permissions)
        }))
        .children(error.map(|error| problem(error.into(), model)))
        .into_any_element()
}

fn offer_control(
    offer: &Offer,
    title: &SharedString,
    enabled: bool,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let name = offer.name;
    if enabled {
        return confirmation(tr!("Enabled"), model).into_any_element();
    }
    let label = match offer.state {
        OfferState::Loading => tr!("Loading…"),
        OfferState::Queued => tr!("Waiting…"),
        OfferState::Installing => tr!("Installing…"),
        OfferState::Enabling => tr!("Enabling…"),
        _ => {
            let style = &model.style();
            return controls::checkbox(
                style,
                format!("checkbox-onboarding-offer-{name}"),
                &tr!("Install %@", title.as_str()),
                offer.selected,
                false,
                cx.listener(move |model, _, _, cx| model.toggle_offer(name, cx)),
            )
            .into_any_element();
        }
    };
    Stack::block(&model.style())
        .text_style(TextStyle::FOOTNOTE)
        .text_paint(Paint::FgMuted)
        .child(label)
        .into_any_element()
}

fn agents(model: &AppModel) -> Stack {
    column(model)
        .child(intro(
            tr!("Made for AI coding agents"),
            tr!(
                "Run Claude Code, Codex, Cursor, OpenCode, and more in any terminal. Muxy sees what each one is doing, with no setup."
            ),
            model,
        ))
        .child(points(
            [
                point(
                    Icon::Eye,
                    tr!("Working, waiting, or done"),
                    tr!("Tabs and projects show each agent's state, and waiting comes first."),
                    model,
                ),
                point(
                    Icon::Bell,
                    tr!("Know when you're needed"),
                    tr!("Get a notification when an agent needs you or finishes. Click it to jump right there."),
                    model,
                ),
                point(
                    Icon::Layout,
                    tr!("All of them at a glance"),
                    tr!(
                        "Press %@ for the agents panel, with every running agent in one list.",
                        chord_text(ShortcutId::ToggleAgentsPanel, model).as_str()
                    ),
                    model,
                ),
            ],
            model,
        ))
}

fn composer(model: &AppModel) -> Stack {
    column(model)
        .child(intro(
            tr!("Room to write"),
            tr!(
                "Press %@ to open the composer, a text box for long prompts and commands. It's made for talking to AI agents.",
                chord_text(ShortcutId::ToggleComposer, model).as_str()
            ),
            model,
        ))
        .child(points(
            [
                point(
                    Icon::File,
                    tr!("Files and images"),
                    tr!("Attach, drop, or paste them. Files go in as paths, and AI tools can read your images."),
                    model,
                ),
                point(
                    Icon::Columns,
                    tr!("Send it where it's needed"),
                    tr!("Send to the active terminal, or to every terminal you can see in the project."),
                    model,
                ),
                point(
                    Icon::Pencil,
                    tr!("Your draft stays"),
                    tr!("Each project keeps its own draft, even across restarts."),
                    model,
                ),
            ],
            model,
        ))
}

fn remote(model: &AppModel, cx: &mut Context<AppModel>) -> Stack {
    let added = model
        .onboarding
        .tour
        .as_ref()
        .and_then(|tour| tour.added_server.clone());
    column(model)
        .child(intro(
            tr!("Bring your servers in"),
            tr!(
                "Add a computer over SSH and its projects sit beside your local ones. Its terminals keep running when you disconnect."
            ),
            model,
        ))
        .child(
            Stack::new(&model.style()).align(Align::Center)
                .gap(Space::S6)
                .child(action(
                    "onboarding-add-server",
                    controls::Button::secondary(&tr!("Add a Server…")),
                    model,
                    cx.listener(|model, _, _, cx| model.add_server_from_onboarding(cx)),
                ))
                .children(added.map(|name| confirmation(tr!("%@ added", name), model))),
        )
        .child(points(
            [
                point(
                    Icon::Sparkles,
                    tr!("Little to set up"),
                    tr!("When a server lacks Muxy, the app offers to install it there."),
                    model,
                ),
                point(
                    Icon::Network,
                    tr!("No SSH? Pair instead"),
                    tr!("Another computer's Settings → Clients gives you a link to pair with."),
                    model,
                ),
                point(
                    Icon::RadioTower,
                    tr!("Find them later"),
                    tr!("The Servers section at the bottom of the sidebar manages every server."),
                    model,
                ),
            ],
            model,
        ))
}

fn mobile(art_shown: bool, model: &AppModel, cx: &mut Context<AppModel>) -> Stack {
    let tour = model.onboarding.tour.as_ref();
    let access = model.client_access();
    column(model)
        .gap(Space::S7)
        .child(intro(
            tr!("Take your terminals with you"),
            tr!(
                "Watch agents, answer their questions, and type from your phone. It connects straight to your computer, with no cloud and no account."
            ),
            model,
        ))
        .child(numbered("1", tr!("Get the app"), model))
        .child(
            Stack::new(&model.style())
                .gap(Space::S6)
                .child(store_code(
                    "onboarding-app-store",
                    tr!("App Store"),
                    APP_STORE_URL,
                    tour.and_then(|tour| tour.store_codes[0].clone()),
                    model,
                    cx,
                ))
                .child(store_code(
                    "onboarding-google-play",
                    tr!("Google Play"),
                    PLAY_STORE_URL,
                    tour.and_then(|tour| tour.store_codes[1].clone()),
                    model,
                    cx,
                )),
        )
        .child(numbered("2", tr!("Pair your phone"), model))
        .child(pairing_controls(model, cx))
        .children(access.error.clone().map(|error| problem(error.into(), model)))
        .children(
            access
                .pairing
                .as_ref()
                .filter(|pairing| !art_shown || pairing.qr().is_none())
                .map(|pairing| crate::views::clients::code(pairing.qr(), &model.style())),
        )
}

fn pairing_controls(model: &AppModel, cx: &mut Context<AppModel>) -> Stack {
    let tour = model.onboarding.tour.as_ref();
    let access = model.client_access();
    let column = Stack::new(&model.style())
        .direction(Direction::Column)
        .gap(Space::S4);
    if access.pairing.is_some() {
        return column
            .child(
                Stack::block(&model.style())
                    .text_style(TextStyle::FOOTNOTE.line_height(Length::scaled(15.0)))
                    .text_paint(Paint::FgMuted)
                    .child(tr!(
                        "Scan the code with the Muxy app. It works once and expires in 5 minutes."
                    )),
            )
            .child(Stack::new(&model.style()).child(action(
                "onboarding-cancel-pairing",
                controls::Button::secondary(&tr!("Cancel")),
                model,
                cx.listener(|model, _, _, cx| model.cancel_onboarding_pairing(cx)),
            )));
    }
    let paired = tour.and_then(|tour| tour.pair.paired.clone());
    let wanted = tour.is_some_and(|tour| tour.pair.wanted);
    let ready = model.client_access_available() && !access.busy && !wanted;
    let label = if paired.is_some() {
        tr!("Pair Another Phone")
    } else {
        tr!("Pair a Phone")
    };
    column
        .child(
            Stack::new(&model.style()).align(Align::Center)
                .gap(Space::S6)
                .child(action(
                    "onboarding-pair",
                    controls::Button::secondary(&label).enabled(ready),
                    model,
                    cx.listener(|model, _, _, cx| model.pair_phone_in_onboarding(cx)),
                ))
                .children(paired.map(|name| confirmation(tr!("Paired with %@", name), model))),
        )
        .child(
            Stack::block(&model.style())
                .text_style(TextStyle::CAPTION.line_height(Length::scaled(14.0)))
                .text_paint(Paint::FgMuted)
                .child(if model.client_access_available() {
                    tr!(
                        "This turns on Allow clients. A paired phone gets full terminal access; revoke it anytime in Settings → Clients."
                    )
                } else {
                    tr!("Connect to this computer's server to manage its clients.")
                }),
        )
}

fn numbered(number: &'static str, title: SharedString, model: &AppModel) -> Stack {
    Stack::new(&model.style())
        .align(Align::Center)
        .gap(Space::S4)
        .child(
            Stack::new(&model.style())
                .align(Align::Center)
                .fixed()
                .justify(Justify::Center)
                .size(Length::scaled(16.0))
                .radius(Radius::FULL)
                .background(Paint::AccentSoft)
                .text_style(TextStyle::CAPTION.weight(FontWeight::BOLD))
                .text_paint(Paint::Accent)
                .child(number),
        )
        .child(
            Stack::block(&model.style())
                .text_style(TextStyle::BODY.weight(FontWeight::SEMIBOLD))
                .text_paint(Paint::Fg)
                .child(title),
        )
}

fn store_code(
    id: &'static str,
    name: SharedString,
    url: &'static str,
    code: Option<Arc<QrCode>>,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> impl IntoElement {
    Stack::new(&model.style())
        .direction(Direction::Column)
        .id(id)
        .test_selector(move || id.into())
        .accessibility_id(id)
        .role(runtime::Role::Link)
        .label(name.clone())
        .align(Align::Center)
        .gap(Space::S3)
        .padding(Space::S4)
        .radius(Radius::LG)
        .border_width(Sides::ALL, BorderWidth::Hairline)
        .border_paint(Paint::Border)
        .cursor(Cursor::PointingHand)
        .hover(|style| style.background(Paint::Hover))
        .focused(|style| style.border_paint(Paint::Accent))
        .on_activate(cx.listener(move |_, _, _, cx| cx.open_url(url)))
        .children(code.map(|code| {
            let side = units(code.size() + 2 * QUIET_ZONE) * STORE_QR_MODULE;
            crate::views::clients::qr(&model.style(), code)
                .fixed()
                .size(Length::scaled(side))
        }))
        .child(
            Stack::block(&model.style())
                .text_style(TextStyle::CAPTION)
                .text_paint(Paint::FgMuted)
                .child(name),
        )
}

fn shortcuts(model: &AppModel) -> Stack {
    let rows = [
        (ShortcutId::ToggleCommandPalette, tr!("Command palette")),
        (ShortcutId::AddProject, tr!("Add a project")),
        (ShortcutId::NewTab, tr!("New tab")),
        (ShortcutId::SplitRight, tr!("Split right")),
        (ShortcutId::SplitDown, tr!("Split down")),
        (ShortcutId::ToggleSidebar, tr!("Show or hide the sidebar")),
        (ShortcutId::ToggleAgentsPanel, tr!("Agents panel")),
        (ShortcutId::ToggleComposer, tr!("Composer")),
        (ShortcutId::OpenSettings, tr!("Settings")),
    ];
    column(model)
        .gap(Space::S7)
        .child(intro(
            tr!("A few keys to remember"),
            tr!(
                "Everything else is in the command palette. Change any shortcut in Settings → Keyboard."
            ),
            model,
        ))
        .child(
            Stack::new(&model.style()).direction(Direction::Column)
                .gap(Space::S2)
                .children(rows.into_iter().map(|(id, label)| {
                    shortcut_row(id, label, model)
                })),
        )
}

fn shortcut_row(id: ShortcutId, label: SharedString, model: &AppModel) -> Stack {
    Stack::new(&model.style())
        .align(Align::Center)
        .justify(Justify::SpaceBetween)
        .gap(Space::S6)
        .height(Length::scaled(28.0))
        .child(
            Stack::block(&model.style())
                .min_width(Length::ZERO)
                .truncate()
                .text_style(TextStyle::BODY)
                .text_paint(Paint::Fg)
                .child(label),
        )
        .child(Stack::new(&model.style()).fixed().gap(Space::S1).children(
            key_caps(id, model).into_iter().map(|cap| {
                Stack::new(&model.style())
                    .align(Align::Center)
                    .justify(Justify::Center)
                    .min_width(Length::scaled(20.0))
                    .height(Length::scaled(20.0))
                    .padding_on(Sides::HORIZONTAL, Space::S2)
                    .radius(Radius::SM)
                    .border_width(Sides::ALL, BorderWidth::Hairline)
                    .border_paint(Paint::Border)
                    .background(Paint::Sunken)
                    .text_style(TextStyle::FOOTNOTE)
                    .text_paint(Paint::FgMuted)
                    .child(cap)
            }),
        ))
}
