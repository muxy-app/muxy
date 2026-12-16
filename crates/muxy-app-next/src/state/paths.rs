#[path = "../../../muxy-app/src/views/terminal/insert_path"]
mod provider {
    mod browser;
    use browser::Browser;
    pub(crate) use browser::Entry;
    use muxy_app_core::PaneId;
    use muxy_client::{
        ClientError,
        input::{PathQuoting, typed_path},
    };
    use muxy_core::tr;
    use muxy_protocol::{ChannelId, ErrorCode, ServerPath};
    use muxy_ui_next::{
        ContentState, Icon, Kit, OverlayStack, Picker, PickerEvent, PickerFilter, PickerRow,
        PickerState, PickerTab, Placement, Popover, theme::Metrics,
    };
    use rune::Key;

    use crate::desktop::{Desktop, dispatch};
    use crate::state::{Effect, Effects, Epoch, Msg, S, Win};

    #[derive(Default)]
    pub(in crate::state) struct Paths {
        pub(in crate::state) picker: PickerState,
        owner: Option<(PaneId, (Epoch, ChannelId))>,
        browser: Option<Browser>,
        entries: Vec<Entry>,
        pub(in crate::state) request: u64,
    }

    impl Paths {
        pub(in crate::state) fn listed(
            &mut self,
            tag: u64,
            result: Result<Vec<Entry>, String>,
            out: &mut Effects,
        ) {
            if self.request == tag {
                self.show(result);
                out.push(Effect::RedrawShared);
            }
        }

        fn show(&mut self, listed: Result<Vec<Entry>, String>) {
            match listed {
                Err(message) => {
                    self.picker.status = Some((ContentState::Error, message, String::new()));
                }
                Ok(entries) => {
                    self.entries = entries;
                    self.filter();
                }
            }
        }

        fn filter(&mut self) {
            let Some(b) = self.browser.as_ref() else {
                return;
            };
            let rows: Vec<_> = b
                .rows(&self.entries, self.picker.query())
                .into_iter()
                .map(|r| {
                    let mut item = PickerRow::new(&r.name, &r.name);
                    item.icon = Some(if r.is_directory {
                        Icon::Folder
                    } else {
                        Icon::File
                    });
                    item.current = r.recent;
                    item
                })
                .collect();
            let first = rows.first().map(|r| r.id.clone());
            self.picker.set_rows(rows);
            if let Some(first) = first {
                self.picker.highlight(&first);
            } else if self.picker.query().is_empty() {
                let title = if Browser::hides(&self.entries) {
                    tr!("Only hidden files. Type . to list them.")
                } else {
                    tr!("Folder is empty")
                };
                self.picker.status = Some((
                    ContentState::Empty(Icon::Folder),
                    title.into(),
                    String::new(),
                ));
            }
        }
    }

    impl S {
        fn cwd(&self, id: PaneId) -> Option<String> {
            let path = self.pane_runtime.get(&id)?.directory.as_ref()?;
            path.is_absolute()
                .then(|| String::from_utf8(path.0.clone()).ok())?
        }

        pub(crate) fn browsing(&self, id: PaneId) -> bool {
            self.paths.owner.is_some_and(|(pane, _)| pane == id)
        }

        pub(crate) fn path_popup(&self, k: &Kit, stack: &mut OverlayStack<'_, Desktop>) {
            if self.paths.owner.is_none() {
                return;
            }
            let picker = Picker {
                key: "insert-path",
                name: &self
                    .paths
                    .browser
                    .as_ref()
                    .map_or_else(|| tr!("Insert Path…").into(), Browser::label),
                ..Default::default()
            };
            let body = picker
                .build(
                    k,
                    &self.paths.picker,
                    |d: &mut Desktop| &mut d.model.paths.picker,
                    |d, event, tx| dispatch(d, Msg::Path(Some(event)), tx),
                )
                .key_context("InsertPath")
                .on_action_id(
                    muxy_core::shortcuts::ShortcutId::InsertPath.name(),
                    |d: &mut Desktop, tx| {
                        dispatch(d, Msg::Path(None), tx);
                        true
                    },
                )
                .on_key_preview(|d: &mut Desktop, ev, tx| {
                    if ev.key == Key::Backspace
                        && ev.mods.is_empty()
                        && d.model.paths.picker.query().is_empty()
                    {
                        dispatch(d, Msg::Path(Some(PickerEvent::Back)), tx);
                        return true;
                    }
                    false
                });
            stack.anchored_popover(
                "path-anchor",
                Popover {
                    name: &tr!("Insert Path…"),
                    placement: Placement::BottomStart,
                    width: Some(k.ext::<Metrics>().notice_width()),
                    boundary: None,
                    body,
                },
                |d, tx| dispatch(d, Msg::Path(None), tx),
            );
        }

        pub(in crate::state) fn insert_path(&mut self, id: PaneId, out: &mut Effects) {
            if self.paths.owner.is_some() {
                self.path(None, out);
                return;
            }
            let Some(owner) = self
                .pane_runtime
                .get(&id)
                .and_then(crate::state::PaneRuntime::live)
            else {
                return;
            };
            self.bottom(id, out);
            let server = owner.0.server;
            let home = self
                .state
                .server_home_directory(server)
                .and_then(|p| p.into_os_string().into_string().ok());
            let recents = if self.settings.panes.insert_path_recents {
                self.state.recent_paths(server).to_vec()
            } else {
                vec![]
            };
            self.paths = Paths {
                owner: Some((id, owner)),
                browser: Browser::new(self.cwd(id), home, recents),
                picker: PickerState::new(PickerFilter::External, vec![]),
                ..Default::default()
            };
            self.paths.picker.tab = PickerTab::Complete;
            out.extend([
                Effect::FocusField("insert-path-query".into()),
                Effect::RedrawShared,
            ]);
            self.list_paths(owner.0, out);
        }

        fn list_paths(&mut self, epoch: Epoch, out: &mut Effects) {
            let p = &mut self.paths;
            let Some(browser) = &p.browser else {
                p.show(Err(tr!("This terminal's folder isn't known yet.").into()));
                return;
            };
            let directory = ServerPath::from(browser.directory());
            p.entries.clear();
            p.picker.set_rows(vec![]);
            p.picker.status = Some((ContentState::Loading, tr!("Loading…").into(), String::new()));
            let request = muxy_desktop_core::boot::attach_tag();
            p.request = request;
            let name = self
                .settings
                .server(epoch.server)
                .map_or_else(|| tr!("Local").into(), |s| s.name.clone());
            out.push(Effect::Files(
                epoch,
                Box::new(move |client| {
                    let result = client
                        .and_then(|c| {
                            c.list_entries(directory).map_err(|e| match e {
                                ClientError::Server(e) if e.code == ErrorCode::Unsupported => {
                                    tr!("Update Muxy on %@ to browse its files.", &name).into()
                                }
                                e => e.to_string(),
                            })
                        })
                        .map(|entries| {
                            entries
                                .into_iter()
                                .filter_map(|e| {
                                    Some(Entry {
                                        name: String::from_utf8(e.name.0).ok()?,
                                        is_directory: e.is_directory,
                                    })
                                })
                                .collect()
                        });
                    Some(Msg::Listed(request, result))
                }),
            ));
        }

        pub(in crate::state) fn path(&mut self, event: Option<PickerEvent>, out: &mut Effects) {
            use PickerEvent::{Back, Clicked, Complete, Confirm, QueryChanged};
            let Some((id, owner)) = self.paths.owner else {
                return;
            };
            let base = self.cwd(id);
            let p = &mut self.paths;
            out.push(Effect::RedrawShared);
            if let (Some(event), Some(browser)) = (event, &mut p.browser) {
                let next = match event {
                    QueryChanged => {
                        let Some(rest) = browser.follow(p.picker.query(), &p.entries) else {
                            if !p.entries.is_empty() {
                                p.filter();
                            }
                            return;
                        };
                        Some(rest)
                    }
                    Back if browser.leave() => Some(String::new()),
                    Complete | Confirm | Clicked => {
                        let Some(entry) = p
                            .picker
                            .active()
                            .and_then(|row| p.entries.iter().find(|e| e.name == row.id))
                        else {
                            return;
                        };
                        if event == Complete {
                            if !entry.is_directory {
                                return;
                            }
                            browser.enter(&entry.name);
                            Some(String::new())
                        } else {
                            browser.rebase(base);
                            let chosen = browser.chosen(&entry.name, entry.is_directory);
                            let pane = &self.pane_runtime[&id];
                            let quoting = PathQuoting::for_process(pane.process.as_ref());
                            let Some(bytes) = typed_path(
                                &ServerPath::from(chosen.typed),
                                quoting,
                                pane.paste_modes(),
                            ) else {
                                p.show(Err(tr!(
                                    "This path can't be typed safely into the program running here."
                                )
                                .into()));
                                return;
                            };
                            crate::state::input::send_paste(id, &bytes, pane.server_input, out);
                            if self.settings.panes.insert_path_recents
                                && self.state.remember_path(owner.0.server, &chosen.absolute)
                            {
                                out.push(Effect::save());
                            }
                            None
                        }
                    }
                    _ => return,
                };
                if let Some(query) = next {
                    p.picker.set_query(query);
                    self.list_paths(owner.0, out);
                    return;
                }
            }
            self.paths = Paths::default();
            out.push(Effect::Focus(Win::Main, id));
        }

        pub(in crate::state) fn sync_paths(&mut self, out: &mut Effects) {
            if let Some((id, owner)) = self.paths.owner
                && (self
                    .windows
                    .get(&Win::Main)
                    .and_then(crate::state::WindowUi::focused_pane)
                    != Some(id)
                    || self
                        .pane_runtime
                        .get(&id)
                        .and_then(crate::state::PaneRuntime::live)
                        != Some(owner))
            {
                self.paths = Paths::default();
                out.push(Effect::RedrawShared);
            }
        }
    }
}
pub(super) use provider::{Entry, Paths};
