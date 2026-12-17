use super::{
    CommandPalette, Desktop, Effect, Effects, Kit, Msg, Page, PickerRow, S, Win, dispatch, tr,
};
use muxy_app_core::{
    opener::{
        FileHandler, FileResolution, FileRule, OpenRequest, Target, file_pattern, resolve_file,
    },
    webview::WebviewDescriptor,
};
use muxy_ui_next::{Button, ButtonKind};
use rune::El;

const SYSTEM: &str = "system.finder";

pub(crate) struct FileChoice {
    request: OpenRequest,
    at: [f32; 2],
    relative: String,
    pattern: String,
    remember: bool,
    handlers: Vec<FileHandler>,
}

impl FileChoice {
    pub(super) fn footer(&self, k: &Kit, win: Win) -> El {
        let label = if self.remember {
            tr!("Always use for %@: On", &self.pattern)
        } else {
            tr!("Always use for %@: Off", &self.pattern)
        };
        Button::new(ButtonKind::Secondary, label)
            .build(k)
            .key("remember-file")
            .on_press(move |d: &mut Desktop, tx: &mut rune::Tx| dispatch(d, Msg::Remember(win), tx))
    }
}

impl S {
    pub(in crate::state) fn open_link(
        &self,
        request: OpenRequest,
        at: [f32; 2],
        out: &mut Effects,
    ) {
        if let Target::Url(url) = &request.target
            && self.browser_enabled()
            && self.settings.browser.open_terminal_links
        {
            return self.browser_tab(Some(url.clone()), out);
        }
        let server = request.context.server;
        if !matches!(request.target, Target::File(_))
            || !self
                .extensions
                .active()
                .any(|e| !e.manifest.file_openers.is_empty())
        {
            out.push(Effect::OpenLink(Box::new(request), at));
            return;
        }
        let job = move |client: Option<muxy_client::Client>| {
            let ctx = &request.context;
            let Target::File(file) = &request.target else {
                unreachable!()
            };
            let relative = if server.is_local() {
                muxy_desktop_core::opener::project_file(&file.path, &ctx.project_directory)
            } else {
                client.and_then(|client| {
                    let path = file.path.strip_prefix(&ctx.project_directory).ok()?;
                    let info = client
                        .file_info(ctx.project, muxy_protocol::ServerPath::from(path))
                        .ok()?;
                    if info.is_directory {
                        return None;
                    }
                    Some(info.path.as_path().to_str()?.to_owned())
                })
            };
            Msg::File(Box::new(FileChoice {
                request,
                at,
                relative: relative.unwrap_or_default(),
                pattern: String::new(),
                remember: false,
                handlers: Vec::new(),
            }))
        };
        if server.is_local() {
            out.push(Effect::Background(Box::new(move || job(None))));
        } else if let Some(remote) = self.servers.get(&server) {
            out.push(Effect::Files(
                remote.epoch(server),
                Box::new(move |client| Some(job(client.ok()))),
            ));
        }
    }

    pub(in crate::state) fn remember_file(&mut self, win: Win, out: &mut Effects) {
        if let Some(file) = &mut self.windows.entry(win).or_default().palette.file {
            file.remember = !file.remember;
            out.extend([
                Effect::FocusField("command-palette-query".into()),
                Effect::RedrawShared,
            ]);
        }
    }

    pub(super) fn file_rows(&self, win: Win) -> Vec<PickerRow> {
        let Some(file) = &self.windows[&win].palette.file else {
            return Vec::new();
        };
        file.handlers
            .iter()
            .map(|h| {
                let mut r = PickerRow::new(&h.id, &h.title);
                r.detail = Some(file.relative.clone());
                r
            })
            .collect()
    }

    pub(in crate::state) fn file_handlers(&self) -> Vec<FileHandler> {
        self.extensions
            .active()
            .flat_map(|ext| {
                ext.manifest.file_openers.iter().map(|o| FileHandler {
                    id: format!("{}:{}", ext.name, o.id),
                    title: o.title.as_ref().map_or_else(
                        || ext.name.clone(),
                        |title| format!("{} ({title})", ext.name),
                    ),
                    patterns: o.registered_patterns().to_vec(),
                })
            })
            .collect()
    }
    pub(in crate::state) fn route_file(
        &mut self,
        mut file: FileChoice,
        selected: Option<String>,
        out: &mut Effects,
    ) {
        let ctx = &file.request.context;
        if self.state.pane_project(ctx.pane).is_none_or(|p| {
            p.id != ctx.project || p.server_id != ctx.server || p.directory != ctx.project_directory
        }) {
            return;
        }
        let mut handlers = self.file_handlers();
        let relative = &file.relative;
        let settings = &self.settings.openers;
        let resolution = if relative.is_empty() {
            FileResolution::System
        } else {
            resolve_file(relative, &handlers, settings)
        };
        let id = match resolution {
            FileResolution::System => SYSTEM.into(),
            FileResolution::Handler(id) => id,
            FileResolution::Choose(ids) => {
                if let Some(id) = selected.filter(|id| id == SYSTEM || ids.contains(id)) {
                    if file.remember {
                        out.push(Effect::Dispatch(Box::new(Msg::FileRule(
                            None,
                            FileRule {
                                pattern: std::mem::take(&mut file.pattern),
                                opener: id.clone(),
                            },
                        ))));
                    }
                    id
                } else {
                    handlers.retain(|h| ids.contains(&h.id));
                    let title = if ctx.server.is_local() {
                        muxy_core::l10n::translate(muxy_desktop_core::opener::FILE_MANAGER)
                    } else {
                        tr!("Remote file actions")
                    };
                    handlers.push(FileHandler {
                        id: SYSTEM.into(),
                        title: title.to_string(),
                        patterns: settings
                            .file_rules
                            .iter()
                            .map(|r| r.pattern.clone())
                            .collect(),
                    });
                    file.pattern = file_pattern(relative, &handlers);
                    file.handlers = handlers;
                    let win = self.state.pane_window(ctx.pane).map_or(Win::Main, Win::Tab);
                    let Some(ui) = self.windows.get_mut(&win) else {
                        return;
                    };
                    if ui.palette.is_open() || ui.hides_overlay_webviews() {
                        return;
                    }
                    let name = tr!("Open %@ with…", relative).into_owned();
                    ui.palette = CommandPalette {
                        file: Some(Box::new(file)),
                        ..Default::default()
                    };
                    let rows = self.file_rows(win);
                    self.windows
                        .entry(win)
                        .or_default()
                        .palette
                        .show(Page::Files, name, rows);
                    out.extend([
                        Effect::FocusField("command-palette-query".into()),
                        Effect::RedrawShared,
                    ]);
                    return;
                }
            }
        };
        self.open_file_with(file, &id, out);
    }

    fn open_file_with(&self, file: FileChoice, id: &str, out: &mut Effects) {
        let ctx = &file.request.context;
        let relative = &file.relative;
        if id == SYSTEM {
            out.push(Effect::OpenLink(Box::new(file.request), file.at));
            return;
        }
        let Some((owner, id)) = id.split_once(':') else {
            return;
        };
        let Some(ext) = self.extensions.enabled(owner) else {
            return;
        };
        let Some(opener) = ext.manifest.file_openers.iter().find(|o| o.id == id) else {
            return;
        };
        let Some(tab) = ext.manifest.tab_type(&opener.tab_type) else {
            return;
        };
        let Target::File(loc) = file.request.target else {
            return;
        };
        let mut data =
            serde_json::json!({"filePath":relative,"source":"terminal","replaceable":false});
        if let Some(line) = loc.line {
            data["line"] = line.into();
        }
        if let Some(column) = loc.column {
            data["column"] = column.into();
        }
        let descriptor = WebviewDescriptor {
            owner: owner.to_owned(),
            kind: opener.tab_type.clone(),
            data,
        };
        let (project, title, singleton) = (ctx.project, tab.title.clone(), opener.singleton);
        crate::state::transact(out, crate::state::Then::Changed, move |s| {
            s.open_webview(project, descriptor, &title, singleton)
                .map(drop)
        });
    }

    pub(in crate::state) fn file_rule(
        &self,
        previous: Option<&str>,
        rule: FileRule,
        out: &mut Effects,
    ) {
        let mut settings = self.settings.openers.clone();
        if let Err(e) = Self::insert_rule(&mut settings.file_rules, previous, rule) {
            out.push(Effect::Dispatch(Box::new(Msg::EditFailed(
                crate::state::EditError::Change(e),
            ))));
            return;
        }
        out.push(Effect::Openers(Box::new(settings)));
    }

    pub(in crate::state) fn insert_rule(
        rules: &mut Vec<FileRule>,
        previous: Option<&str>,
        mut rule: FileRule,
    ) -> Result<(), String> {
        rule.pattern = rule.pattern.trim().into();
        rule.validate()?;
        let mut index = 0;
        let mut kept = 0;
        rules.retain(|old| {
            if previous.is_some_and(|p| old.pattern.eq_ignore_ascii_case(p)) {
                index = kept;
                false
            } else if old.pattern.eq_ignore_ascii_case(&rule.pattern) {
                false
            } else {
                kept += 1;
                true
            }
        });
        rules.insert(index, rule);
        Ok(())
    }
}
