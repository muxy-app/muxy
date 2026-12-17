mod delivery;
#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "Save and restore all clipboard representations during image delivery"
)]
mod lease;
#[cfg(target_os = "macos")]
#[allow(unsafe_code, reason = "Button-anchored native composer menu")]
mod menu;
mod view;
use super::{
    Effect, Effects, S, TimerKey, Win,
    messages::{change, job},
    window::Composer as Coverage,
};
use crate::prompt;
use muxy_app_core::{
    PaneId, ServerId,
    composer::{ComposerStore, DraftId, SAVE_DEBOUNCE, image_storage::prepare_image_source},
    settings::ComposerPresentation,
};
use muxy_core::tr;
use muxy_desktop_core::ai;
use rune::TextEdit;
use serde_json::Value;
use std::{collections::BTreeMap, path::PathBuf};
pub(crate) use view::panel;

const FIELD: &str = "composer-input";
#[derive(Default)]
struct Editor {
    key: Option<DraftId>,
    pane: Option<PaneId>,
    text: TextEdit,
    files: Vec<String>,
    error: Option<String>,
    menu: muxy_ui_next::MenuState,
}
pub(super) struct Composer {
    store: ComposerStore,
    editor: Editor,
    serial: u64,
    delivery: Option<delivery::Delivery>,
    running: Option<(u64, DraftId, ai::Cancellation)>,
    previews: BTreeMap<DraftId, String>,
    #[cfg(test)]
    pub(super) submitted: Option<Vec<String>>,
}
impl Composer {
    pub(super) fn new(store: ComposerStore) -> Self {
        Self {
            store,
            editor: Editor::default(),
            serial: 0,
            delivery: None,
            running: None,
            previews: BTreeMap::new(),
            #[cfg(test)]
            submitted: None,
        }
    }
    pub(super) fn open(&self) -> bool {
        self.editor.key.is_some()
    }
    fn load(&mut self, key: &DraftId) {
        let draft = self.store.draft(key).cloned().unwrap_or_default();
        self.editor.files = draft.file_attachments;
        self.editor.text = TextEdit::new(draft.text);
    }
    fn text(&self, key: &DraftId) -> &str {
        self.store.draft(key).map_or("", |v| &v.text)
    }
}
impl Drop for Composer {
    fn drop(&mut self) {
        if let Some((_, _, c)) = self.running.take() {
            c.cancel();
        }
        if self.store.needs_flush() {
            let _ = self.store.flush();
        }
    }
}
impl S {
    fn draft_key(&self) -> DraftId {
        self.state.current_project().map_or_else(
            || DraftId::for_project(ServerId::local(), muxy_app_core::ProjectId::from_u128(0)),
            |p| DraftId::for_project(p.server_id, p.id),
        )
    }
    pub(super) fn toggle_composer(&mut self, out: &mut Effects) {
        if self.composer.open() {
            self.close_editor(true, out);
        } else {
            self.open_editor(out);
        }
    }
    fn open_editor(&mut self, out: &mut Effects) {
        if !self.composer.open() {
            let key = self.draft_key();
            self.composer.serial += 1;
            self.composer.editor = Editor {
                key: Some(key.clone()),
                pane: self.active(Win::Main),
                ..Editor::default()
            };
            self.composer.load(&key);
        }
        let coverage = if self.settings.composer.presentation == ComposerPresentation::Panel {
            self.claim_dock(out);
            Coverage::Loose
        } else {
            Coverage::Floating
        };
        self.windows.entry(Win::Main).or_default().composer = Some(coverage);
        out.extend([Effect::RedrawShared, Effect::FocusField(FIELD.into())]);
    }
    pub(super) fn displace_composer(&mut self, out: &mut Effects) {
        if self.settings.composer.presentation == ComposerPresentation::Panel {
            self.close_editor(true, out);
        }
    }
    fn close_editor(&mut self, clear: bool, out: &mut Effects) {
        let Some(key) = self.composer.editor.key.take() else {
            return;
        };
        if clear && self.settings.composer.clear_on_close {
            self.composer.previews.remove(&key);
            if let Err(e) = self
                .composer
                .store
                .edit_content(key, String::new(), Vec::new())
            {
                self.fail(e.to_string(), out);
            }
        }
        self.flush_draft(out);
        self.composer.editor = Editor::default();
        if let Some(ui) = self.windows.get_mut(&Win::Main) {
            ui.composer = None;
        }
        if let Some(id) = self.active(Win::Main) {
            out.push(Effect::Focus(Win::Main, id));
        }
        out.push(Effect::RedrawShared);
    }
    pub(super) fn sync_composer(&mut self, out: &mut Effects) {
        let Some(key) = &self.composer.editor.key else {
            return;
        };
        if key != &self.draft_key() {
            self.close_editor(true, out);
            self.open_editor(out);
        } else if self.composer.editor.pane != self.active(Win::Main) {
            self.composer.editor.pane = self.active(Win::Main);
            self.composer.editor.error = None;
        }
    }
    pub(super) fn flush_draft(&mut self, out: &mut Effects) {
        if self.composer.store.needs_flush()
            && let Err(e) = self.composer.store.flush()
        {
            self.fail(e.to_string(), out);
        }
    }
    fn edited(&mut self, out: &mut Effects) -> Result<(), String> {
        let c = &mut self.composer;
        let e = &mut c.editor;
        let key = e
            .key
            .clone()
            .ok_or_else(|| tr!("composer closed").into_owned())?;
        c.previews.remove(&key);
        e.error = None;
        c.store
            .edit_content(key, e.text.text.clone(), e.files.clone())
            .map_err(|e| e.to_string())?;
        out.push(Effect::Timer(TimerKey::Draft, Some(SAVE_DEBOUNCE)));
        Ok(())
    }
    fn paste_draft(
        &mut self,
        data: &rune::ClipboardContent,
        out: &mut Effects,
    ) -> Result<(), String> {
        let c = &mut self.composer;
        let key = c
            .editor
            .key
            .clone()
            .ok_or_else(|| tr!("composer closed").into_owned())?;
        if !data.files().is_empty() {
            for p in data.files() {
                let path = p
                    .to_str()
                    .filter(|_| p.is_absolute())
                    .ok_or_else(|| tr!("Attachment paths must be absolute UTF-8 paths"))?
                    .to_owned();
                if !c.editor.files.contains(&path) {
                    c.editor.files.push(path);
                }
            }
        } else if let Some(image) = data.image() {
            let bytes = image.png().to_vec();
            let revision = c.store.draft_revision(&key);
            let (start, end) = c.editor.text.range();
            out.push(job(
                move || prepare_image_source(bytes),
                move |s, result, out| {
                    let c = &mut s.composer;
                    if c.store.draft_revision(&key) != revision {
                        return s.fail(
                            tr!("Draft changed while preparing the image. Paste again."),
                            out,
                        );
                    }
                    match result.and_then(|src| {
                        c.store.attach_prepared_image(key.clone(), &src, start..end)
                    }) {
                        Ok((number, _)) => {
                            c.previews.remove(&key);
                            if c.editor.key.as_ref() == Some(&key) {
                                c.load(&key);
                                c.editor
                                    .text
                                    .set_caret(start + format!("[Image {number}]").len());
                            }
                            s.flush_draft(out);
                        }
                        Err(e) => s.fail(e.to_string(), out),
                    }
                },
            ));
            return Ok(());
        } else {
            c.editor.text.paste(data.text());
        }
        self.edited(out)
    }
    pub(super) fn composer_api(
        &mut self,
        verb: &str,
        args: &Value,
        out: &mut Effects,
    ) -> Result<Value, String> {
        match verb {
            "composer.open" => self.open_editor(out),
            "composer.close" => self.close_editor(true, out),
            "composer.getDraft" => return Ok(Value::from(self.composer.text(&self.draft_key()))),
            "composer.setDraft" => {
                let text = args["text"].as_str().ok_or("expected draft text")?;
                self.open_editor(out);
                self.composer.editor.text = TextEdit::new(text);
                self.edited(out)?;
            }
            "composer.submit" | "composer.insert" => self.submit(verb == "composer.submit", out)?,
            _ => return Err("unknown composer command".into()),
        }
        Ok(Value::Null)
    }
    pub(super) fn enhance_after_save(&mut self, out: &mut Effects) {
        let pending = self.preferences.pending();
        out.extend(
            pending
                .iter()
                .cloned()
                .map(|(k, v)| super::Msg::Preference(k, v).dispatch()),
        );
        out.push(
            change(move |s, out| {
                let ai = &s.settings.ai;
                if pending.iter().any(|(k, v)| match *k {
                    prompt::PROMPT_MODEL | prompt::PROMPT_INSTRUCTIONS => {
                        ai.prompts.get(*k).map_or("", String::as_str) != v
                    }
                    _ => false,
                }) {
                    return;
                }
                if let Err(error) = s.enhance(out) {
                    s.fail(error, out);
                }
            })
            .dispatch(),
        );
    }
    fn enhance(&mut self, out: &mut Effects) -> Result<(), String> {
        let key = self.draft_key();
        let c = &mut self.composer;
        if c.running.is_some() {
            return Err(tr!("A prompt is already being rewritten.").into_owned());
        }
        if c.delivery.is_some() {
            return Err(tr!("Wait for the composer to finish sending.").into_owned());
        }
        let original = c.text(&key).to_owned();
        if original.trim().is_empty() {
            return Err(tr!("The composer is empty. Write a prompt, then try again.").into_owned());
        }
        let ai = &self.settings.ai;
        let provider = ai
            .providers
            .get(prompt::PROMPT_PROVIDER)
            .cloned()
            .unwrap_or_default();
        let model = ai
            .prompts
            .get(prompt::PROMPT_MODEL)
            .cloned()
            .unwrap_or_default();
        let body = prompt::enhancement_prompt(
            &original,
            ai.prompts
                .get(prompt::PROMPT_INSTRUCTIONS)
                .map_or("", String::as_str),
        );
        let dir = self
            .state
            .current_project()
            .filter(|p| p.server_id.is_local())
            .map_or_else(
                || self.settings_path.with_file_name("."),
                |p| p.directory.clone(),
            );
        c.serial += 1;
        let id = c.serial;
        let cancel = ai::Cancellation::default();
        c.running = Some((id, key.clone(), cancel.clone()));
        c.previews.remove(&key);
        #[cfg(test)]
        let installed = self.installed_ai.clone();
        out.push(job(
            move || {
                #[cfg(not(test))]
                let installed = ai::Provider::installed();
                let tool = ai::prompt_provider(&installed, &provider)?;
                let arguments = tool.arguments_for(&body, Some(&model))?;
                if cfg!(test) {
                    return Ok((arguments, String::new()));
                }
                tool.generate_with_model(&body, Some(&model), &dir, &cancel)
                    .map(|result| (arguments, result))
            },
            move |s, result, out| {
                let result = result.map(|(args, output)| {
                    #[cfg(not(test))]
                    drop(args);
                    #[cfg(test)]
                    {
                        s.composer.submitted = Some(args);
                    }
                    output
                });
                s.rewritten(id, &original, result, out);
            },
        ));
        Ok(())
    }
    #[cfg(test)]
    #[allow(clippy::expect_used, reason = "Test assertions")]
    pub(super) fn exercise_rewrites(&mut self, out: &mut Effects) {
        self.settings.composer.clear_on_close = false;
        self.open_editor(out);
        assert!(self.enhance(out).is_err());
        let key = self.draft_key();
        for action in [None, Some(true), Some(false)] {
            self.composer_api(
                "composer.setDraft",
                &serde_json::json!({"text":"initial"}),
                out,
            )
            .expect("edit");
            self.enhance(out).expect("start");
            assert!(self.enhance(out).is_err());
            let id = self.composer.serial;
            self.close_editor(true, out);
            self.rewritten(id, "initial", Ok("improved".into()), out);
            self.open_editor(out);
            assert_eq!(self.composer.text(&key), "initial");
            self.apply_preview(action, out).expect("preview");
            let expected = match action {
                None => "initial".to_owned(),
                Some(true) => prompt::appended("initial", "improved"),
                Some(false) => "improved".to_owned(),
            };
            assert_eq!(self.composer.text(&key), expected);
        }
        self.enhance(out).expect("start");
        let id = self.composer.serial;
        self.composer_api(
            "composer.setDraft",
            &serde_json::json!({"text":"edited"}),
            out,
        )
        .expect("edit");
        self.rewritten(id, "improved", Ok("obsolete".into()), out);
        assert!(!self.composer.previews.contains_key(&key));
        assert_eq!(self.composer.text(&key), "edited");
    }
    fn rewritten(
        &mut self,
        id: u64,
        original: &str,
        result: Result<String, String>,
        out: &mut Effects,
    ) {
        let c = &mut self.composer;
        if c.running.as_ref().is_none_or(|r| r.0 != id) {
            return;
        }
        let Some((_, key, _)) = c.running.take() else {
            return;
        };
        match result {
            Err(e) => self.fail(e, out),
            Ok(output) => {
                if let Some(text) = prompt::replacement(original, c.text(&key), &output) {
                    let open = c.editor.key.as_ref() == Some(&key);
                    c.previews.insert(key, text);
                    if !open {
                        self.problems.notice = Some((
                            tr!("Enhanced prompt is ready in Composer.").into_owned(),
                            None,
                        ));
                    }
                } else if original == c.text(&key) {
                    self.fail(tr!("The CLI returned an empty prompt."), out);
                } else {
                    self.problems.notice=Some((tr!("The draft changed while it was being rewritten, so it was left as you wrote it.").into_owned(),None));
                }
            }
        }
        out.push(Effect::RedrawShared);
    }
    fn apply_preview(&mut self, append: Option<bool>, out: &mut Effects) -> Result<(), String> {
        let c = &mut self.composer;
        if let Some(key) = &c.editor.key
            && let Some(output) = c.previews.remove(key)
            && let Some(append) = append
        {
            let numbers = c
                .store
                .draft(key)
                .into_iter()
                .flat_map(|d| d.image_attachments.iter().map(|i| i.number))
                .collect::<Vec<_>>();
            let text = if append {
                prompt::appended(&c.editor.text.text, &output)
            } else {
                output
            };
            c.editor.text = TextEdit::new(prompt::preserve_image_placeholders(text, &numbers));
            self.edited(out)?;
        }
        out.push(Effect::FocusField(FIELD.into()));
        Ok(())
    }
}
