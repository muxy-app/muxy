use super::super::{EditError, Msg};
#[cfg(target_os = "macos")]
use super::macos::installed_browsers;
use super::{
    Action, Colors, Desktop, El, Icon, Id, Kit, Metrics, PaneId, TextEdit, TextInput, Then, Tx,
    browser, change, col, dispatch, perform, profile, row, save, tr, transact,
};
use muxy_desktop_core::opener;
use muxy_ui_next::{Button, ButtonKind, FindBar, FindEvent, Text, Tooltip};
#[cfg(target_os = "linux")]
use opener::linux::installed_browsers;
use rune::{Key, PopupItem, PopupMenu, el, text};
use std::sync::atomic::{AtomicU64, Ordering};

#[allow(
    clippy::struct_excessive_bools,
    reason = "Independent loading, find, focus and selection states"
)]
#[derive(Default)]
pub(super) struct Controls {
    pub token: u64,
    pub saved: Option<String>,
    pub profile: Option<polybrowser::Profile>,
    pub address: TextEdit,
    pub editing: bool,
    address_width: f32,
    pub finding: bool,
    query: TextEdit,
    missed: bool,
    pub loading: bool,
    pub progress: f64,
    pub loads: u64,
    pub error: Option<(String, String)>,
    pub zoom: f64,
    pub picking: bool,
    pub clicked: Option<std::time::Instant>,
    entries: Vec<polybrowser::HistoryEntry>,
    selected: Option<usize>,
}
impl Controls {
    pub(super) fn new(d: &Desktop, b: &browser::BrowserPane) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            token: NEXT.fetch_add(1, Ordering::Relaxed),
            saved: b.profile.clone(),
            profile: profile(d, b).ok(),
            address: TextEdit::new(b.url.as_deref().unwrap_or_default()),
            zoom: 1.,
            ..Self::default()
        }
    }
    fn suggest(&mut self, query: &str) {
        use polybrowser::{HistoryOrder, HistoryQuery};
        let mut request = HistoryQuery::new().limit(8);
        if !query.trim().is_empty() {
            request = request.text(query.trim()).order(HistoryOrder::MostVisited);
        }
        self.selected = None;
        self.entries = self
            .profile
            .as_ref()
            .and_then(|p| p.history().ok()?.entries(&request).ok())
            .unwrap_or_default();
    }
}

fn controls(d: &mut Desktop, id: PaneId) -> &mut Controls {
    d.pages.controls.entry(id).or_default()
}

pub(super) fn initial_focus(d: &mut Desktop, id: PaneId, tx: &mut Tx) -> bool {
    if d.model
        .browsers
        .get_mut(&id)
        .is_some_and(|i| std::mem::take(&mut i.focus))
    {
        focus(d, tx, id);
        return true;
    }
    false
}

pub(super) fn focus(d: &mut Desktop, tx: &mut Tx, id: PaneId) {
    let address = &mut controls(d, id).address;
    address.set_selection(0, address.text.len());
    tx.focus_when_shown(format!("address-{id}"), false);
}

fn submit(d: &mut Desktop, id: PaneId, input: &str, tx: &mut Tx) {
    if let Some(url) = d.model.settings.browser.resolve(input)
        && browser::engine_loads(&url)
    {
        save(d, id, url, tx);
        perform(d, id, Action::Load, tx);
    }
    tx.focus(format!("pane-{id}"), false);
}

fn address(id: PaneId, c: &Controls, k: &Kit, icon: Option<&rune::Pixels>) -> El {
    let m = k.ext::<Metrics>();
    let glyph = icon.filter(|_| !c.editing).map_or_else(
        || Icon::Globe.glyph(m.icon_sm(), k.c.text_faint),
        |p| el().size(m.icon_md(), m.icon_md()).pixels(p),
    );
    let input = TextInput::new(
        format!("address-{id}"),
        &c.address,
        move |d: &mut Desktop| &mut controls(d, id).address,
    )
    .label(tr!("Search or enter address"))
    .placeholder(tr!("Search or enter address"))
    .inline_search()
    .on_change(move |d, _| {
        let c = controls(d, id);
        c.suggest(&c.address.text.clone());
    })
    .on_submit(move |d, tx| {
        let c = controls(d, id);
        let input = c
            .selected
            .and_then(|i| c.entries.get(i))
            .map_or(&c.address.text, |e| &e.url)
            .clone();
        submit(d, id, &input, tx);
    })
    .on_cancel(move |_, tx| tx.focus(format!("pane-{id}"), false))
    .build(k)
    .grow(1.)
    .min_w(0.)
    .on_focus_within_change(move |d: &mut Desktop, on, tx| {
        let win = super::Win::key(tx.window_key());
        if on && d.model.active(win) != Some(id) {
            dispatch(d, Msg::Tab(win, crate::state::tabs::TabCmd::Focus(id)), tx);
            focus(d, tx, id);
        }
        let url = super::url_for(&d.model, id);
        if let Some(c) = d.pages.controls.get_mut(&id) {
            c.editing = on;
            if on {
                c.address.set_selection(0, c.address.text.len());
                c.suggest("");
            } else {
                c.address = TextEdit::new(url);
                c.entries.clear();
                c.selected = None;
            }
        }
    })
    .on_key_preview(move |d: &mut Desktop, e, _| {
        let c = controls(d, id);
        let n = c.entries.len();
        if n == 0 || e.mods != rune::Mods::NONE || !matches!(e.key, Key::Up | Key::Down) {
            return false;
        }
        c.selected = Some(if e.key == Key::Down {
            c.selected.map_or(0, |i| (i + 1) % n)
        } else {
            (c.selected.unwrap_or(0) + n - 1) % n
        });
        true
    });
    row()
        .key(format!("location-{id}"))
        .on_layout(move |d: &mut Desktop, [_, _, width, _]| {
            if let Some(c) = d.pages.controls.get_mut(&id) {
                c.address_width = width;
            }
        })
        .min_w(0.)
        .grow(1.)
        .flex_basis(0.)
        .items_center()
        .gap(m.space_6())
        .h(m.control_medium())
        .px(m.space_8())
        .radius(k.radius.md)
        .fill(k.c.bg_base)
        .border(
            m.stroke(),
            if c.editing {
                k.c.bg_accent
            } else {
                k.c.border_base
            },
        )
        .child(glyph)
        .child(input)
}

#[allow(clippy::cast_possible_truncation)]
pub(super) fn build(body: El, d: &Desktop, id: PaneId, c: &Controls, k: &Kit) -> El {
    let m = k.ext::<Metrics>();
    let info = d.model.browsers.get(&id);
    let [back, forward] = info.map_or([false; 2], |i| i.history);
    let nav = |icon, name: &str, key: Option<Id>, enabled| {
        let button = Button::toolbar(k, icon, name, m.control_medium(), m.icon_md());
        let hint = key
            .and_then(|key| d.model.settings.keymap.chord(key))
            .map_or("", |s| s.as_str());
        let button = Tooltip::new(name).shortcut(hint).build(button).on_press(
            move |d: &mut Desktop, tx: &mut Tx| {
                perform(d, id, key.map_or(Action::Stop, Action::Key), tx);
            },
        );
        if enabled {
            button
        } else {
            button
                .disabled(true)
                .inert()
                .layer_opacity(muxy_ui_next::theme::NAV_DISABLED)
        }
    };
    let bar = row()
        .role("group")
        .label(tr!("Browser"))
        .w_full()
        .h(m.control_large() + m.space_4())
        .px(m.space_6())
        .gap(m.space_4())
        .items_center()
        .fill(k.ext::<Colors>().surface)
        .border_sides([0., 0., m.stroke(), 0.], k.c.border_base)
        .child(nav(
            Icon::ChevronLeft,
            &tr!("Back"),
            Some(Id::BrowserBack),
            back,
        ))
        .child(nav(
            Icon::ChevronRight,
            &tr!("Forward"),
            Some(Id::BrowserForward),
            forward,
        ))
        .child(if c.loading {
            nav(Icon::X, &tr!("Stop"), None, true)
        } else {
            nav(
                Icon::RotateCw,
                &tr!("Reload"),
                Some(Id::BrowserReload),
                true,
            )
        })
        .child(address(id, c, k, info.and_then(|i| i.icon.as_ref())));
    let bar = actions(bar, d, id, c, k);
    let fraction = c.progress.clamp(0.05, 1.) as f32;
    let mut progress = el().h(m.space_2()).w_full();
    if c.loading && c.progress < 1. {
        progress = progress.child(el().w_frac(fraction).h_full().fill(k.c.bg_accent));
    }
    let mut body = body.key_context("Browser").child(bar).child(progress);
    if c.finding {
        let keys = [Id::FindPrevious, Id::FindNext, Id::TerminalCloseFind].map(|key| {
            d.model
                .settings
                .keymap
                .binding(key.name())
                .map_or("", |s| s.as_str())
        });
        let findbar = FindBar {
            key: format!("find-page-{id}"),
            name: &tr!("Find in page…"),
            counter: if c.missed {
                tr!("No matches").into()
            } else {
                String::new()
            },
            options: None,
            shortcuts: keys,
        };
        body = body.child(findbar.build(
            k,
            &c.query,
            move |d: &mut Desktop| &mut controls(d, id).query,
            move |d, e, tx| find(d, id, e, tx),
        ));
    }
    body
}

fn blank(d: &Desktop, id: PaneId) -> bool {
    d.model.state.browser(id).is_none_or(|b| b.url.is_none())
}

pub(super) fn cover(mut body: El, d: &Desktop, id: PaneId, c: &Controls, k: &Kit) -> El {
    let m = k.ext::<Metrics>();
    if c.error.is_some() || blank(d, id) && !c.loading {
        let top = m.control_large() + m.space_6() + if c.finding { m.panel_header() } else { 0. };
        let mut page = col()
            .absolute(0., top)
            .w_full()
            .h_full()
            .pb(top)
            .center()
            .gap(m.space_8())
            .fill(k.c.bg_base);
        if let Some((url, error)) = &c.error {
            page = page
                .child(Icon::TriangleAlert.glyph(m.icon_xxl(), k.c.warning.fg))
                .child(Text::Title.truncated(k, tr!("This page can't be opened")))
                .child(Text::Body.truncated(k, error).color(k.c.text_muted))
                .child(Text::Caption.truncated(k, url).color(k.c.text_faint))
                .child(
                    Button::new(ButtonKind::Primary, tr!("Try Again"))
                        .build(k)
                        .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                            perform(d, id, Action::Key(Id::BrowserReload), tx);
                        }),
                );
        } else {
            page = page
                .child(Icon::Globe.glyph(m.icon_xxl(), k.c.text_muted))
                .child(Text::Title.truncated(k, tr!("New Tab")))
                .child(
                    Text::Body
                        .truncated(
                            k,
                            tr!(
                                "Search with %@ or enter a website address.",
                                d.model.settings.browser.search_engine.name()
                            ),
                        )
                        .color(k.c.text_muted),
                )
                .child(
                    row()
                        .role("button")
                        .w(m.panel_width())
                        .h(m.control_large())
                        .px(m.space_10())
                        .items_center()
                        .justify_between()
                        .radius(k.radius.md)
                        .border(m.stroke(), k.c.border_base)
                        .fill(k.ext::<Colors>().surface)
                        .child(
                            text(tr!("Search or enter address"))
                                .font(k.ty.body)
                                .color(k.c.text_faint),
                        )
                        .child(text("⌘L").font(k.ty.body).color(k.c.text_faint))
                        .on_press(move |d: &mut Desktop, tx: &mut Tx| focus(d, tx, id)),
                );
        }
        body = body.child(page);
    }
    history(body, id, c, k)
}
fn history(mut body: El, id: PaneId, c: &Controls, k: &Kit) -> El {
    let m = k.ext::<Metrics>();
    if c.editing && !c.entries.is_empty() {
        let mut menu = col()
            .role("group")
            .label(tr!("Suggestions"))
            .anchored(
                format!("location-{id}"),
                rune::Side::Bottom,
                rune::Align::Start,
                m.stroke(),
            )
            .w(c.address_width)
            .max_h(m.picker_compact_height())
            .scroll(rune::ScrollSpec::default())
            .padding(m.space_4())
            .fill(k.c.layer_01)
            .border(m.stroke(), k.c.border_base)
            .radius(k.radius.md);
        for (i, e) in c.entries.iter().enumerate() {
            let url = e.url.clone();
            let mut item = col()
                .role("button")
                .label(e.title.as_ref().unwrap_or(&url))
                .px(m.space_8())
                .py(m.space_4())
                .radius(k.radius.sm)
                .hover_fill(k.c.hover);
            if Some(i) == c.selected {
                item = item.fill(k.ext::<Colors>().accent_soft);
            }
            if let Some(title) = &e.title {
                item = item.child(
                    Text::Body
                        .truncated(k, title)
                        .font(Text::Body.style(k).lh(m.space_14())),
                );
            }
            menu = menu.child(
                item.child(
                    Text::Caption
                        .truncated(k, &url)
                        .font(Text::Caption.style(k).lh(m.space_13()))
                        .color(k.c.text_muted),
                )
                .on_press(move |d: &mut Desktop, tx: &mut Tx| submit(d, id, &url, tx)),
            );
        }
        body = body.child(k.elevate(menu, &k.elevation.overlay));
    }
    body
}

pub(super) fn find(d: &mut Desktop, id: PaneId, e: FindEvent, tx: &mut Tx) {
    let c = controls(d, id);
    c.missed = false;
    if matches!(e, FindEvent::Close) {
        c.finding = false;
        tx.focus(format!("pane-{id}"), false);
    }
    let (token, query) = (
        c.token,
        if c.finding {
            c.query.text.clone()
        } else {
            String::new()
        },
    );
    let Some(page) = d.pages.hosts.get(&id) else {
        return;
    };
    if query.is_empty() {
        let _ = page.action(Some(Id::Find), 1.);
        return;
    }
    let Some(h) = d.runner.handle.clone() else {
        return;
    };
    let options = polybrowser::FindOptions {
        backwards: matches!(e, FindEvent::Step(true)),
        ..Default::default()
    };
    let _ = page.with_browser(move |b| {
        b.find(
            &query.clone(),
            options,
            Box::new(move |result: polybrowser::Result<bool>| {
                h.update(move |d, _| {
                    if let Some(c) = d
                        .pages
                        .controls
                        .get_mut(&id)
                        .filter(|c| c.token == token && c.query.text == query)
                    {
                        c.missed = !result.unwrap_or(false);
                    }
                });
            }),
        )
    });
}

fn profiles(d: &Desktop, id: PaneId, tx: &mut Tx) {
    let Ok(list) = d.model.profiles().and_then(|p| p.list()) else {
        return;
    };
    let current = d.pages.controls[&id]
        .profile
        .as_ref()
        .map(polybrowser::Profile::id);
    let menu =
        PopupMenu::new()
            .items(list.iter().map(|p| {
                PopupItem::new(p.id().to_string(), p.name()).checked(Some(p.id()) == current)
            }))
            .separator()
            .item(PopupItem::new("manage", tr!("Manage Profiles…")));
    muxy_ui_next::Menu::popup(
        tx,
        menu,
        format!("profile-{id}"),
        move |d: &mut Desktop, key, tx| {
            let Some(key) = key.map(str::to_string) else {
                return;
            };
            dispatch(
                d,
                change(move |s, out| {
                    if key == "manage" {
                        s.open_settings(Some(Id::BrowserFocusAddress), out);
                    } else if s.profile(Some(&key)).is_ok() {
                        transact(out, Then::Changed, move |s| {
                            s.set_browser_profile(id, Some(key)).map(drop)
                        });
                    }
                }),
                tx,
            );
        },
    );
}

fn external(d: &Desktop, id: PaneId, tx: &mut Tx) {
    let url = d.model.state.browser(id).and_then(|b| b.url.clone());
    let apps = opener::web_browsers(installed_browsers);
    let item = |key: String, title: &str| PopupItem::new(key, title).enabled(url.is_some());
    let menu = PopupMenu::new()
        .item(item("default".into(), &tr!("Open in Default Browser")))
        .separator()
        .items(
            apps.iter()
                .enumerate()
                .map(|(i, a)| item(i.to_string(), &a.name)),
        );
    muxy_ui_next::Menu::popup(
        tx,
        menu,
        format!("external-{id}"),
        move |d: &mut Desktop, key, tx| {
            if let (Some(key), Some(url)) = (key, url) {
                let app = key
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| apps.get(i))
                    .map(|a| a.path.clone());
                launch(d, tx, url, app);
            }
        },
    );
}

pub(super) fn launch(d: &mut Desktop, tx: &mut Tx, url: String, app: Option<std::path::PathBuf>) {
    let Some(handle) = d.runner.handle.clone().filter(|_| !rune::is_headless()) else {
        return;
    };
    if let Err(e) = rune::task::spawn_background("open-browser", move || {
        if let Err(e) = opener::open_url(&url, app.as_deref()) {
            crate::desktop::post(&handle, Msg::EditFailed(EditError::Change(e.to_string())));
        }
    }) {
        dispatch(d, Msg::EditFailed(EditError::Change(e.to_string())), tx);
    }
}

fn pick_element(d: &mut Desktop, id: PaneId, accent: &str, tx: &mut Tx) {
    let Some(h) = d.runner.handle.clone() else {
        return;
    };
    let c = controls(d, id);
    c.picking = !c.picking;
    let (token, loads) = (c.token, c.loads);
    let body = if c.picking {
        browser::automation::element_picker_script(accent)
    } else {
        browser::automation::CANCEL_ELEMENT_PICKER.into()
    };
    tx.focus(format!("pane-{id}"), false);
    let _ = d.pages.hosts[&id].with_browser(move |b| {
        b.run_script(
            &body,
            Box::new(move |result: polybrowser::Result<String>| {
                h.update(move |d, tx| {
                    if let Some(c) = d
                        .pages
                        .controls
                        .get_mut(&id)
                        .filter(|c| c.token == token && c.loads == loads && c.picking)
                    {
                        c.picking = false;
                        if let Some(s) = result
                            .ok()
                            .and_then(|s| serde_json::from_str(&s).ok())
                            .as_ref()
                            .and_then(element_clipboard_text)
                        {
                            tx.copy(s);
                        }
                    }
                });
            }),
        )
    });
}
fn element_clipboard_text(selection: &serde_json::Value) -> Option<String> {
    use browser::automation::{ELEMENT_HTML_LIMIT, ELEMENT_TEXT_LIMIT};
    let url = selection.get("url")?.as_str()?;
    let html_source = selection.get("html")?.as_str()?;
    let text = selection.get("text")?.as_str()?;
    let html_truncated = selection
        .get("htmlTruncated")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let text_truncated = selection
        .get("textTruncated")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let (html, html_excerpted) = match html_source.char_indices().nth(ELEMENT_HTML_LIMIT) {
        Some((end, _)) => (&html_source[..end], true),
        None => (html_source, false),
    };
    let mut copied = format!("Page: {url}\n\nHTML:\n{html}");
    if html_excerpted || html_truncated {
        copied.push_str("\n… [remaining HTML omitted to save tokens]");
    }
    let (text, text_excerpted) = match text.char_indices().nth(ELEMENT_TEXT_LIMIT) {
        Some((end, _)) => (&text[..end], true),
        None => (text, false),
    };
    if !text.trim().is_empty() {
        copied.push_str("\n\nText:\n");
        copied.push_str(text);
        if text_truncated || text_excerpted {
            copied.push_str("\n\n[Text truncated by Muxy at its 1,000,000-character safety limit]");
        }
    }
    Some(copied)
}
fn actions(bar: El, d: &Desktop, id: PaneId, c: &Controls, k: &Kit) -> El {
    let m = k.ext::<Metrics>();
    let profile = c.profile.as_ref().map_or("", polybrowser::Profile::name);
    let accent = k.c.bg_accent.hex();
    let pick = tr!("Select an element");
    let picker = Button::toolbar(
        k,
        Icon::Overlap,
        pick.as_ref(),
        m.control_medium(),
        m.icon_md(),
    )
    .w(m.icon_md() + m.space_12())
    .a11y_selected(c.picking)
    .disabled(c.error.is_some() || blank(d, id))
    .on_press(move |d: &mut Desktop, tx: &mut Tx| pick_element(d, id, &accent, tx));
    bar.child(Tooltip::new(pick).build(picker))
        .child(
            Button::toolbar(
                k,
                Icon::ExternalLink,
                tr!("Open in External Browser"),
                m.control_medium(),
                m.icon_md(),
            )
            .w(m.icon_md() + m.space_12())
            .key(format!("external-{id}"))
            .on_press(move |d: &mut Desktop, tx: &mut Tx| external(d, id, tx)),
        )
        .child(
            row()
                .key(format!("profile-{id}"))
                .role("button")
                .label(tr!("Browser Profile: %@", profile))
                .gap(m.space_4())
                .px(m.space_6())
                .max_w(m.find_counter_width())
                .h(m.control_medium())
                .radius(k.radius.sm)
                .items_center()
                .hover_fill(k.c.hover)
                .child(Icon::CircleUser.glyph(m.icon_md(), k.c.text_muted))
                .child(
                    Text::Caption
                        .truncated(k, profile)
                        .color(k.c.text_muted)
                        .shrink(),
                )
                .on_press(move |d: &mut Desktop, tx: &mut Tx| profiles(d, id, tx)),
        )
}

#[cfg(test)]
#[allow(clippy::expect_used, reason = "Shared element size regression test")]
#[path = "../../../../muxy-app/src/views/browser/tests.rs"]
mod tests;
