use muxy_app_core::browser::SearchEngine;
use muxy_core::capability::Feature;
use muxy_ui::controls::{self, Choice, Style};
use muxy_ui::runtime::{self, AnyElement, Context, FluentBuilder, Focusable, IntoElement, Window};
use muxy_ui::{Align, Direction, Justify, Length, Paint, Radius, Sides, Space, Stack, TextStyle};

use super::{Category, SettingsEvent, SettingsView, Snapshot, fields};
use crate::l10n::tr;
use crate::model::preferences::{BrowserChange, Change};

#[derive(Clone, Debug)]
pub(crate) struct Profile {
    pub id: String,
    pub name: String,
    pub default: bool,
}

pub(super) fn supported(snapshot: &Snapshot) -> bool {
    snapshot.capabilities.supports(Feature::BrowserPanes)
}

pub(super) fn rows(view: &SettingsView, cx: &mut Context<SettingsView>) -> Vec<AnyElement> {
    let mut rows = Vec::new();
    let reason = view.snapshot.capabilities.reason(Feature::BrowserPanes);
    for field in fields::matching(view, Category::Browser) {
        if let Some(reason) = &reason {
            rows.push(view.note(reason, false).into_any_element());
            break;
        }
        rows.push(field.row(view, cx));
        if field.setting.id == "browser-enabled" && !view.snapshot.settings.browser.enabled {
            rows.push(view.note(&tr!(
                "The built-in browser is off. Browser tabs and browser commands are disabled, and terminal links open in your system browser."
            ), false).into_any_element());
        }
    }
    rows
}

pub(super) fn engine(view: &SettingsView, cx: &mut Context<SettingsView>) -> AnyElement {
    let settings = &view.snapshot.settings.browser;
    let choices: Vec<_> = SearchEngine::ALL
        .iter()
        .map(|engine| Choice::new(engine_id(*engine), engine.name()))
        .collect();
    controls::segmented(
        &view.layout_style(),
        controls::ControlSize::Medium,
        "browser-search-engine",
        &tr!("Search engine"),
        &choices,
        engine_id(settings.search_engine),
        cx.listener(|_, selected: &runtime::SharedString, _, cx| {
            if let Some(engine) = SearchEngine::ALL
                .into_iter()
                .find(|engine| engine_id(*engine) == selected.as_ref())
            {
                cx.emit(SettingsEvent::Change(Change::Browser(
                    BrowserChange::SearchEngine(engine),
                )));
            }
        }),
    )
    .max_height(view.metrics.control_medium())
    .into_any_element()
}

fn engine_id(engine: SearchEngine) -> &'static str {
    match engine {
        SearchEngine::Google => "google",
        SearchEngine::DuckDuckGo => "duckduckgo",
        SearchEngine::Bing => "bing",
        SearchEngine::Brave => "brave",
        SearchEngine::Startpage => "startpage",
    }
}

pub(super) fn profiles(view: &SettingsView, cx: &mut Context<SettingsView>) -> AnyElement {
    let name = view.fields["browser-profile-name"]
        .read(cx)
        .text()
        .trim()
        .to_owned();
    let mut list = Stack::new(&view.layout_style())
        .direction(Direction::Column)
        .gap(Space::S3)
        .width(Length::FULL);
    for profile in &view.snapshot.browser_profiles {
        list = list.child(profile_row(view, profile, cx));
    }
    let added = name.clone();
    list.child(
        Stack::new(&view.layout_style())
            .align(Align::Center)
            .wrap(true)
            .gap(Space::S4)
            .padding_on(Sides::TOP, Space::S2)
            .child(view.field("browser-profile-name"))
            .child(
                controls::Button::new(
                    &view.layout_style(),
                    "settings-button-browser-add-profile",
                    &tr!("Add Profile"),
                )
                .test_selector(|| "settings-add-browser-profile".into())
                .on_activate(cx.listener(move |view, _, window, cx| {
                    if added.is_empty() {
                        view.fields["browser-profile-name"]
                            .focus_handle(cx)
                            .focus(window, cx);
                    }
                    view.clear_browser_profile_name(cx);
                    cx.emit(SettingsEvent::Change(Change::Browser(
                        BrowserChange::AddProfile(added.clone()),
                    )));
                })),
            ),
    )
    .when_some(view.errors.get("browser-profile-name"), |list, error| {
        list.child(super::announced_error(
            view.note(error, true),
            "browser-profile-name",
            error,
        ))
    })
    .child(view.note(&tr!(
        "Each profile keeps its own cookies, cache, history, and logins. Pick a profile per tab from the browser toolbar."
    ), false))
    .into_any_element()
}

fn profile_row(
    view: &SettingsView,
    profile: &Profile,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let id = profile.id.clone();
    let mut buttons = Stack::new(&view.layout_style()).wrap(true).gap(Space::S3);
    if !profile.default {
        let chosen = id.clone();
        buttons = buttons.child(
            controls::Button::new(
                &view.layout_style(),
                format!("settings-button-browser-default-{id}"),
                &tr!("Make Default"),
            )
            .named(&tr!("Make %@ Default", &profile.name))
            .on_activate(cx.listener(move |_, _, _, cx| {
                cx.emit(SettingsEvent::Change(Change::Browser(
                    BrowserChange::DefaultProfile(chosen.clone()),
                )));
            })),
        );
    }
    let (renamed, current) = (id.clone(), profile.name.clone());
    buttons = buttons.child(
        controls::Button::new(
            &view.layout_style(),
            format!("settings-button-browser-rename-{id}"),
            &tr!("Rename…"),
        )
        .named(&tr!("Rename %@", &profile.name))
        .on_activate(cx.listener(move |view, _, window, cx| {
            rename(renamed.clone(), current.clone(), &view.style(), window, cx);
        })),
    );
    let (cleared, label) = (id.clone(), profile.name.clone());
    buttons = buttons.child(
        controls::Button::new(
            &view.layout_style(),
            format!("settings-button-browser-clear-{id}"),
            &tr!("Clear Data"),
        )
        .named(&tr!("Clear Data for %@", &profile.name))
        .on_activate(cx.listener(move |settings, _, window, cx| {
            confirm(
                BrowserChange::ClearProfile(cleared.clone()),
                &tr!("Clear data for “%@”?", &label),
                &tr!(
                    "This signs out and removes all cookies, cache, history, and logins for this profile, including imported ones."
                ),
                &tr!("Clear Data"),
                settings.style(),
                window,
                cx,
            );
        })),
    );
    if !profile.default {
        let (deleted, label) = (id.clone(), profile.name.clone());
        buttons = buttons.child(
            controls::Button::new(
                &view.layout_style(),
                format!("settings-button-browser-delete-{id}"),
                &tr!("Delete"),
            )
            .named(&tr!("Delete %@", &profile.name))
            .on_activate(cx.listener(move |settings, _, window, cx| {
                confirm(
                    BrowserChange::DeleteProfile(deleted.clone()),
                    &tr!("Delete “%@”?", &label),
                    &tr!(
                        "This permanently deletes the profile's cookies, history, and browsing data. Its tabs use the default profile."
                    ),
                    &tr!("Delete"),
                    settings.style(),
                    window,
                    cx,
                );
            })),
        );
    }
    Stack::new(&view.layout_style())
        .align(Align::Center)
        .wrap(true)
        .justify(Justify::SpaceBetween)
        .gap(Space::S4)
        .child(profile_title(view, profile))
        .child(buttons)
        .into_any_element()
}

fn profile_title(view: &SettingsView, profile: &Profile) -> Stack {
    let id = &profile.id;
    let gap = Space::px(f32::from(view.layout_metrics.spacing3()));
    Stack::new(&view.style())
        .align(Align::Center)
        .gap(gap)
        .text_style(TextStyle::BODY)
        .child(muxy_ui::accessibility::label(
            runtime::SharedString::from(format!("browser-profile-{id}")),
            profile.name.clone(),
        ))
        .when(profile.default, |row| {
            row.child(
                Stack::block(&view.style())
                    .padding_on(Sides::HORIZONTAL, gap)
                    .radius(Radius::SM)
                    .background(Paint::Surface)
                    .text_style(TextStyle::CAPTION)
                    .text_paint(Paint::Fg)
                    .child(muxy_ui::accessibility::label(
                        runtime::SharedString::from(format!("browser-profile-default-{id}")),
                        tr!("Default"),
                    )),
            )
        })
}

pub(super) fn sources(view: &SettingsView, cx: &mut Context<SettingsView>) -> AnyElement {
    let mut list = Stack::new(&view.layout_style())
        .direction(Direction::Column)
        .gap(Space::S3)
        .width(Length::FULL);
    if view.snapshot.browser_sources.is_empty() {
        return list
            .child(view.readable_note(
                "browser-no-sources",
                &tr!("No other browsers were found on this computer."),
            ))
            .into_any_element();
    }
    for (index, (source, has_cookies)) in view.snapshot.browser_sources.iter().enumerate() {
        let mut buttons = Stack::new(&view.layout_style()).wrap(true).gap(Space::S3);
        let kinds = [(false, tr!("History & Bookmarks")), (true, tr!("Cookies"))];
        for (cookies, label) in kinds
            .into_iter()
            .filter(|(cookies, _)| !cookies || *has_cookies)
        {
            buttons = buttons.child(
                controls::Button::new(
                    &view.layout_style(),
                    format!("settings-button-browser-import-{index}-{cookies}"),
                    &label,
                )
                .named(&tr!("Import %@ from %@", &label, source))
                .on_activate(cx.listener(move |_, _, _, cx| {
                    cx.emit(SettingsEvent::Change(Change::Browser(
                        BrowserChange::Import {
                            source: index,
                            cookies,
                        },
                    )));
                })),
            );
        }
        list = list.child(
            Stack::new(&view.layout_style())
                .align(Align::Center)
                .wrap(true)
                .justify(Justify::SpaceBetween)
                .gap(Space::S4)
                .child(
                    Stack::block(&view.style())
                        .text_style(TextStyle::BODY)
                        .child(source.clone()),
                )
                .child(buttons),
        );
    }
    list.child(view.note(&tr!(
        "Imports go into the default profile. Cookies bring your sign-ins; macOS may ask to allow access to the browser's key."
    ), false))
        .into_any_element()
}

impl SettingsView {
    fn clear_browser_profile_name(&mut self, cx: &mut Context<Self>) {
        self.dirty.remove("browser-profile-name");
        self.fields["browser-profile-name"].update(cx, |input, cx| input.set_text("", cx));
    }
}

fn rename(
    profile: String,
    current: String,
    style: &Style,
    window: &mut Window,
    cx: &mut Context<SettingsView>,
) {
    let (rename, cancel) = (tr!("Rename").to_string(), tr!("Cancel").to_string());
    let options = muxy_ui::dialog::DialogOptions {
        title: tr!("Rename “%@”", &current).to_string(),
        message: tr!("Enter a new name for this browser profile.").to_string(),
        buttons: if cfg!(target_os = "macos") {
            vec![rename.clone(), cancel.clone()]
        } else {
            vec![cancel.clone(), rename.clone()]
        },
        default_button: Some(rename),
        cancel_button: Some(cancel),
        input: Some((current.clone(), tr!("Profile name").to_string())),
        style: String::new(),
    };
    let (sender, receiver) = async_channel::bounded(1);
    let dialog = muxy_ui::dialog::present(window, cx, options, style, move |value| {
        let _ = sender.try_send(value);
    });
    let dialog = match dialog {
        Ok(dialog) => dialog,
        Err(error) => {
            cx.emit(SettingsEvent::Fail(error.to_string()));
            return;
        }
    };
    cx.spawn(async move |view, cx| {
        let answer = receiver.recv().await.ok().flatten();
        drop(dialog);
        let Some(name) = answer.map(|name| name.trim().to_owned()) else {
            return;
        };
        if name.is_empty() || name == current {
            return;
        }
        let _ = view.update(cx, |_, cx| {
            cx.emit(SettingsEvent::Change(Change::Browser(
                BrowserChange::RenameProfile(profile, name),
            )));
        });
    })
    .detach();
}

fn confirm(
    change: BrowserChange,
    title: &str,
    message: &str,
    label: &str,
    style: Style,
    window: &mut Window,
    cx: &mut Context<SettingsView>,
) {
    let (title, message, label) = (title.to_owned(), message.to_owned(), label.to_owned());
    let parent = muxy_ui::dialog::Parent::new(window.window_handle(), style);
    cx.spawn(async move |view, cx| {
        let question = muxy_ui::dialog::Question::Confirm {
            title: &title,
            message: &message,
            confirm: &label,
            checkbox: None,
            role: muxy_ui::dialog::ConfirmRole::Destructive,
        };
        let answer = muxy_ui::dialog::ask(&parent, question, cx).await;
        let _ = view.update(cx, |_, cx| match answer {
            Ok(Some(_)) => cx.emit(SettingsEvent::Change(Change::Browser(change))),
            Ok(None) => {}
            Err(error) => cx.emit(SettingsEvent::Fail(error.to_string())),
        });
    })
    .detach();
}
