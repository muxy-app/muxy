use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use gpui::prelude::FluentBuilder;
use gpui::{
    AppContext, Context, Entity, Focusable, InteractiveElement, IntoElement, ParentElement, Styled,
    Subscription, Task, Window, div,
};
use muxy_app_core::{
    PaneId, ServerId,
    composer::{
        ComposerDraft, ComposerStore, DraftId, SAVE_DEBOUNCE,
        image_storage::prepare_image_source,
        submission::{
            ImageSubmissionStrategy, SubmissionPlan, SubmissionSegment, SubmissionSnapshot,
            plan_submission,
        },
    },
};
use muxy_client::input::PathQuoting;
use muxy_core::capability::Feature;
use muxy_protocol::{ChannelId, Modes, ServerPath, validate_absolute_path};
use muxy_ui::panel::PanelId;
use muxy_ui::tr;

use super::AppModel;
use super::remote_files::Upload;
use crate::{
    boot::Work,
    views::composer::{Composer, ComposerEvent, PANEL},
};

type Target = (PaneId, (ServerId, ChannelId), Modes, Option<PathQuoting>);

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct EnhancementPreview {
    pub(super) original: String,
    pub(super) rewritten: String,
}

pub(super) struct ActiveEnhancement {
    pub(super) id: u64,
    pub(super) key: DraftId,
    pub(super) cancellation: crate::ai::Cancellation,
}

pub(crate) struct ComposerRuntime {
    pub(crate) view: Option<Entity<Composer>>,
    pub(crate) closing: Option<Entity<Composer>>,
    exit: Option<Task<()>>,
    key: Option<DraftId>,
    pane: Option<PaneId>,
    store: Arc<Mutex<ComposerStore>>,
    subscription: Option<Subscription>,
    save: Option<Task<()>>,
    submission: Option<Task<()>>,
    pub(super) enhancing: Option<ActiveEnhancement>,
    enhance_serial: u64,
    pub(super) enhancement_previews: BTreeMap<DraftId, EnhancementPreview>,
    pub(super) preferences_dirty: bool,
}

impl Drop for ComposerRuntime {
    fn drop(&mut self) {
        if let Some(active) = self.enhancing.take() {
            active.cancellation.cancel();
        }
    }
}

impl ComposerRuntime {
    pub(super) fn new(store: ComposerStore) -> Self {
        Self {
            store: Arc::new(Mutex::new(store)),
            view: None,
            closing: None,
            exit: None,
            key: None,
            pane: None,
            subscription: None,
            save: None,
            submission: None,
            enhancing: None,
            enhance_serial: 0,
            enhancement_previews: BTreeMap::new(),
            preferences_dirty: false,
        }
    }
}

impl AppModel {
    pub(super) fn composer_key(&self) -> DraftId {
        match self.state.current_project() {
            Some(project) => DraftId::for_project(project.server_id, project.id),
            None => DraftId::for_project(ServerId::local(), muxy_app_core::ProjectId::from_u128(0)),
        }
    }

    pub(crate) fn toggle_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialogs.is_open() {
            return;
        }
        if self.composer.view.is_some() {
            self.close_composer(cx);
            return;
        }
        self.dismiss_overlay(cx);
        self.open_composer(cx);
        self.blur_webviews(cx);
        if let Some(view) = &self.composer.view {
            self.focus_owner.place(&view.focus_handle(cx), window);
        }
    }

    fn place_composer_panel(&mut self, view: &Entity<Composer>, cx: &mut Context<Self>) {
        if view.read(cx).settings.presentation
            == muxy_app_core::settings::ComposerPresentation::Panel
        {
            self.place_panel(view.read(cx).placement(), cx);
        } else {
            self.panels.remove(&PanelId::new(PANEL));
        }
    }

    fn open_composer(&mut self, cx: &mut Context<Self>) {
        self.composer.closing = None;
        self.composer.exit = None;
        let key = self.composer_key();
        let (draft, error) = {
            let store = self
                .composer
                .store
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            (
                store.draft(&key).cloned().unwrap_or_default(),
                (!store.load_status().is_ready()).then(|| store.load_status().warnings.join("; ")),
            )
        };
        let preview_text = draft.text.clone();
        let view = cx.new(|cx| {
            Composer::new(
                draft,
                self.settings.composer.clone(),
                self.theme.clone(),
                self.metrics,
                cx,
            )
        });
        if self
            .composer
            .enhancement_previews
            .get(&key)
            .is_some_and(|preview| preview.original != preview_text)
        {
            self.composer.enhancement_previews.remove(&key);
        }
        let preview = self
            .composer
            .enhancement_previews
            .get(&key)
            .map(|preview| (key.clone(), preview.rewritten.clone()));
        view.update(cx, |view, _| {
            view.error = error;
            view.sending = self.composer.submission.is_some();
            view.enhancing = self
                .composer
                .enhancing
                .as_ref()
                .is_some_and(|active| active.key == key);
            view.enhanced_preview = preview;
        });
        self.place_composer_panel(&view, cx);
        self.composer.subscription = Some(cx.subscribe(&view, |model, _, event, cx| match event {
            ComposerEvent::Changed => model.composer_changed(cx),
            ComposerEvent::Close => model.close_composer(cx),
            ComposerEvent::Submit(enter) => model.submit_composer(*enter, cx),
            ComposerEvent::Attach => model.choose_composer_files(cx),
            ComposerEvent::Files(paths) => model.attach_composer_files(paths.clone(), cx),
            ComposerEvent::Image(bytes) => model.attach_composer_image(bytes.clone(), cx),
            ComposerEvent::Menu => model.composer_menu(cx),
            ComposerEvent::Enhance => model.enhance_prompt(cx),
            ComposerEvent::AcceptEnhancement { key, append } => {
                model.apply_prompt_enhancement(key, *append, cx);
            }
            ComposerEvent::DismissEnhancement(key) => {
                model.dismiss_prompt_enhancement_for(key, cx);
            }
            ComposerEvent::Preferences(settings) => {
                if model.settings.composer.presentation != settings.presentation
                    && let Some(view) = &model.composer.view
                {
                    view.update(cx, |view, cx| {
                        view.visibility = muxy_ui::motion::VisibilityMotion::showing(
                            crate::views::composer::TRANSITION,
                            cx.background_executor().clone(),
                        );
                    });
                }
                model.settings.composer = settings.clone();
                model.composer.preferences_dirty = true;
                if let Some(view) = &model.composer.view {
                    let view = view.clone();
                    model.place_composer_panel(&view, cx);
                }
                model.save_composer(cx);
                model.sync_preferences(cx);
                cx.notify();
            }
        }));
        self.composer.key = Some(key);
        self.composer.pane = self.active_pane();
        self.composer.view = Some(view);
        cx.notify();
    }

    pub(crate) fn composer_text(&self, cx: &gpui::App) -> String {
        if let Some(view) = &self.composer.view {
            return view.read(cx).draft.text.clone();
        }
        let key = self.composer_key();
        self.composer
            .store
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .draft(&key)
            .map(|draft| draft.text.clone())
            .unwrap_or_default()
    }

    pub(crate) fn set_composer_text(
        &mut self,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if self.composer.view.is_none() {
            self.toggle_composer(window, cx);
        }
        let view = self
            .composer
            .view
            .clone()
            .ok_or("the composer cannot open now")?;
        view.update(cx, |view, cx| {
            let mut draft = view.draft.clone();
            draft.text = text;
            view.set_draft(draft, cx);
        });
        self.save_composer_draft(cx)
    }

    pub(crate) fn enhance_prompt(&mut self, cx: &mut Context<Self>) {
        if self.composer.enhancing.is_some() {
            self.show_toast(
                tr!("A prompt is already being rewritten.").to_string(),
                None,
                cx,
            );
            return;
        }
        if self.composer.submission.is_some() {
            self.show_toast(
                tr!("Wait for the composer to finish sending.").to_string(),
                None,
                cx,
            );
            return;
        }
        if !self.flush_preferences(cx) {
            return;
        }
        let key = self
            .composer
            .key
            .clone()
            .unwrap_or_else(|| self.composer_key());
        let original = self.draft_text(&key, cx);
        if original.trim().is_empty() {
            self.show_toast(
                tr!("The composer is empty. Write a prompt, then try again.").to_string(),
                None,
                cx,
            );
            return;
        }
        #[cfg(not(test))]
        self.ai.refresh_installed();
        let configured = self
            .settings
            .ai
            .providers
            .get(crate::prompt::PROMPT_PROVIDER)
            .map_or("", String::as_str);
        let provider = match crate::ai::prompt_provider(&self.ai.installed, configured) {
            Ok(provider) => provider,
            Err(error) => {
                self.fail_detail(error, "", cx);
                return;
            }
        };
        let model_id = self
            .settings
            .ai
            .prompts
            .get(crate::prompt::PROMPT_MODEL)
            .cloned()
            .unwrap_or_default();
        if let Err(error) = provider.arguments_for("prompt", Some(&model_id)) {
            self.fail_detail(error, "", cx);
            return;
        }
        let instructions = self
            .settings
            .ai
            .prompts
            .get(crate::prompt::PROMPT_INSTRUCTIONS)
            .cloned()
            .unwrap_or_default();
        let prompt = crate::prompt::enhancement_prompt(&original, &instructions);
        let directory = match self.state.current_project() {
            Some(project) if project.server_id.is_local() => project.directory.clone(),
            _ => self
                .path
                .parent()
                .map_or_else(std::env::temp_dir, std::path::Path::to_path_buf),
        };
        self.dismiss_prompt_enhancement_for(&key, cx);
        let (id, cancellation) = self.start_prompt_enhancement(&key, cx);
        cx.spawn(async move |model, cx| {
            let result = crate::ai::run(move || {
                provider.generate_with_model(&prompt, Some(&model_id), &directory, &cancellation)
            })
            .await;
            let _ = model.update(cx, |model, cx| {
                model.finish_prompt_enhancement(id, &key, &original, result, cx);
            });
        })
        .detach();
    }

    pub(super) fn start_prompt_enhancement(
        &mut self,
        key: &DraftId,
        cx: &mut Context<Self>,
    ) -> (u64, crate::ai::Cancellation) {
        self.composer.enhance_serial = self.composer.enhance_serial.wrapping_add(1);
        let id = self.composer.enhance_serial;
        let cancellation = crate::ai::Cancellation::default();
        self.composer.enhancing = Some(ActiveEnhancement {
            id,
            key: key.clone(),
            cancellation: cancellation.clone(),
        });
        self.set_enhancing(key, true, cx);
        (id, cancellation)
    }

    fn cancel_prompt_enhancement(&mut self, key: &DraftId, cx: &mut Context<Self>) {
        if self
            .composer
            .enhancing
            .as_ref()
            .is_some_and(|active| &active.key == key)
            && let Some(active) = self.composer.enhancing.take()
        {
            active.cancellation.cancel();
            self.set_enhancing(key, false, cx);
        }
    }

    fn draft_text(&self, key: &DraftId, cx: &gpui::App) -> String {
        if self.composer.key.as_ref() == Some(key)
            && let Some(view) = &self.composer.view
        {
            return view.read(cx).draft.text.clone();
        }
        self.composer
            .store
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .draft(key)
            .map(|draft| draft.text.clone())
            .unwrap_or_default()
    }

    fn set_enhancing(&mut self, key: &DraftId, enhancing: bool, cx: &mut Context<Self>) {
        if self.composer.key.as_ref() == Some(key)
            && let Some(view) = &self.composer.view
        {
            view.update(cx, |view, cx| {
                view.enhancing = enhancing;
                cx.notify();
            });
        }
    }

    pub(super) fn finish_prompt_enhancement(
        &mut self,
        id: u64,
        key: &DraftId,
        original: &str,
        result: Result<String, String>,
        cx: &mut Context<Self>,
    ) {
        if self
            .composer
            .enhancing
            .as_ref()
            .is_none_or(|active| active.id != id)
        {
            return;
        }
        self.composer.enhancing = None;
        self.set_enhancing(key, false, cx);
        let output = match result {
            Ok(output) => output,
            Err(error) => {
                self.fail_detail(error, "", cx);
                return;
            }
        };
        let current = self.draft_text(key, cx);
        let Some(rewritten) = crate::prompt::replacement(original, &current, &output) else {
            if current == original {
                self.fail_detail(tr!("The CLI returned an empty prompt.").to_string(), "", cx);
            } else {
                self.show_toast(
                    tr!("The draft changed while it was being rewritten, so it was left as you wrote it.")
                        .to_string(),
                    None,
                    cx,
                );
            }
            return;
        };
        let open = self.composer.view.is_some() && self.composer.key.as_ref() == Some(key);
        self.composer.enhancement_previews.insert(
            key.clone(),
            EnhancementPreview {
                original: original.to_owned(),
                rewritten: rewritten.clone(),
            },
        );
        if open && let Some(view) = &self.composer.view {
            view.update(cx, |view, cx| {
                view.enhanced_preview = Some((key.clone(), rewritten));
                cx.notify();
            });
        } else {
            self.show_toast(
                tr!("Enhanced prompt is ready in Composer.").to_string(),
                None,
                cx,
            );
        }
    }

    pub(super) fn apply_prompt_enhancement(
        &mut self,
        key: &DraftId,
        append: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(preview) = self.composer.enhancement_previews.remove(key) else {
            self.clear_composer_preview(key, cx);
            return;
        };
        let open = self.composer.view.is_some() && self.composer.key.as_ref() == Some(key);
        let open_draft = open
            .then(|| {
                self.composer
                    .view
                    .as_ref()
                    .map(|view| view.read(cx).draft.clone())
            })
            .flatten();
        let outcome = {
            let mut store = self
                .composer
                .store
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let existing = store.draft(key);
            let stored_text = existing.map_or("", |draft| draft.text.as_str());
            let view_diverged = open_draft
                .as_ref()
                .is_some_and(|draft| draft.text != preview.original);
            if stored_text != preview.original || view_diverged {
                Ok(None)
            } else {
                let base_text = if append {
                    crate::prompt::appended(stored_text, &preview.rewritten)
                } else {
                    preview.rewritten.clone()
                };
                let attachments = open_draft.map_or_else(
                    || {
                        existing
                            .map(|draft| draft.file_attachments.clone())
                            .unwrap_or_default()
                    },
                    |draft| draft.file_attachments,
                );
                let image_numbers: Vec<u64> = existing
                    .map(|draft| {
                        draft
                            .image_attachments
                            .iter()
                            .map(|attachment| attachment.number)
                            .collect()
                    })
                    .unwrap_or_default();
                let next_text =
                    crate::prompt::preserve_image_placeholders(base_text, &image_numbers);
                store
                    .edit_content(key.clone(), next_text, attachments)
                    .map(|_| Some(store.draft(key).cloned().unwrap_or_default()))
            }
        };
        match outcome {
            Ok(Some(draft)) => {
                if open && let Some(view) = &self.composer.view {
                    view.update(cx, |view, cx| {
                        view.enhanced_preview = None;
                        view.set_draft(draft, cx);
                    });
                }
                self.save_composer(cx);
            }
            Ok(None) => {
                self.clear_composer_preview(key, cx);
                self.show_toast(
                    tr!("The draft changed while it was being rewritten, so it was left as you wrote it.")
                        .to_string(),
                    None,
                    cx,
                );
            }
            Err(error) => {
                self.composer
                    .enhancement_previews
                    .insert(key.clone(), preview);
                self.fail_detail(error.to_string(), "", cx);
            }
        }
    }

    pub(super) fn dismiss_prompt_enhancement_for(&mut self, key: &DraftId, cx: &mut Context<Self>) {
        self.composer.enhancement_previews.remove(key);
        self.clear_composer_preview(key, cx);
    }

    fn clear_composer_preview(&mut self, key: &DraftId, cx: &mut Context<Self>) {
        if self.composer.key.as_ref() == Some(key)
            && let Some(view) = &self.composer.view
        {
            view.update(cx, |view, cx| {
                if view.enhanced_preview.take().is_some() {
                    cx.notify();
                }
            });
        }
    }

    pub(crate) fn send_composer(
        &mut self,
        enter: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if self.composer.view.is_none() {
            return Err("the composer is closed".into());
        }
        if self.composer.submission.is_some() {
            return Err("the composer is already sending".into());
        }
        if self.composer_targets(cx)?.is_empty() {
            return Err("open a live terminal before sending".into());
        }
        self.submit_composer(enter, cx);
        Ok(())
    }

    pub(crate) fn close_composer(&mut self, cx: &mut Context<Self>) {
        self.dismiss_composer(self.settings.composer.clear_on_close, cx);
    }

    pub(super) fn dismiss_composer(&mut self, clear: bool, cx: &mut Context<Self>) {
        self.close_composer_menu(cx);
        if clear && let Some(key) = &self.composer.key {
            self.composer.enhancement_previews.remove(key);
            let result = self
                .composer
                .store
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .edit_content(key.clone(), String::new(), Vec::new());
            if let Err(error) = result {
                self.composer_error(error.to_string(), cx);
            }
        }
        self.save_composer(cx);
        self.panels.remove(&PanelId::new(PANEL));
        if let Some(view) = self.composer.view.take()
            && view.read(cx).settings.presentation
                == muxy_app_core::settings::ComposerPresentation::Floating
        {
            view.update(cx, |view, cx| {
                view.visibility.hide();
                cx.notify();
            });
            self.composer.closing = Some(view);
            self.composer.exit = Some(cx.spawn(async move |model, cx| {
                cx.background_executor()
                    .timer(crate::views::composer::TRANSITION)
                    .await;
                let _ = model.update(cx, |model, cx| {
                    model.composer.closing = None;
                    cx.notify();
                });
            }));
        }
        self.composer.subscription = None;
        self.composer.key = None;
        self.composer.pane = None;
        self.focus_owner.request_active_pane();
        cx.notify();
    }

    pub(super) fn sync_composer(&mut self, cx: &mut Context<Self>) {
        if self.composer.view.is_none() {
            return;
        }
        if self.composer.key.as_ref() != Some(&self.composer_key()) {
            self.close_composer(cx);
            self.open_composer(cx);
        } else if self.composer.pane != self.active_pane() {
            if let Some(view) = &self.composer.view {
                view.update(cx, |view, cx| {
                    view.error = None;
                    cx.notify();
                });
            }
            self.composer.pane = self.active_pane();
        }
    }

    fn composer_changed(&mut self, cx: &mut Context<Self>) {
        let _ = self.save_composer_draft(cx);
    }

    fn save_composer_draft(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let (Some(key), Some(view)) = (&self.composer.key, &self.composer.view) else {
            return Ok(());
        };
        let key = key.clone();
        let draft = view.read(cx).draft.clone();
        let stale_preview = self
            .composer
            .enhancement_previews
            .get(&key)
            .is_some_and(|preview| preview.original != draft.text);
        let result = {
            let mut store = self
                .composer
                .store
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            store
                .edit_content(key.clone(), draft.text, draft.file_attachments)
                .map(|_| store.draft(&key).cloned().unwrap_or_default())
        };
        let saved = match result {
            Ok(draft) => {
                view.update(cx, |view, cx| {
                    view.draft = draft;
                    cx.notify();
                });
                Ok(())
            }
            Err(error) => {
                self.composer_error(error.to_string(), cx);
                Err(error.to_string())
            }
        };
        if stale_preview {
            self.dismiss_prompt_enhancement_for(&key, cx);
        }
        self.save_composer(cx);
        saved
    }

    pub(super) fn save_composer(&mut self, cx: &mut Context<Self>) {
        let store = self.composer.store.clone();
        self.composer.save = Some(cx.spawn(async move |model, cx| {
            cx.background_executor().timer(SAVE_DEBOUNCE).await;
            let result = cx
                .background_executor()
                .spawn(async move {
                    store
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .flush()
                        .map_err(|error| error.to_string())
                })
                .await;
            let _ = model.update(cx, |model, cx| {
                let result = result.and_then(|_| {
                    if model.composer.preferences_dirty {
                        model
                            .settings
                            .save_composer(&model.path.with_file_name("settings.toml"))
                            .map_err(|error| error.to_string())?;
                        model.composer.preferences_dirty = false;
                    }
                    Ok(())
                });
                if let Err(error) = result {
                    model
                        .composer_error(tr!("Could not save composer: %@", &error).to_string(), cx);
                }
            });
        }));
    }

    pub(super) fn flush_composer(&mut self, cx: &mut Context<Self>) -> Task<()> {
        self.composer.save = None;
        let store = self.composer.store.clone();
        let settings = self.settings.clone();
        let path = self.path.with_file_name("settings.toml");
        let preferences = self.composer.preferences_dirty;
        cx.background_executor().spawn(async move {
            if let Err(error) = store.lock().unwrap_or_else(PoisonError::into_inner).flush() {
                let _ = writeln!(
                    std::io::stderr(),
                    "Could not flush composer drafts: {error}"
                );
            }
            if preferences && let Err(error) = settings.save_composer(&path) {
                let _ = writeln!(
                    std::io::stderr(),
                    "Could not save composer preferences: {error}"
                );
            }
        })
    }

    fn composer_error(&mut self, error: String, cx: &mut Context<Self>) {
        if let Some(view) = &self.composer.view {
            view.update(cx, |view, cx| {
                view.error = Some(error);
                cx.notify();
            });
        } else {
            self.fail(error, cx);
        }
    }

    fn choose_composer_files(&mut self, cx: &mut Context<Self>) {
        let key = self.composer.key.clone();
        let result = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: Some(tr!("Attach")),
        });
        cx.spawn(async move |model, cx| {
            let result = result.await;
            let _ = model.update(cx, |model, cx| {
                if model.composer.key != key {
                    return;
                }
                match result {
                    Ok(Ok(Some(paths))) => model.attach_composer_files(paths, cx),
                    Ok(Ok(None)) => {}
                    Ok(Err(error)) => model.composer_error(error.to_string(), cx),
                    Err(error) => model.composer_error(error.to_string(), cx),
                }
            });
        })
        .detach();
    }

    fn attach_composer_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if let Some(view) = &self.composer.view {
            view.update(cx, |view, cx| {
                for path in paths {
                    let Some(path) = path.to_str().filter(|_| path.is_absolute()) else {
                        view.error =
                            Some(tr!("Attachment paths must be absolute UTF-8 paths").to_string());
                        continue;
                    };
                    if !view
                        .draft
                        .file_attachments
                        .iter()
                        .any(|existing| existing == path)
                    {
                        view.draft.file_attachments.push(path.into());
                    }
                }
                cx.notify();
            });
            self.composer_changed(cx);
        }
    }

    fn attach_composer_image(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        let (Some(key), Some(view)) = (self.composer.key.clone(), self.composer.view.as_ref())
        else {
            return;
        };
        let selection = view.read(cx).input.read(cx).selected_range();
        let revision = self
            .composer
            .store
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .draft_revision(&key);
        let store = self.composer.store.clone();
        cx.spawn(async move |model, cx| {
            let target = key.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let source = prepare_image_source(bytes).map_err(|error| error.to_string())?;
                    let mut store = store.lock().unwrap_or_else(PoisonError::into_inner);
                    if store.draft_revision(&target) != revision {
                        return Err(tr!("Draft changed while preparing the image. Paste again.")
                            .to_string());
                    }
                    let (_, revision) = store
                        .attach_prepared_image(target.clone(), &source, selection)
                        .map_err(|error| error.to_string())?;
                    Ok((revision, store.draft(&target).cloned().unwrap_or_default()))
                })
                .await;
            let _ = model.update(cx, |model, cx| {
                if model.composer.key.as_ref() != Some(&key) {
                    return;
                }
                match result {
                    Ok((revision, draft)) => {
                        if model
                            .composer
                            .store
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .draft_revision(&key)
                            == revision
                        {
                            model.composer.enhancement_previews.remove(&key);
                            if let Some(view) = &model.composer.view {
                                view.update(cx, |view, cx| view.set_draft(draft, cx));
                            }
                        }
                    }
                    Err(error) => model.composer_error(error, cx),
                }
            });
        })
        .detach();
    }

    pub(crate) fn composer_content(
        &self,
        content: gpui::AnyElement,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let Some(view) = &self.composer.view else {
            return content;
        };
        view.update(cx, |view, _| {
            view.workspace_inset = self.sidebar_width();
            view.context_label = self
                .state
                .current_project()
                .map_or_else(String::new, |project| {
                    let parent = project
                        .parent_id
                        .and_then(|id| self.state.project(id))
                        .unwrap_or(project);
                    format!("{} / {}", parent.name, project.name)
                });
        });
        if self.settings.composer.presentation
            == muxy_app_core::settings::ComposerPresentation::Floating
        {
            return content;
        }
        let dimension = gpui::px(view.read(cx).sizing(window).layout().dimension() + 1.0);
        let Some(placement) = self.panels.placement(&PanelId::new(PANEL)) else {
            return content;
        };
        let right = placement.position == muxy_ui::panel::PanelPosition::Right;
        let pinned = placement.mode == muxy_ui::panel::PanelMode::Pinned;
        let body = div()
            .relative()
            .flex()
            .size_full()
            .min_w_0()
            .min_h_0()
            .when(!right, Styled::flex_col)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .child(content),
            );
        if pinned {
            return body.child(view.clone()).into_any_element();
        }
        body.child(
            div()
                .id("floating-composer")
                .absolute()
                .right_0()
                .bottom_0()
                .when(right, |frame| frame.top_0().w(dimension))
                .when(!right, |frame| frame.left_0().h(dimension))
                .on_mouse_down_out(cx.listener(|model, _, _, cx| {
                    if model.overlay.is_none() {
                        model.close_composer(cx);
                    }
                }))
                .child(view.clone())
                .child(self.webview_occlusion()),
        )
        .into_any_element()
    }

    pub(crate) fn floating_composer(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let Some(view) = self
            .composer
            .view
            .as_ref()
            .or(self.composer.closing.as_ref())
        else {
            return div().into_any_element();
        };
        if self.settings.composer.presentation
            != muxy_app_core::settings::ComposerPresentation::Floating
        {
            return div().into_any_element();
        }
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .opacity(view.read(cx).visibility.sample(window))
            .bg(gpui::black().opacity(0.62))
            .occlude()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|model, _, _, cx| model.close_composer(cx)),
            )
            .child(view.clone())
            .into_any_element()
    }

    fn composer_menu(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &self.composer.view else {
            return;
        };
        let choices = view.read(cx).menu_items();
        let button = view.read(cx).menu_anchor.get();
        let Ok(shown) = self.window.update(cx, |_, window, cx| {
            muxy_ui::native_menu::show(
                choices.iter().map(|(item, _)| item.clone()).collect(),
                gpui::point(button.left(), button.bottom() + gpui::px(1.0)),
                window,
                cx,
            )
        }) else {
            return;
        };
        let Some(receiver) = shown else {
            self.open_composer_menu(&choices, button, cx);
            return;
        };
        let view = view.downgrade();
        cx.spawn(async move |model, cx| {
            let selected = receiver.recv().await.ok().flatten();
            let _ = model.update(cx, |model, cx| {
                let Some(active) = &model.composer.view else {
                    return;
                };
                if active.downgrade() != view {
                    return;
                }
                if let Some((_, command)) = selected.and_then(|index| choices.get(index)) {
                    active.update(cx, |view, cx| view.menu_action(*command, cx));
                }
                model.focus_owner.request(&active.focus_handle(cx));
                cx.notify();
            });
        })
        .detach();
    }
}

impl AppModel {
    fn close_composer_menu(&mut self, cx: &mut Context<Self>) {
        use crate::views::{menu::Command, overlays::Overlay};

        if let Some(Overlay::Menu(menu)) = &self.overlay
            && menu
                .items
                .iter()
                .any(|item| matches!(item.command(), Some(Command::Composer(..))))
        {
            self.dismiss_overlay(cx);
        }
        if let Some(view) = &self.composer.view {
            self.focus_owner.forget(&view.focus_handle(cx));
        }
    }

    pub(super) fn open_composer_menu(
        &mut self,
        choices: &[(
            muxy_ui::native_menu::Item,
            crate::views::composer::menu::Command,
        )],
        button: gpui::Bounds<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        use crate::views::menu::{Command, Item, Menu};

        let Some(view) = &self.composer.view else {
            return;
        };
        let composer = view.entity_id();
        let items = choices
            .iter()
            .map(|(choice, command)| {
                let mut item =
                    Item::action(choice.label.clone(), Command::Composer(composer, *command));
                if choice.checked {
                    item = item.checked_if(true);
                }
                if !choice.enabled {
                    item = item.disabled();
                }
                if choice.separator {
                    item = item.separated();
                }
                item
            })
            .collect();
        let mut menu = Menu::new(items, button.bottom_left());
        menu.drops_from = Some(button);
        menu.returns_focus_to = Some(view.focus_handle(cx).downgrade());
        self.overlay_subscription = None;
        self.open_overlay(crate::views::overlays::Overlay::Menu(menu), cx);
        self.focus_owner.request(&self.overlay_focus);
        cx.notify();
    }
}

#[derive(Clone)]
enum Step {
    Text(String),
    File(PathBuf),
    Image(Arc<[u8]>),
}

const MAX_SUBMITTED_IMAGES: usize = 32;
const MAX_SUBMITTED_IMAGE_BYTES: usize = 256 * 1024 * 1024;

fn prepare(plan: &SubmissionPlan, store: &mut ComposerStore) -> Result<Vec<Step>, String> {
    let images = plan
        .segments
        .iter()
        .filter(|segment| matches!(segment, SubmissionSegment::CopiedImage { .. }))
        .count();
    if images > MAX_SUBMITTED_IMAGES {
        return Err(tr!(
            "A message can include at most %lld images.",
            MAX_SUBMITTED_IMAGES
        )
        .to_string());
    }
    let mut steps = Vec::new();
    let mut normalized: HashMap<&str, Arc<[u8]>> = HashMap::new();
    let mut image_bytes = 0;
    let mut checked = std::collections::HashSet::new();
    for segment in &plan.segments {
        match segment {
            SubmissionSegment::Text(text) => steps.push(Step::Text(text.clone())),
            SubmissionSegment::LocalPath(path) => {
                let path = PathBuf::from(path);
                if !path.try_exists().map_err(|error| error.to_string())? {
                    return Err(
                        tr!("Attached file is missing: %@", path.display().to_string()).to_string(),
                    );
                }
                validate_absolute_path(&ServerPath::from(&path))
                    .map_err(|_| tr!("Invalid attachment path").to_string())?;
                steps.push(Step::File(path));
            }
            SubmissionSegment::CopiedImage { filename, .. } => {
                let images = store
                    .image_storage()
                    .ok_or_else(|| tr!("Composer image storage is unavailable").to_string())?;
                if plan.image_strategy == ImageSubmissionStrategy::Clipboard {
                    let png = if let Some(png) = normalized.get(filename.as_str()) {
                        png.clone()
                    } else {
                        let png: Arc<[u8]> = images
                            .normalize_png(filename)
                            .map_err(|error| error.to_string())?
                            .into();
                        image_bytes += png.len();
                        if image_bytes > MAX_SUBMITTED_IMAGE_BYTES {
                            return Err(tr!(
                                "The images in this message are too large to send together."
                            )
                            .to_string());
                        }
                        normalized.insert(filename, png.clone());
                        png
                    };
                    steps.push(Step::Image(png));
                } else {
                    if checked.insert(filename.as_str()) {
                        images
                            .normalize_png(filename)
                            .map_err(|error| error.to_string())?;
                    }
                    let path = images
                        .path_for(filename)
                        .map_err(|error| error.to_string())?;
                    validate_absolute_path(&ServerPath::from(&path))
                        .map_err(|_| tr!("Invalid image path").to_string())?;
                    steps.push(Step::File(path));
                }
            }
        }
    }
    if steps
        .iter()
        .map(|step| match step {
            Step::Text(text) => text.len() + 16,
            Step::File(path) => path.as_os_str().len() + 16,
            Step::Image(_) => 1,
        })
        .sum::<usize>()
        > muxy_protocol::MAX_INPUT - 2
    {
        return Err(tr!("Composer text exceeds the 1 MiB submission limit").to_string());
    }
    if plan.image_strategy == ImageSubmissionStrategy::InlinePath {
        store.retain_submitted_images(plan.segments.iter().filter_map(|segment| match segment {
            SubmissionSegment::CopiedImage { filename, .. } => Some(filename.clone()),
            _ => None,
        }));
    }
    Ok(steps)
}

fn quoted(
    paths: &[PathBuf],
    quoting: Option<PathQuoting>,
    invalid: impl FnOnce() -> String,
) -> Result<String, String> {
    let quoting = quoting
        .ok_or_else(|| tr!("This terminal's shell can't be sent file paths safely.").to_string())?;
    muxy_client::input::quoted_paths(paths, quoting, Modes::default())
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or_else(invalid)
}

async fn send_remote(
    model: &gpui::WeakEntity<AppModel>,
    cx: &mut gpui::AsyncApp,
    pane: PaneId,
    server: ServerId,
    quoting: Option<PathQuoting>,
    upload: Upload,
) -> Result<String, String> {
    let (files, session) = model
        .update(cx, |model, cx| {
            let (_, session) = model
                .state
                .pane_session(pane)
                .ok_or_else(|| tr!("The terminal closed before sending.").to_string())?;
            Ok::<_, String>((model.remote_files(server, cx)?, session))
        })
        .map_err(|error| error.to_string())??;
    let paths = cx
        .background_executor()
        .spawn(async move { files.upload(session, upload) })
        .await?;
    quoted(&paths, quoting, || {
        tr!("The server kept the file at an invalid path.").to_string()
    })
}

impl AppModel {
    fn composer_target_current(
        &self,
        key: &DraftId,
        pane: PaneId,
        attachment: (ServerId, ChannelId),
        generation: u64,
        quoting: Option<PathQuoting>,
        cx: &gpui::App,
    ) -> bool {
        self.generation(attachment.0) == generation
            && &self.composer_key() == key
            && self.grids.get(&pane).is_some_and(|pane| {
                let view = pane.view.read(cx);
                view.attachment() == Some(attachment) && view.path_quoting() == quoting
            })
    }

    fn composer_workers(
        &self,
        targets: &[Target],
    ) -> HashMap<ServerId, (crate::boot::Worker, u64)> {
        targets
            .iter()
            .filter_map(|(_, (server, _), _, _)| {
                let runtime = self.servers.get(*server)?;
                Some((*server, (runtime.work.clone()?, runtime.generation)))
            })
            .collect()
    }

    fn composer_targets(&self, cx: &gpui::App) -> Result<Vec<Target>, String> {
        let requested = if self.settings.composer.broadcast {
            self.visible_panes()
        } else {
            self.active_pane().into_iter().collect()
        };
        let mut sessions = std::collections::HashSet::new();
        let mut targets = Vec::new();
        for id in requested {
            let Some((session, attachment, modes, quoting)) =
                self.state.pane_session(id).and_then(|(_, session)| {
                    let pane = self.grids.get(&id)?.view.read(cx);
                    Some((
                        session,
                        pane.attachment()?,
                        pane.grid.as_ref()?.modes,
                        pane.path_quoting(),
                    ))
                })
            else {
                return Err(
                    tr!("Every target must have a live terminal before sending.").to_string(),
                );
            };
            if sessions.insert((attachment.0, session)) {
                targets.push((id, attachment, modes, quoting));
            }
        }
        Ok(targets)
    }

    fn composer_plan(
        &self,
        key: &DraftId,
        view: &Entity<Composer>,
        targets: &[Target],
        enter: bool,
        cx: &gpui::App,
    ) -> Option<(u64, SubmissionPlan)> {
        let composer = view.read(cx);
        let revision = self
            .composer
            .store
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .draft_revision(key);
        let plan = plan_submission(SubmissionSnapshot {
            text: composer.draft.text.clone(),
            revision,
            selected_text: Some(composer.input.read(cx).selected_text().to_owned()),
            file_paths: composer.draft.file_attachments.clone(),
            image_attachments: composer.draft.image_attachments.clone(),
            append_return: enter,
            image_strategy: self.image_strategy(composer.settings.image_strategy),
            target_pane_ids: targets.iter().map(|(id, ..)| id.to_string()).collect(),
        });
        (!plan.is_empty()).then_some((revision, plan))
    }

    fn image_strategy(&self, stored: ImageSubmissionStrategy) -> ImageSubmissionStrategy {
        if self.supports(Feature::ClipboardImages) {
            stored
        } else {
            ImageSubmissionStrategy::InlinePath
        }
    }

    fn submit_composer(&mut self, enter: bool, cx: &mut Context<Self>) {
        if self.composer.submission.is_some() {
            return;
        }
        let (Some(key), Some(view)) = (self.composer.key.clone(), self.composer.view.clone())
        else {
            return;
        };
        let targets = match self.composer_targets(cx) {
            Ok(targets) if !targets.is_empty() => targets,
            Ok(_) => {
                self.composer_error(tr!("Open a live terminal before sending.").to_string(), cx);
                return;
            }
            Err(error) => {
                self.composer_error(error, cx);
                return;
            }
        };
        let Some((revision, plan)) = self.composer_plan(&key, &view, &targets, enter, cx) else {
            return;
        };
        self.cancel_prompt_enhancement(&key, cx);
        self.dismiss_prompt_enhancement_for(&key, cx);
        let clear = self.settings.composer.clear_after_sending;
        view.update(cx, |view, cx| {
            view.sending = true;
            view.error = None;
            cx.notify();
        });
        let store = self.composer.store.clone();
        let workers = self.composer_workers(&targets);
        self.composer.submission = Some(cx.spawn(async move |model, cx| {
            let prepared = cx
                .background_executor()
                .spawn(async move {
                    prepare(
                        &plan,
                        &mut store.lock().unwrap_or_else(PoisonError::into_inner),
                    )
                })
                .await;
            let mut completed = 0;
            let result = async {
                let steps = prepared?;
                let _ = model.update(cx, |model, cx| {
                    if model.composer.key.as_ref() == Some(&key)
                        && model.settings.composer.presentation
                            == muxy_app_core::settings::ComposerPresentation::Floating
                    {
                        model.dismiss_composer(false, cx);
                    }
                });
                let pastes_images = steps.iter().any(|step| matches!(step, Step::Image(_)))
                    && targets.iter().any(|(_, (server, _), ..)| server.is_local());
                let mut clipboard = if pastes_images {
                    Some(muxy_ui::pasteboard::Lease::capture()?)
                } else {
                    None
                };
                for target in &targets {
                    deliver_composer_target(
                        &model,
                        cx,
                        &key,
                        *target,
                        &workers,
                        &steps,
                        &mut clipboard,
                        enter,
                    )
                    .await?;
                    completed += 1;
                }
                Ok::<_, String>(())
            }
            .await;
            let _ = model.update(cx, |model, cx| {
                model.finish_composer_submission(
                    &key,
                    revision,
                    clear,
                    completed,
                    targets.len(),
                    result,
                    cx,
                );
            });
        }));
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "Internal submission completion state"
    )]
    fn finish_composer_submission(
        &mut self,
        key: &DraftId,
        revision: u64,
        clear: bool,
        completed: usize,
        total: usize,
        result: Result<(), String>,
        cx: &mut Context<Self>,
    ) {
        self.composer.submission = None;
        if let Some(view) = &self.composer.view {
            view.update(cx, |view, cx| {
                view.sending = false;
                cx.notify();
            });
        }
        match result {
            Ok(()) if clear => {
                let cleared = self
                    .composer
                    .store
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clear_if_revision(key, revision);
                match cleared {
                    Ok(true) => {
                        self.composer.enhancement_previews.remove(key);
                        if self.composer.key.as_ref() == Some(key)
                            && let Some(view) = &self.composer.view
                        {
                            view.update(cx, |view, cx| view.set_draft(ComposerDraft::default(), cx));
                        }
                        self.save_composer(cx);
                    }
                    Ok(false) => {}
                    Err(error) => self.composer_error(error.to_string(), cx),
                }
            }
            Ok(()) => {}
            Err(error) => self.composer_error(
                tr!(
                    "%lld/%lld terminals sent. %@ Draft preserved; check the terminal before retrying.",
                    completed,
                    total,
                    &error
                )
                .to_string(),
                cx,
            ),
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "Async delivery helper receives submission state from submit_composer"
)]
async fn deliver_composer_target(
    model: &gpui::WeakEntity<AppModel>,
    cx: &mut gpui::AsyncApp,
    key: &DraftId,
    target: Target,
    workers: &HashMap<ServerId, (crate::boot::Worker, u64)>,
    steps: &[Step],
    clipboard: &mut Option<muxy_ui::pasteboard::Lease>,
    enter: bool,
) -> Result<(), String> {
    let (pane, attachment, terminal_modes, quoting) = target;
    let (server, channel) = attachment;
    let (worker, generation) = workers.get(&server).ok_or_else(|| {
        tr!("Terminal connection closed before delivery was confirmed").to_string()
    })?;
    let generation = *generation;
    let mut payload = vec![0x15];
    for step in steps {
        let current = model
            .update(cx, |model, cx| {
                model.composer_target_current(key, pane, attachment, generation, quoting, cx)
            })
            .unwrap_or(false);
        if !current {
            return Err(tr!("Composer target changed; sending stopped.").to_string());
        }
        match step {
            Step::Text(text) => {
                payload.extend(muxy_client::input::paste(text, terminal_modes));
            }
            Step::File(path) if !server.is_local() => {
                let remote = send_remote(
                    model,
                    cx,
                    pane,
                    server,
                    quoting,
                    Upload::Files(vec![path.clone()]),
                )
                .await?;
                payload.extend(muxy_client::input::paste(&remote, terminal_modes));
            }
            Step::File(path) => {
                let text = quoted(std::slice::from_ref(path), quoting, || {
                    tr!("Invalid attachment path").to_string()
                })?;
                payload.extend(muxy_client::input::paste(&text, terminal_modes));
            }
            Step::Image(png) if !server.is_local() => {
                let remote = send_remote(
                    model,
                    cx,
                    pane,
                    server,
                    quoting,
                    Upload::Image(png.to_vec(), "png"),
                )
                .await?;
                payload.extend(muxy_client::input::paste(&remote, terminal_modes));
            }
            Step::Image(png) => {
                if !payload.is_empty() {
                    deliver(worker, generation, channel, std::mem::take(&mut payload)).await?;
                }
                if let Some(clipboard) = clipboard {
                    clipboard.write_png(png.to_vec())?;
                }
                deliver(worker, generation, channel, vec![0x16]).await?;
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(350))
                    .await;
            }
        }
    }
    let current = model
        .update(cx, |model, cx| {
            model.composer_target_current(key, pane, attachment, generation, quoting, cx)
        })
        .unwrap_or(false);
    if !current {
        return Err(tr!("Composer target changed; sending stopped.").to_string());
    }
    if enter {
        payload.push(b'\r');
    }
    if !payload.is_empty() {
        deliver(worker, generation, channel, payload).await?;
    }
    Ok(())
}

pub(super) async fn deliver(
    worker: &crate::boot::Worker,
    generation: u64,
    channel: ChannelId,
    bytes: Vec<u8>,
) -> Result<(), String> {
    let (completion, result) = async_channel::bounded(1);
    worker
        .send((
            generation,
            Work::WriteInput {
                channel,
                bytes,
                completion,
            },
        ))
        .map_err(|error| error.to_string())?;
    result
        .recv()
        .await
        .map_err(|_| tr!("Terminal connection closed before delivery was confirmed").to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png() -> Vec<u8> {
        let mut bytes = Vec::new();
        image::RgbaImage::new(4, 4)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        bytes
    }

    fn plan(filename: &str, mentions: usize) -> SubmissionPlan {
        SubmissionPlan {
            revision: 1,
            segments: (0..mentions)
                .map(|_| SubmissionSegment::CopiedImage {
                    number: 1,
                    filename: filename.to_owned(),
                })
                .collect(),
            append_return: false,
            image_strategy: ImageSubmissionStrategy::Clipboard,
            target_pane_ids: Vec::new(),
        }
    }

    #[test]
    fn an_image_mentioned_many_times_is_prepared_once_and_counted_each_time() {
        let profile = tempfile::tempdir().unwrap();
        let mut store = ComposerStore::load_from(profile.path());
        let filename = store.image_storage().unwrap().write_source(&png()).unwrap();
        let steps = prepare(&plan(&filename, 3), &mut store).unwrap();
        let images: Vec<_> = steps
            .iter()
            .map(|step| match step {
                Step::Image(png) => png.clone(),
                _ => panic!("only images"),
            })
            .collect();
        assert_eq!(images.len(), 3);
        assert!(images.iter().all(|png| Arc::ptr_eq(png, &images[0])));

        let error = prepare(&plan(&filename, MAX_SUBMITTED_IMAGES + 1), &mut store)
            .err()
            .unwrap();
        assert!(error.contains("at most 32 images"), "{error}");
    }
}
