#[cfg(target_os = "macos")]
use super::lease;
use super::{
    ComposerPresentation, ComposerStore, DraftId, Effect, Effects, PaneId, PathBuf, S, TimerKey,
    Win, change, tr,
};
use crate::state::Epoch;
use muxy_app_core::composer::submission::{
    ImageSubmissionStrategy, SubmissionPlan, SubmissionSegment, SubmissionSnapshot, plan_submission,
};
use muxy_client::input::PathQuoting;
use muxy_desktop_core::boot::Work;
use muxy_protocol::{ChannelId, Modes, ServerPath, SessionId, validate_absolute_path};
use std::collections::HashMap;
use std::sync::Arc;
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

use rune::ClipboardContent;
use std::time::Duration;

struct Target {
    id: PaneId,
    session: SessionId,
    owner: (Epoch, ChannelId),
    modes: Modes,
    quoting: Option<PathQuoting>,
}
pub(super) struct Delivery {
    key: DraftId,
    revision: u64,
    clear: bool,
    enter: bool,
    targets: Vec<Target>,
    steps: Vec<Step>,
    done: usize,
    index: usize,
    bytes: Vec<u8>,
    waiting: Option<async_channel::Receiver<Result<(), String>>>,
    image: bool,
    #[cfg(target_os = "macos")]
    lease: Option<lease::Lease>,
}
impl S {
    fn composer_targets(&self) -> Result<Vec<Target>, String> {
        let mut panes = Vec::new();
        if self.settings.composer.broadcast
            && let Some(p) = self.state.current_project()
        {
            let visible = self.state.visible_tabs(p.id);
            for t in p.tabs.iter().filter(|t| visible.contains(&t.id)) {
                panes.extend(t.visible_panes());
            }
        } else {
            panes.extend(self.active(Win::Main));
        }
        let mut targets = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for id in panes {
            let target = || {
                let (server, session) = self.state.pane_session(id)?;
                let pane = self.pane_runtime.get(&id)?;
                let owner = pane.live()?;
                (owner.0.server == server).then_some(Target {
                    id,
                    owner,
                    session,
                    modes: pane.grid()?.modes,
                    quoting: PathQuoting::for_process(pane.process.as_ref()),
                })
            };
            let t = target()
                .ok_or_else(|| tr!("Every target must have a live terminal before sending."))?;
            if seen.insert((t.owner.0.server, t.session)) {
                targets.push(t);
            }
        }
        if targets.is_empty() {
            return Err(tr!("Open a live terminal before sending.").into_owned());
        }
        Ok(targets)
    }
    pub(super) fn submit(&mut self, enter: bool, out: &mut Effects) -> Result<(), String> {
        if self.composer.delivery.is_some() {
            return Err(tr!("Wait for the composer to finish sending.").into_owned());
        }
        let targets = self.composer_targets()?;
        let c = &mut self.composer;
        let key = c
            .editor
            .key
            .clone()
            .ok_or_else(|| tr!("composer closed").into_owned())?;
        let revision = c.store.draft_revision(&key);
        let draft = c.store.draft(&key).cloned().unwrap_or_default();
        if draft.text != c.editor.text.text || draft.file_attachments != c.editor.files {
            return Err(tr!("Save the edited draft before sending.").into_owned());
        }
        let settings = &self.settings.composer;
        let plan = plan_submission(SubmissionSnapshot {
            text: draft.text,
            revision,
            selected_text: Some(c.editor.text.selected().to_owned()),
            file_paths: draft.file_attachments,
            image_attachments: draft.image_attachments,
            append_return: enter,
            image_strategy: if self
                .capabilities
                .supports(muxy_core::capability::Feature::ClipboardImages)
            {
                settings.image_strategy
            } else {
                ImageSubmissionStrategy::InlinePath
            },
            target_pane_ids: targets.iter().map(|t| t.id.to_string()).collect(),
        });
        if plan.is_empty() {
            return Ok(());
        }
        let steps = prepare(&plan, &mut c.store)?;
        if c.running.as_ref().is_some_and(|r| r.1 == key)
            && let Some((_, _, cancel)) = c.running.take()
        {
            cancel.cancel();
        }
        c.previews.remove(&key);
        c.editor.error = None;
        c.delivery = Some(Delivery {
            key,
            revision,
            clear: settings.clear_after_sending,
            enter,
            targets,
            steps,
            done: 0,
            index: 0,
            bytes: vec![0x15],
            waiting: None,
            image: false,
            #[cfg(target_os = "macos")]
            lease: None,
        });
        if settings.presentation == ComposerPresentation::Floating {
            self.close_editor(false, out);
        }
        self.advance_delivery(out);
        Ok(())
    }

    pub(in crate::state) fn advance_delivery(&mut self, out: &mut Effects) {
        let Some(mut d) = self.composer.delivery.take() else {
            return;
        };
        match d.advance(self, out) {
            Ok(false) => self.composer.delivery = Some(d),
            Ok(true) => {
                if d.clear {
                    match self.composer.store.clear_if_revision(&d.key, d.revision) {
                        Ok(true) => {
                            if self.composer.editor.key.as_ref() == Some(&d.key) {
                                self.composer.load(&d.key);
                            }
                            self.flush_draft(out);
                        }
                        Ok(false) => {}
                        Err(e) => self.fail(e.to_string(), out),
                    }
                }
            }
            Err(error) => {
                let message=tr!("%lld/%lld terminals sent. %@ Draft preserved; check the terminal before retrying.",d.done,d.targets.len(),&error).into_owned();
                if self.composer.editor.key.as_ref() == Some(&d.key) {
                    self.composer.editor.error = Some(message);
                } else {
                    self.fail(message, out);
                }
            }
        }
        out.push(Effect::RedrawShared);
    }
}
impl Delivery {
    #[allow(
        clippy::too_many_lines,
        reason = "Advance one delivery until its next confirmation or upload"
    )]
    fn advance(&mut self, s: &S, out: &mut Effects) -> Result<bool, String> {
        let poll = || Effect::Timer(TimerKey::Delivery, Some(Duration::from_millis(10)));
        if let Some(wait) = &self.waiting {
            match wait.try_recv() {
                Ok(result) => result?,
                Err(async_channel::TryRecvError::Empty) => {
                    out.push(poll());
                    return Ok(false);
                }
                Err(_) => {
                    return Err(
                        tr!("Terminal connection closed before delivery was confirmed")
                            .into_owned(),
                    );
                }
            }
            self.waiting = None;
            if std::mem::take(&mut self.image) {
                out.push(Effect::Timer(
                    TimerKey::Delivery,
                    Some(Duration::from_millis(350)),
                ));
                return Ok(false);
            }
        }
        while let Some(t) = self.targets.get(self.done) {
            let (epoch, channel) = t.owner;
            if self.key != s.draft_key()
                || s.state.pane_session(t.id) != Some((epoch.server, t.session))
                || !s.pane_runtime.get(&t.id).is_some_and(|p| {
                    p.live() == Some(t.owner)
                        && PathQuoting::for_process(p.process.as_ref()) == t.quoting
                })
            {
                return Err(tr!("Composer target changed; sending stopped.").into_owned());
            }
            let mut final_write = false;
            match self.steps.get(self.index) {
                Some(Step::Text(text)) => {
                    self.index += 1;
                    self.bytes.extend(muxy_client::input::paste(text, t.modes));
                    continue;
                }
                Some(step) if !epoch.server.is_local() => {
                    let data = match step {
                        Step::File(path) => ClipboardContent::default().with_files([path.clone()]),
                        Step::Image(png) => ClipboardContent::default().with_image(
                            rune::ClipboardImage::from_png(png.clone())
                                .ok_or_else(|| tr!("invalid image").into_owned())?,
                        ),
                        Step::Text(_) => return Err("unexpected text".into()),
                    };
                    let name = s
                        .settings
                        .server(epoch.server)
                        .ok_or_else(|| tr!("server removed").into_owned())?
                        .name
                        .clone();
                    let session = t.session;
                    let quoting = t.quoting;
                    out.push(Effect::Files(
                        epoch,
                        Box::new(move |client| {
                            let result = client
                                .and_then(|client| {
                                    crate::state::remote::upload(&client, session, &name, &data)
                                })
                                .and_then(|paths| {
                                    quoted(&paths, quoting, || {
                                        tr!("The server kept the file at an invalid path.")
                                            .to_string()
                                    })
                                });
                            Some(change(move |s, out| {
                                if let Some(d) = &mut s.composer.delivery {
                                    match result {
                                        Ok(text) => {
                                            d.bytes.extend(muxy_client::input::paste(
                                                &text,
                                                d.targets[d.done].modes,
                                            ));
                                            d.index += 1;
                                        }
                                        Err(e) => {
                                            s.composer.delivery = None;
                                            return s.fail(e, out);
                                        }
                                    }
                                    s.advance_delivery(out);
                                }
                            }))
                        }),
                    ));
                    return Ok(false);
                }
                Some(Step::File(path)) => {
                    let text = quoted(std::slice::from_ref(path), t.quoting, || {
                        tr!("Invalid attachment path").to_string()
                    })?;
                    self.bytes.extend(muxy_client::input::paste(&text, t.modes));
                    self.index += 1;
                    continue;
                }
                #[cfg(target_os = "macos")]
                Some(Step::Image(png)) if self.bytes.is_empty() => {
                    if self.lease.is_none() {
                        self.lease = Some(lease::Lease::capture()?);
                    }
                    if let Some(lease) = &mut self.lease {
                        lease.write_png(png.to_vec())?;
                    }
                    self.bytes.push(0x16);
                    self.index += 1;
                    self.image = true;
                }
                Some(Step::Image(_)) => {}
                None => {
                    if self.index > self.steps.len() {
                        self.done += 1;
                        self.index = 0;
                        self.bytes = vec![0x15];
                        continue;
                    }
                    if self.enter {
                        self.bytes.push(b'\r');
                    }
                    final_write = true;
                }
            }
            if final_write {
                self.index += 1;
            }
            if self.bytes.is_empty() {
                continue;
            }
            if self.bytes.len() > muxy_protocol::MAX_INPUT {
                return Err(tr!("Composer text exceeds the 1 MiB submission limit").into_owned());
            }
            let (completion, rx) = async_channel::bounded(1);
            out.push(epoch.send(Work::WriteInput {
                channel,
                bytes: std::mem::take(&mut self.bytes),
                completion,
            }));
            self.waiting = Some(rx);
            out.push(poll());
            return Ok(false);
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic, reason = "Image fixtures")]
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
