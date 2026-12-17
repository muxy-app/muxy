use super::{
    Desktop, Effect, El, Key, Kit, Metrics, Msg, TextEdit, TextInput, Then, Tx, Win, action, alert,
    col, dispatch,
    editors::{button, group, note},
    fields, row, text, tr,
};
#[cfg(target_os = "linux")]
use crate::state::webview::site_data;
#[cfg(not(target_os = "linux"))]
use polybrowser::Engine;
use polybrowser::{ExternalProfile, Profile, ProfileManager};

#[derive(Default)]
pub(super) struct Browser {
    name: TextEdit,
    profiles: Vec<Profile>,
    sources: Vec<ExternalProfile>,
}
fn change(
    d: &mut Desktop,
    tx: &mut Tx,
    op: impl FnOnce(&ProfileManager, &str) -> polybrowser::Result<()>,
) -> bool {
    let b = &mut d.model.preferences.browser;
    let result = (|| {
        let manager = ProfileManager::open_at(d.runner.state_path.with_file_name("browser"))?;
        op(&manager, b.name.text.trim())?;
        let chosen = &d.model.settings.browser.default_profile;
        let default = match chosen.parse().ok().and_then(|id| manager.get(id).ok()) {
            Some(p) => p,
            None => manager.get_or_create("Default")?,
        };
        b.profiles = manager.list()?;
        b.profiles
            .sort_by_key(|p| (p.id() != default.id(), p.name().to_lowercase()));
        b.name = TextEdit::new("");
        Ok::<_, polybrowser::Error>(())
    })();
    if let Err(e) = result {
        alert(d, tx, e.to_string());
        return false;
    }
    true
}
impl Browser {
    pub(super) fn controls(&self, k: &Kit, id: Key) -> El {
        let mut list =
            col()
                .key(id)
                .gap(k.ext::<Metrics>().space_6())
                .on_mount(|d: &mut Desktop, tx| {
                    d.model.preferences.browser.sources = polybrowser::import::detect();
                    change(d, tx, |_, _| Ok(()));
                });
        if id == "browser-import" {
            if self.sources.is_empty() {
                return list.child(note(
                    k,
                    tr!("No other browsers were found on this computer."),
                ));
            }
            for (i, s) in self.sources.iter().enumerate() {
                let mut buttons = group(k).child(
                    text(format!("{} — {}", s.browser(), s.name()))
                        .color(k.c.text_base)
                        .grow(1.),
                );
                for (cookies, label) in
                    [(false, tr!("History & Bookmarks")), (true, tr!("Cookies"))]
                {
                    if cookies && !s.browser().supports_cookies() {
                        continue;
                    }
                    buttons.push_child(action(
                        k,
                        format!("import-{i}-{cookies}"),
                        label,
                        move |d, _| import(d, i, cookies),
                    ));
                }
                list.push_child(buttons);
            }
            return list.child(note(k,tr!("Imports go into the default profile. Cookies bring your sign-ins; macOS may ask to allow access to the browser's key.")));
        }
        for (i, p) in self.profiles.iter().enumerate() {
            let pid = p.id();
            let key = |op: &str| format!("browser-{op}-{pid}");
            let mut buttons = group(k)
                .key(pid.to_string())
                .child(text(p.name().to_owned()).color(k.c.text_base).grow(1.));
            if i == 0 {
                buttons.push_child(note(k, tr!("Default")));
            } else {
                let default = move |d: &mut Desktop, tx: &mut Tx| {
                    fields::save(d, "browser-default", pid.to_string(), tx);
                    change(d, tx, |_, _| Ok(()));
                };
                buttons.push_child(action(k, key("default"), tr!("Make Default"), default));
            }
            let valid = !self.name.text.trim().is_empty();
            let rename = button(k, key("rename"), tr!("Rename to Name Below"), valid);
            buttons.push_child(rename.on_press(move |d: &mut Desktop, tx: &mut Tx| {
                change(d, tx, |m, name| m.rename(pid, name).map(drop));
            }));
            for (delete, label) in [(false, tr!("Clear Data")), (true, tr!("Delete"))] {
                if delete && i == 0 {
                    continue;
                }
                let name = p.name().to_owned();
                let key = key(if delete { "delete" } else { "clear" });
                buttons.push_child(action(k,key,label,move|d,tx|{
                    use muxy_ui_next::Dialog;
                    let message=if delete{
                        tr!("This permanently deletes the profile's cookies, history, and browsing data. Its tabs use the default profile.")
                    }else{
                        tr!("This signs out and removes all cookies, cache, history, and logins for this profile, including imported ones.")
                    };
                    let title=if delete{tr!("Delete “%@”?",&name)}else{tr!("Clear data for “%@”?",&name)};
                    let confirm=if delete{tr!("Delete")}else{tr!("Clear Data")};
                    let dialog=Dialog::confirm(title,message,confirm,tr!("Cancel")).danger();
                    d.model.confirm(Win::key(tx.window_key()),dialog,Effect::Profile(pid,delete));
                    dispatch(d, Msg::PresentDialogs, tx);
                }));
            }
            list.push_child(buttons);
        }
        let name = TextInput::new("browser-profile-name", &self.name, |d: &mut Desktop| {
            &mut d.model.preferences.browser.name
        })
        .label(tr!("Profile name"))
        .build(k)
        .shrink();
        let add = action(k, "browser-add-profile", tr!("Add Profile"), |d, tx| {
            change(d, tx, |m, name| {
                m.create(if name.is_empty() { "Profile" } else { name })
                    .map(drop)
            });
        });
        let entry = row()
            .gap(k.ext::<Metrics>().space_8())
            .child(col().grow(1.).min_w(0.).child(name))
            .child(add);
        list.child(entry).child(note(k,tr!("Each profile keeps its own cookies, cache, history, and logins. Pick a profile per tab from the browser toolbar.")))
    }
}
fn import(d: &mut Desktop, i: usize, cookies: bool) {
    let browser = &d.model.preferences.browser;
    let (Some(profile), Some(source), Some(handle)) = (
        browser.profiles.first().cloned(),
        browser.sources.get(i).cloned(),
        d.runner.handle.clone(),
    ) else {
        return;
    };
    std::thread::spawn(move || {
        if cookies {
            let result = source.read_cookies();
            handle.clone().update(move |d, tx| {
                let result = result.and_then(|c| {
                    let done = move |result: polybrowser::Result<usize>| {
                        notify(&handle, result.map(|n| tr!("Imported %lld cookies", n)));
                    };
                    #[cfg(target_os = "linux")]
                    return site_data(&profile, move |store, cb| store.import(c, cb), done);
                    #[cfg(not(target_os = "linux"))]
                    polybrowser::import_cookies(Engine::WebKit, &profile, c, done)
                });
                if let Err(e) = result {
                    alert(d, tx, e.to_string());
                }
            });
        } else {
            notify(
                &handle,
                profile
                    .import_from(&source, &polybrowser::ImportOptions::default())
                    .map(|result| {
                        tr!(
                            "Imported %lld visits and %lld bookmarks",
                            result.visits_added,
                            result.bookmarks_added
                        )
                    }),
            );
        }
    });
}
fn notify(h: &rune::AppHandle<Desktop>, r: polybrowser::Result<std::borrow::Cow<'static, str>>) {
    let v = r.unwrap_or_else(|e| e.to_string().into());
    h.update(move |d, tx| alert(d, tx, v));
}
pub(in crate::state) fn clear(
    d: &mut Desktop,
    tx: &mut Tx,
    pid: polybrowser::ProfileId,
    delete: bool,
) {
    let Some(h) = d.runner.handle.clone() else {
        return;
    };
    if delete {
        if !d.model.profile(None).is_ok_and(|p| p.id() != pid) {
            return;
        }
        #[cfg(not(windows))]
        d.pages.close_profile(pid);
        #[cfg(target_os = "linux")]
        {
            if !d.pages.retiring.insert(pid.to_string()) {
                return;
            }
            let done = move |result: polybrowser::Result<()>| {
                h.update(move |d, tx| {
                    d.pages.retiring.remove(&pid.to_string());
                    match result {
                        Ok(()) => finish_delete(d, tx, pid),
                        Err(e) => alert(d, tx, e.to_string()),
                    }
                });
            };
            if !change(d, tx, |m, _| {
                site_data(&m.get(pid)?, polybrowser::webkitgtk::SiteData::clear, done)
            }) {
                d.pages.retiring.remove(&pid.to_string());
            }
        }
        #[cfg(not(target_os = "linux"))]
        finish_delete(d, tx, pid);
        return;
    }
    change(d, tx, |m, _| {
        let profile = m.get(pid)?;
        profile.history()?.clear()?;
        let done =
            move |r: polybrowser::Result<()>| notify(&h, r.map(|()| tr!("Cleared browsing data")));
        #[cfg(target_os = "linux")]
        return site_data(&profile, polybrowser::webkitgtk::SiteData::clear, done);
        #[cfg(not(target_os = "linux"))]
        polybrowser::clear_site_data(Engine::WebKit, &profile, done)
    });
}

fn finish_delete(d: &mut Desktop, tx: &mut Tx, pid: polybrowser::ProfileId) {
    let Ok(default) = d.model.profile(None) else {
        return;
    };
    if default.id() == pid || !change(d, tx, |m, _| m.delete(pid)) {
        return;
    }
    let key = pid.to_string();
    let default = default.id().to_string();
    let msg = super::super::messages::change(move |_, effects| {
        super::super::transact(effects, Then::Changed, move |state| {
            let panes = state
                .panes()
                .map(|p| p.pane.id)
                .filter(|id| state.browser(*id).and_then(|b| b.profile.as_ref()) == Some(&key))
                .collect::<Vec<_>>();
            for pane in panes {
                state.set_browser_profile(pane, Some(default.clone()))?;
            }
            Ok(())
        });
    });
    dispatch(d, msg, tx);
}
