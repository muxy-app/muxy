use super::{Effect, Effects, Msg, Quitting, S, Then, Win, tabs::TabCmd};
use crate::desktop::{Desktop, dispatch};
use muxy_app_core::{AppState, PaneId};
use muxy_core::{
    l10n::{searchable, translate},
    shortcuts::ShortcutId as Id,
    tr, tr_key,
};
use muxy_ui_next::{
    Icon, Kit, ScrollBar, TextInput, section, settings_scrollbar,
    theme::{Colors, Metrics},
};
use rune::{Cx, El, TextEdit, Tx, col, row, text};
use std::collections::{HashMap, HashSet};
pub(super) mod agent;
mod backup;
pub(super) use backup::Backup;
mod bindings;
pub(super) mod browser;
mod changes;
mod clients;
mod editors;
mod extensions;
mod fields;
mod local;
pub(crate) use changes::Change;
pub(super) use local::Local;

#[path = "../../../muxy-app/src/views/settings/catalog.rs"]
mod catalog;
use catalog::{SETTINGS, Setting};

type Key = &'static str;
const SEARCH: Key = "settings-search";
const BODY: Key = "settings-sections";

macro_rules! categories {
    ($($name:ident => $label:literal),+ $(,)?) => {
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
        pub(crate) enum Category { #[default] General, $($name),+ }
        impl Category {
            const ALL: &[Self] = &[Self::General, $(Self::$name),+];
            fn label(self) -> Key {
                match self { Self::General => tr_key!("General"), $(Self::$name => tr_key!($label)),+ }
            }
        }
    }
}

categories! {
 QuickTerminal => "Quick Terminal", Composer => "Composer", Appearance => "Appearance",
 Keyboard => "Keyboard", Commands => "Commands", Terminal => "Terminal", Browser => "Browser",
 LocalServer => "Local Server", RemoteServers => "Remote Servers", Clients => "Clients",
 Extensions => "Extensions", Ai => "AI", Backup => "Backup & Restore", About => "About",
}

fn action(
    k: &Kit,
    key: impl Into<String>,
    label: impl Into<String>,
    run: impl Fn(&mut Desktop, &mut Tx) + 'static,
) -> El {
    editors::button(k, key, label, true).on_press(run)
}
fn alert(d: &mut Desktop, tx: &mut Tx, message: impl Into<String>) {
    let v = muxy_ui_next::Dialog::alert(tr!("Settings"), message, tr!("OK"));
    dispatch(d, Msg::Alert(Win::Main, Box::new(v)), tx);
}
impl S {
    pub(super) fn confirm(&mut self, win: Win, dialog: muxy_ui_next::Dialog, effect: Effect) {
        let prompt = super::projects::Prompt::Settings(Box::new(dialog), Some(Box::new(effect)));
        self.ask(win, prompt);
    }
    pub(super) fn offer_install(&mut self, win: Win) {
        let dialog = muxy_ui_next::Dialog::confirm(
            tr!("Install the muxy Command?"),
            tr!("Muxy will link it at ~/.local/bin/muxy."),
            tr!("Install and Continue"),
            tr!("Cancel"),
        );
        self.confirm(win, dialog, check(win, true));
    }
}
pub(super) fn check(win: Win, cli: bool) -> Effect {
    use muxy_desktop_core::{
        cli_install::{install, installation_message},
        updater::Installation,
    };
    Effect::Background(Box::new(move || {
        let (title, message) = if cli {
            installation_message(install())
        } else {
            let status = match Installation::latest() {
                Ok(Some(v)) if v.is_newer_than(env!("CARGO_PKG_VERSION")) => {
                    tr!("Update available: %@", v.version).into_owned()
                }
                Ok(_) => tr!("Muxy is up to date.").into_owned(),
                Err(e) => e.to_string(),
            };
            (tr!("Check for Updates…"), status)
        };
        Msg::Alert(
            win,
            Box::new(muxy_ui_next::Dialog::alert(title, message, tr!("OK"))),
        )
    }))
}
impl Category {
    fn file(self) -> Key {
        match self {
            Self::Terminal => "terminal.toml",
            Self::LocalServer | Self::Clients => "server.toml",
            _ => "settings.toml",
        }
    }
    fn items(self) -> impl Iterator<Item = &'static Setting> {
        SETTINGS.iter().filter(move |s| s.category == self)
    }
    fn sections(self) -> Vec<Key> {
        match self {
            Self::Keyboard => vec![tr_key!("Shortcuts")],
            Self::LocalServer => vec![],
            _ => {
                let mut sections = Vec::new();
                for s in self.items() {
                    if !sections.contains(&s.section) {
                        sections.push(s.section);
                    }
                }
                sections
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Session {
    browser: browser::Browser,
    extension: String,
    pub(super) filter: TextEdit,
    languages: bool,
    editor: Option<editors::Editor>,
    recorder: muxy_ui_next::ShortcutRecorder,
    recording: String,
    category: Category,
    section: Option<Key>,
    expanded: HashSet<Category>,
    search: TextEdit,
    compact: bool,
    popup: Option<Key>,
    choices: muxy_ui_next::PickerState,
    font: Option<super::font_picker::FontPicker<Key>>,
    numbers: HashMap<Key, muxy_ui_next::NumberFieldState>,
    dirty: HashSet<Key>,
    edits: HashMap<Key, TextEdit>,
    errors: HashMap<Key, String>,
    pub(super) drag: Option<(Key, String)>,
    pub(super) preview: Option<Box<muxy_app_core::settings::TerminalSettings>>,
}

impl Session {
    fn toggle(&mut self, category: Category) {
        if !self.expanded.remove(&category) {
            self.expanded.insert(category);
        }
    }
    fn show(&mut self, category: Category, section: Option<Key>) {
        self.search = TextEdit::new("");
        self.recorder = muxy_ui_next::ShortcutRecorder::default();
        self.recording.clear();
        self.extension.clear();
        self.filter = TextEdit::new("");
        self.languages = false;
        self.category = category;
        self.section = section;
    }
    fn matches(&self, s: &Setting) -> bool {
        let q = self.search.text.trim().to_lowercase();
        if q.is_empty() {
            return s.category == self.category
                && self.section.is_none_or(|name| s.section == name);
        }
        let haystack = [s.category.label(), s.section, s.label, s.description]
            .map(searchable)
            .join(" ");
        q.split_whitespace().all(|word| {
            haystack.contains(word)
                || s.id.contains(word)
                || catalog::search_aliases(s.id).contains(word)
        })
    }
    fn select(&mut self, category: Category, section: Option<Key>, tx: &mut Tx) {
        if section.is_none() && self.category == category && self.search.text.trim().is_empty() {
            self.toggle(category);
        }
        self.show(category, section);
        tx.scroll_to_instant(BODY, 0., 0.);
        tx.focus("settings-form", false);
    }
}

impl S {
    pub(crate) fn apply_language(&self) {
        use muxy_app_core::localization::{load, provider};
        muxy_core::l10n::set_language(
            provider(&self.extensions, &self.settings.appearance.language)
                .and_then(|p| load(&p).ok())
                .map(std::sync::Arc::new),
        );
    }
    pub(super) fn open_settings(&self, id: Option<Id>, out: &mut Effects) {
        if self.quitting != Quitting::Idle {
            return;
        }
        let page = match id {
            None => Some(Category::About),
            Some(Id::ShowServers) => Some(Category::RemoteServers),
            Some(Id::ManageExtensions) => Some(Category::Extensions),
            Some(Id::OpenKeyboardShortcuts) => Some(Category::Keyboard),
            _ => None,
        };
        super::transact(out, Then::Settings(page), |state| {
            state
                .show_settings_tab(state.current_project_id(), &tr!("Settings"))
                .map(drop)
        });
    }
    pub(super) fn opened_settings(
        &mut self,
        page: Option<Category>,
        previous: &AppState,
        out: &mut Effects,
    ) {
        if let Some(page) = page {
            self.preferences.flush(out);
            self.preferences.show(page, None);
        }
        let target = self
            .state
            .panes()
            .find(|p| self.state.is_settings_pane(p.pane.id))
            .map(|p| p.pane.id);
        if self.servers[&muxy_app_core::ServerId::local()].ready() {
            self.preference("server", String::new(), out);
        }
        self.enter(target);
        self.project_saved(previous, None, out);
        out.push(Effect::Activate(self.foreground));
    }

    pub(crate) fn settings_view(&self, host: El, pane: PaneId, k: &Kit, cx: &Cx<Desktop>) -> El {
        let win = Win::key(cx.window_key());
        let m = *k.ext::<Metrics>();
        let form = &self.preferences;
        let compact = form.compact;
        let layout = if compact { col() } else { row() };
        let scope = "settings-form";
        let mut controls = self
            .scheme(self.theme(win, cx.system_dark()), cx.system_dark())
            .kit(m.times(1.15));
        controls.segments_fit_labels = true;
        if let Some(buttons) = &mut controls.metrics.button {
            buttons.regular.padding_x += m.stroke();
        }
        let view = layout
            .key(scope)
            .focusable(true)
            .w_full()
            .h_full()
            .on_layout(move |d: &mut Desktop, [_, _, w, _]| {
                d.model.preferences.compact = w < m.settings_compact();
            })
            .child(self.navigation(k))
            .child(self.results(k, &controls));
        host.fill(k.c.bg_base)
            .key_context("SettingsTab")
            .focusable(true)
            .on_mount(move |d: &mut Desktop, tx| {
                if d.model.active(win) == Some(pane) {
                    tx.focus(format!("pane-{pane}"), false);
                }
            })
            .on_action_id(Id::CloseSettings.name(), move |d: &mut Desktop, tx| {
                if let Some((_, tab)) = d.model.state.settings_tab() {
                    dispatch(d, Msg::Tab(win, TabCmd::Close(tab)), tx);
                }
                true
            })
            .on_action_any(Id::FocusSettingsNavbar.name(), |tx| {
                tx.focus("settings-category-General", true);
                true
            })
            .on_action_any(Id::SearchSettings.name(), |tx| {
                tx.focus(SEARCH, false);
                true
            })
            .on_action_any(Id::NextSettingsControl.name(), move |tx| {
                tx.focus_next_in(scope, true);
                true
            })
            .on_action_any(Id::PreviousSettingsControl.name(), move |tx| {
                tx.focus_previous_in(scope, true);
                true
            })
            .child(view)
    }

    fn categories(&self, k: &Kit) -> El {
        let m = *k.ext::<Metrics>();
        let form = &self.preferences;
        let compact = form.compact;
        let mut list = if compact { row().flex_wrap() } else { col() };
        list = list.role("tablist").label(tr!("Settings")).gap(m.space_2());
        for &cat in Category::ALL {
            let name = translate(cat.label());
            let active = form.category == cat && form.search.text.trim().is_empty();
            let open = form.expanded.contains(&cat);
            let arrow = if open {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            };
            let disclosure = arrow
                .sized(m.icon_xs(), k.c.text_muted)
                .key(format!("settings-disclosure-{}", cat.label()))
                .role("button")
                .expanded(open)
                .label(tr!("Sections of %@", &name))
                .on_press(move |d: &mut Desktop, _: &mut Tx| d.model.preferences.toggle(cat));
            let mut item = row()
                .key(format!("settings-category-{}", cat.label()))
                .role("tab")
                .label(name.clone())
                .a11y_selected(active)
                .focusable(true)
                .center_y()
                .h(m.space_32())
                .px(m.space_10())
                .gap(m.space_12())
                .radius(m.space_5())
                .hover_fill(k.c.hover)
                .child(disclosure)
                .child(text(name).font(m.headline()).color(if active {
                    k.c.text_base
                } else {
                    k.c.text_muted
                }))
                .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                    d.model.preferences.select(cat, None, tx);
                });
            if active {
                item = item.fill(k.ext::<Colors>().surface);
            }
            list.push_child(item);
            if open && !compact {
                for section in cat.sections() {
                    if section == "Migration"
                        && cat == Category::Terminal
                        && self.terminal.diagnostics.is_empty()
                    {
                        continue;
                    }
                    let label = translate(section);
                    let selected = active && form.section == Some(section);
                    let mut sub = row()
                        .key(format!("settings-subcategory-{}-{section}", cat.label()))
                        .role("tab")
                        .label(label.clone())
                        .a11y_selected(selected)
                        .focusable(true)
                        .pl(m.sidebar_item())
                        .py(m.space_7())
                        .hover_fill(k.c.hover)
                        .radius(k.radius.sm)
                        .child(text(label).font(m.form_text(k.ty.body)).color(if selected {
                            k.c.text_accent
                        } else {
                            k.c.text_muted
                        }))
                        .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                            d.model.preferences.select(cat, Some(section), tx);
                        });
                    if selected {
                        sub = sub.fill(k.ext::<Colors>().accent_soft);
                    }
                    list.push_child(sub);
                }
            }
        }
        list
    }
    fn navigation(&self, k: &Kit) -> El {
        let form = &self.preferences;
        let compact = form.compact;
        let m = k.ext::<Metrics>();
        let list = self.categories(k);
        let search = TextInput::new(SEARCH, &form.search, |d: &mut Desktop| {
            &mut d.model.preferences.search
        })
        .settings_search()
        .icon(Icon::Search)
        .label(tr!("Search settings…"))
        .placeholder(tr!("Search settings…"))
        .on_change(|_, tx| tx.scroll_to_instant(BODY, 0., 0.))
        .on_submit(|d, tx| {
            if !d.model.preferences.search.text.trim().is_empty()
                && let Some((cat, section, key)) = d.model.setting_target()
            {
                d.model.preferences.select(cat, section, tx);
                tx.scroll_into_view(key.clone());
                tx.focus(key, true);
            }
        })
        .build(k);
        let nav = col()
            .fill(k.c.layer_02)
            .gap(m.space_12())
            .px(m.space_12())
            .pt(m.space_12())
            .child(search);
        if compact {
            return nav.w_full().pb(m.space_12()).child(
                list.max_h(m.settings_nav_rows())
                    .scroll(rune::ScrollSpec::default()),
            );
        }
        let chord = self
            .settings
            .keymap
            .binding("settings.focus_navbar")
            .map_or(String::new(), ToString::to_string);
        nav.w(m.settings_nav())
            .h_full()
            .border_sides([0., m.stroke(), 0., 0.], k.c.border_base)
            .child(
                col()
                    .key("settings-categories")
                    .scroll(rune::ScrollSpec::default())
                    .min_h(0.)
                    .grow(1.)
                    .child(list),
            )
            .child(
                text(tr!("%@  Focus navbar", chord))
                    .color(k.c.text_faint)
                    .font(m.form_text(k.caption()))
                    .py(m.space_14())
                    .px(m.space_8())
                    .border_sides([m.stroke(), 0., 0., 0.], k.c.border_base),
            )
    }

    fn results(&self, k: &Kit, controls: &Kit) -> El {
        let m = *k.ext::<Metrics>();
        let f = &self.preferences;
        let mut body = col().w_full();
        let mut count = 0;
        let mut editable = false;
        let extensions = f.search.text.trim().is_empty() && f.category == Category::Extensions;
        for &cat in Category::ALL {
            if extensions {
                body = self.extension_page(k, controls);
                break;
            }
            let dynamic = self.dynamic(cat, k, controls);
            let mut entries: Vec<_> = cat
                .items()
                .filter(|s| f.matches(s) && self.applicable(s.id))
                .collect();
            if dynamic.is_none()
                && entries.is_empty()
                && (!f.search.text.trim().is_empty() || f.category != cat)
            {
                continue;
            }
            let gap = if count == 0 {
                m.space_4()
            } else {
                m.space_24()
            };
            body.push_child(
                text(translate(cat.label()))
                    .key(format!("heading-{}", cat.label()))
                    .font(m.form_text(rune::TextStyle {
                        weight: m.headline().weight,
                        ..m.display()
                    }))
                    .pt(gap)
                    .color(k.c.text_base)
                    .role("heading"),
            );
            count += 1;
            if let Some(stored) = self.unavailable_settings(cat, &entries, k) {
                body.push_child(stored);
                continue;
            }
            editable |= !matches!(
                cat,
                Category::About | Category::Extensions | Category::Clients
            );
            if let Some(content) = dynamic {
                body.push_child(content);
            }
            if cat == Category::Composer {
                entries.sort_by_key(|s| s.id == "composer-images");
            }
            for chunk in
                entries.chunk_by(|x, y| x.section == y.section || y.id == "composer-images")
            {
                let mut rows = col().w_full();
                for &s in chunk {
                    rows.push_child(self.field(s, k, controls).key(format!("row-{}", s.id)));
                }
                let title = chunk[0].section;
                let key = format!("group-{}-{title}", cat.label());
                body.push_child(section(k, &translate(title), rows).key(key));
            }
        }
        if editable || count == 0 && !extensions {
            let footer = if count == 0 {
                tr!("No settings found. Try another search.")
            } else if f.category == Category::Commands {
                tr!("Use Save to keep command edits. Shortcut changes apply immediately.")
            } else {
                tr!("Changes apply immediately. Press Return or leave a field to save text.")
            };
            body.push_child(editors::note(controls, footer));
        }
        let bar = if extensions {
            row()
        } else {
            self.header(k, editable)
        };
        let pad = if f.compact {
            m.space_20()
        } else {
            m.space_32()
        };
        col().grow(1.).min_w(0.).h_full().child(bar.mx(pad)).child(
            col()
                .key(BODY)
                .grow(1.)
                .min_h(0.)
                .scroll(rune::ScrollSpec::default())
                .child(body.px(pad))
                .scroll_bar_styled(settings_scrollbar(k)),
        )
    }

    fn filter(&self, k: &Kit, id: Key, label: Key) -> El {
        TextInput::new(id, &self.preferences.filter, |d: &mut Desktop| {
            &mut d.model.preferences.filter
        })
        .icon(Icon::Search)
        .settings_search()
        .label(translate(label))
        .placeholder(translate(label))
        .on_change(|d, _| d.model.prune_selection())
        .on_cancel(|d, _| d.model.preferences.filter = TextEdit::new(""))
        .build(k)
    }
    fn header(&self, k: &Kit, editable: bool) -> El {
        let cat = self.preferences.category;
        let m = *k.ext::<Metrics>();
        let mut bar = row().h(m.page_header()).gap(m.space_8()).center_y();
        if editable {
            let label = if cat == Category::LocalServer {
                tr!("Local Server")
            } else {
                tr!("User")
            };
            bar.push_child(
                text(label)
                    .font(m.form_text(m.headline()))
                    .color(k.c.text_accent)
                    .fill(k.ext::<Colors>().accent_soft)
                    .radius(k.radius.sm)
                    .px(m.space_7())
                    .py(m.space_4()),
            );
        }
        bar.push_child(row().grow(1.));
        let file = cat.file();
        for (id, label) in [
            ("settings-ask-agent", tr!("Ask Agent…")),
            ("settings-welcome-tour", tr!("Welcome Tour")),
            ("settings-open-configuration", tr!("Edit in %@", file)),
        ] {
            if !editable && id == "settings-open-configuration" {
                continue;
            }
            bar.push_child(
                row()
                    .role("button")
                    .label(label.clone())
                    .key(id)
                    .focusable(true)
                    .hover_fill(k.c.hover)
                    .px(m.space_9())
                    .py(m.space_4())
                    .radius(k.radius.sm)
                    .border(m.stroke(), k.c.border_base)
                    .child(
                        text(label.clone())
                            .font(m.form_text(k.ty.ui))
                            .color(k.c.text_muted),
                    )
                    .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                        if id == "settings-open-configuration" {
                            backup::start(d, file, tx);
                        } else if id == "settings-ask-agent" {
                            dispatch(d, Msg::SettingsAgents(Win::key(tx.window_key())), tx);
                        } else {
                            dispatch(d, Msg::Tour(super::onboarding::Action::Open), tx);
                        }
                    }),
            );
        }
        bar
    }
}

impl Session {
    pub(super) fn pending(&mut self) -> Vec<(Key, String)> {
        let mut changes = Vec::new();
        for id in self.dirty.drain() {
            changes.push((id, self.edits[id].text.clone()));
        }
        if let Some((id, v)) = self.drag.take() {
            changes.push((id, v));
        }
        changes
    }
    pub(super) fn flush(&mut self, out: &mut Effects) {
        out.extend(
            self.pending()
                .into_iter()
                .map(|(id, v)| Msg::Preference(id, v).dispatch()),
        );
    }
}
impl S {
    pub(super) fn save_setting(path: &std::path::Path, id: Key, v: &str) -> Msg {
        let result = bindings::write(path, id, v)
            .map_err(|e| e.to_string())
            .and_then(|()| super::socket::load(path));
        Msg::PreferenceSaved(id, result)
    }

    pub(super) fn saved_setting(
        &mut self,
        id: Key,
        result: super::socket::Reload,
        out: &mut Effects,
    ) {
        if let Some(t) = self.preferences.preview.take() {
            self.terminal = *t;
        }
        match result {
            Ok(loaded) => {
                let f = &mut self.preferences;
                if f.editor
                    .as_ref()
                    .is_some_and(|e| e.id == id || (id == "terminal-reset" && e.terminal()))
                {
                    f.editor = None;
                }
                if id == "terminal-reset" {
                    f.edits.retain(|key, _| !bindings::terminal(key));
                    f.errors.retain(|key, _| !bindings::terminal(key));
                    f.dirty.retain(|key| !bindings::terminal(key));
                }
                self.preferences.edits.remove(id);
                self.preferences.errors.remove(id);
                self.reloaded(None, Ok(loaded), out);
            }
            Err(error) => {
                self.preferences.errors.insert(id, error.clone());
                self.fail(error, out);
                out.push(Effect::RefreshBindings);
            }
        }
    }
}

#[cfg(test)]
mod tests;
