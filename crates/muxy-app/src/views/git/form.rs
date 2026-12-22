use crate::l10n::tr;
use crate::views::form::{body, frame, traversal};
use muxy_ui::Stack;
use muxy_ui::controls::{self, Choice};
use muxy_ui::form::Form as FormLayout;
use muxy_ui::runtime::{AnyElement, Context, IntoElement, SharedString, Window};

use super::{AppModel, Form, Repository};

#[allow(clippy::too_many_lines, reason = "Declarative Git creation form")]
pub(crate) fn render(
    form: &Form,
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let theme = &model.theme;
    let style = &model.style();
    let repository = model.git.projects.get(&form.project);
    let busy = repository.is_some_and(Repository::busy);
    let ready = model.session_listing_ready();
    let directory = form.worktree.then(|| model.worktree_directory(form, cx));
    let valid = !form.branch_input().read(cx).text().trim().is_empty()
        && directory
            .as_ref()
            .is_none_or(|path| path.is_ok() && !form.name.read(cx).text().trim().is_empty());
    let title = if form.worktree {
        tr!("New Worktree")
    } else {
        tr!("New Branch")
    };
    let mut view = body(model, "git-form-scroll", title.clone());
    if form.worktree {
        view = view.child(FormLayout::new(style).labeled(
            &tr!("Name"),
            controls::text_field(style, "git-name", &form.name, None),
        ));
        let mut choices = [
            Choice::new("new", tr!("Create new branch")),
            Choice::new("existing", tr!("Use existing branch")),
        ];
        for choice in &mut choices {
            choice.enabled = !busy;
        }
        view = view.child(controls::segmented(
            style,
            controls::ControlSize::Small,
            "worktree-branch-mode",
            &tr!("Branch"),
            &choices,
            if form.existing { "existing" } else { "new" },
            cx.listener(|model, value: &SharedString, _, cx| {
                model.set_worktree_branch_mode(value.as_ref() == "existing", cx);
            }),
        ));
    }
    if form.worktree && form.existing {
        view = view.child(branch_picker(form, false, model, cx));
    } else {
        view = view.child(FormLayout::new(style).labeled(
            &tr!("Branch name"),
            controls::text_field(style, "git-branch", &form.branch, None),
        ));
        if form.worktree {
            view = view.child(branch_picker(form, true, model, cx));
        }
    }
    if let Some(directory) = directory {
        view = view.child(super::worktree_form::location(form, directory, model, cx));
        view = view.child(super::worktree_form::hooks(form, model, cx));
    }
    let error = form
        .error
        .as_ref()
        .or_else(|| repository.and_then(|r| r.error.as_ref()))
        .or_else(|| repository.and_then(|r| r.load_error(&muxy_protocol::GitAction::Branches)));
    if let Some(error) = error {
        view = view.child(FormLayout::new(style).message(
            "git-form-error",
            error.clone(),
            theme.danger,
            true,
        ));
    } else if !ready || (busy && form.worktree) {
        let status = if ready {
            tr!("Wait for the running Git action to finish.")
        } else {
            tr!("Connect to the server to create.")
        };
        view = view.child(FormLayout::new(style).message(
            "git-form-status",
            status,
            theme.fg_muted,
            false,
        ));
    }
    let cancel = if form.chooser.is_some() {
        AppModel::dismiss_worktree_branch
    } else {
        AppModel::dismiss_overlay
    };
    traversal(
        frame(model, window, "git-form-scroll", title).test_selector(|| "git-form".into()),
        model,
        cx,
    )
    .child(view)
    .child(
        muxy_ui::popover::Popover::new(style)
            .pinned_footer()
            .child(
                controls::Button::new(style, "settings-button-git-cancel", &tr!("Cancel"))
                    .kind(controls::ButtonKind::Ghost)
                    .on_activate(cx.listener(move |model, _, _, cx| cancel(model, cx)))
                    .test_selector(|| "git-cancel".into()),
            )
            .child(
                controls::Button::new(
                    style,
                    "settings-button-git-submit",
                    &if busy && !form.worktree {
                        tr!("Creating…")
                    } else {
                        tr!("Create")
                    },
                )
                .kind(controls::ButtonKind::Primary)
                .enabled(valid && ready && !busy)
                .on_activate(cx.listener(|model, _, _, cx| model.submit_git_form(cx)))
                .test_selector(|| "git-submit".into()),
            ),
    )
    .into_any_element()
}

fn branch_picker(
    form: &Form,
    base: bool,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let repository = model.git.projects.get(&form.project);
    let loading = model.session_listing_ready()
        && repository.is_none_or(|r| {
            !r.has_loaded(&muxy_protocol::GitAction::Branches)
                && r.load_error(&muxy_protocol::GitAction::Branches).is_none()
        });
    let value = if base {
        form.base.read(cx).text()
    } else {
        form.existing_branch.read(cx).text()
    };
    let placeholder = if loading {
        Some(tr!("Loading branches…"))
    } else if value.is_empty() {
        Some(tr!("Choose a branch…"))
    } else {
        None
    };
    let style = &model.style();
    let label = if base {
        tr!("Base branch")
    } else {
        tr!("Branch")
    };
    let control = controls::PickerTrigger::new(
        style,
        if base { "git-base" } else { "git-existing" },
        &label,
        placeholder.as_ref().map_or(value, SharedString::as_str),
    )
    .placeholder(placeholder.is_some())
    .open(form.chooser.is_some())
    .on_toggle(cx.listener(move |model, _, _, cx| model.choose_worktree_branch(base, cx)));
    let mut field = FormLayout::new(style)
        .labeled(&label, muxy_ui::field::picker(control, &form.branch_anchor))
        .relative();
    if let Some((chooser, _)) = &form.chooser {
        let dropdown = Stack::block(style)
            .on_press_outside(cx.listener(|model, _, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                model.dismiss_worktree_branch(cx);
            }))
            .child(chooser.clone());
        let owner = cx.weak_entity();
        field = field.child(Stack::block(style).absolute().order(2).child(
            muxy_ui::popover::anchored_popover(
                form.branch_anchor.bounds.clone(),
                dropdown.into_any_element(),
                move |_, cx| {
                    let _ = owner.update(cx, AppModel::dismiss_worktree_branch);
                },
            ),
        ));
    }
    field.into_any_element()
}
