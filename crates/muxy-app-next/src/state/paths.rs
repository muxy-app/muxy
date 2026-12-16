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
    use muxy_core::shortcuts::ShortcutId;
    use muxy_core::tr;
    use muxy_protocol::{ChannelId, ErrorCode, ServerPath};
    use muxy_ui_next::{
        ContentState, Icon, Kit, OverlayStack, Picker, PickerEvent, PickerFilter, PickerRow,
        PickerState, PickerTab, Placement, Popover, theme::Metrics,
    };
    use rune::Key;
    type Listing = Result<Vec<Entry>, String>;

    use crate::desktop::{Desktop, dispatch};
    use crate::state::{Effect, Effects, Epoch, Msg, PaneRuntime, S, Win, WindowUi, input};

    #[derive(Default)]
    pub(in crate::state) struct Paths {
        pub(in crate::state) picker: PickerState,
        owner: Option<(PaneId, (Epoch, ChannelId))>,
        browser: Option<Browser>,
        entries: Vec<Entry>,
        pub(in crate::state) request: u64,
    }

    impl Paths {
        pub(in crate::state) fn listed(&mut self, tag: u64, listed: Listing, out: &mut Effects) {
            if self.request != tag {
                return;
            }
            out.push(Effect::RedrawShared);
            match listed {
                Err(message) => self.error(message),
                Ok(entries) => {
                    self.entries = entries;
                    self.filter();
                }
            }
        }

        fn error(&mut self, message: impl Into<String>) {
            self.picker.status = Some((ContentState::Error, message.into(), String::new()));
        }

        fn filter(&mut self) {
            let Some(b) = self.browser.as_ref() else {
                return;
            };
            let rows = b.rows(&self.entries, self.picker.query());
            let first = rows.first().map(|r| r.name.clone());
            let items = rows.into_iter().map(|r| {
                let mut item = PickerRow::new(&r.name, &r.name);
                let icon = if r.is_directory {
                    Icon::Folder
                } else {
                    Icon::File
                };
                item.icon = Some(icon);
                item.current = r.recent;
                item
            });
            self.picker.set_rows(items.collect());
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
            let label = self.paths.browser.as_ref().map(Browser::label);
            let name = tr!("Insert Path…");
            let picker = Picker {
                key: "insert-path",
                name: label.as_deref().unwrap_or(&name),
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
                .on_action_id(ShortcutId::InsertPath.name(), |d: &mut Desktop, tx| {
                    dispatch(d, Msg::Path(None), tx);
                    true
                })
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
                    name: &name,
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
            let Some(owner) = self.pane_runtime.get(&id).and_then(PaneRuntime::live) else {
                return;
            };
            self.bottom(id, out);
            let server = owner.0.server;
            let home = self.state.server_home_directory(server);
            let home = home.and_then(|p| p.into_os_string().into_string().ok());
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
                p.error(tr!("This terminal's folder isn't known yet."));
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
            let list = move |c: muxy_client::Client| {
                let rows = c.list_entries(directory).map_err(|e| match e {
                    ClientError::Server(e) if e.code == ErrorCode::Unsupported => {
                        tr!("Update Muxy on %@ to browse its files.", &name).into()
                    }
                    e => e.to_string(),
                })?;
                let convert = |e: muxy_protocol::PathEntry| {
                    Some(Entry {
                        name: String::from_utf8(e.name.0).ok()?,
                        is_directory: e.is_directory,
                    })
                };
                Ok(rows.into_iter().filter_map(convert).collect())
            };
            let job = move |c: Result<muxy_client::Client, String>| {
                Some(Msg::Listed(request, c.and_then(list)))
            };
            out.push(Effect::Files(epoch, Box::new(job)));
        }

        pub(in crate::state) fn path(&mut self, event: Option<PickerEvent>, out: &mut Effects) {
            use PickerEvent::{Back, Clicked, Complete, Confirm, QueryChanged};
            let Some((id, owner)) = self.paths.owner else {
                return;
            };
            let base = self.cwd(id);
            let p = &mut self.paths;
            out.push(Effect::RedrawShared);
            if let Some(event) = event {
                let Some(b) = p.browser.as_mut() else { return };
                let active = || {
                    p.picker
                        .active()
                        .and_then(|row| p.entries.iter().find(|e| e.name == row.id))
                };
                match event {
                    QueryChanged => {
                        let Some(rest) = b.follow(p.picker.query(), &p.entries) else {
                            if !p.entries.is_empty() {
                                p.filter();
                            }
                            return;
                        };
                        p.picker.set_query(rest);
                    }
                    Back if b.leave() => p.picker.set_query(""),
                    Complete if let Some(e) = active().filter(|e| e.is_directory) => {
                        b.enter(&e.name);
                        p.picker.set_query("");
                    }
                    Confirm | Clicked if let Some(e) = active() => {
                        b.rebase(base);
                        let chosen = b.chosen(&e.name, e.is_directory);
                        let pane = &self.pane_runtime[&id];
                        let quoting = PathQuoting::for_process(pane.process.as_ref());
                        let path = ServerPath::from(chosen.typed);
                        let Some(bytes) = typed_path(&path, quoting, pane.paste_modes()) else {
                            p.error(tr!(
                                "This path can't be typed safely into the program running here."
                            ));
                            return;
                        };
                        input::send_paste(id, &bytes, pane.server_input, out);
                        if self.settings.panes.insert_path_recents
                            && self.state.remember_path(owner.0.server, &chosen.absolute)
                        {
                            out.push(Effect::save());
                        }
                    }
                    _ => return,
                }
                if !matches!(event, Confirm | Clicked) {
                    self.list_paths(owner.0, out);
                    return;
                }
            }
            self.paths = Paths::default();
            out.push(Effect::Focus(Win::Main, id));
        }

        pub(in crate::state) fn sync_paths(&mut self, out: &mut Effects) {
            let Some((id, owner)) = self.paths.owner else {
                return;
            };
            let focus = self
                .windows
                .get(&Win::Main)
                .and_then(WindowUi::focused_pane);
            if focus != Some(id)
                || self.pane_runtime.get(&id).and_then(PaneRuntime::live) != Some(owner)
            {
                self.paths = Paths::default();
                out.push(Effect::RedrawShared);
            }
        }
    }
}
pub(super) use provider::{Entry, Paths};
