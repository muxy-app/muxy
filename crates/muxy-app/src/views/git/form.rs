use gpui::{
    Anchor, AnyElement, App, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, anchored, deferred, div, point, px,
};
use muxy_ui::accessibility;
use muxy_ui::controls::{self, Choice, Style};
use muxy_ui::form::{NextControl, PreviousControl};
use muxy_ui::tr;

use super::{AppModel, Form, Overlay, Repository};

#[allow(clippy::too_many_lines, reason = "Declarative Git creation form")]
pub(crate) fn render(
    form: &Form,
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let m = model.metrics;
    let theme = &model.theme;
    let style = Style { theme, metrics: &m };
    let repository = model.git.projects.get(&form.project);
    let busy = repository.is_some_and(Repository::busy);
    let ready = model.session_listing_ready();
    let valid = !form.branch_input().read(cx).text().trim().is_empty()
        && (!form.worktree
            || (!form.name.read(cx).text().trim().is_empty()
                && model.worktree_directory(form, cx).is_ok()));
    let title = if form.worktree {
        tr!("New Worktree")
    } else {
        tr!("New Branch")
    };
    let mut view = muxy_ui::popover::modal_card(
        theme,
        m,
        window.viewport_size(),
        "git-form-scroll",
        title.clone(),
        m.scaled(460.0),
    )
    .debug_selector(|| "git-form".into())
    .key_context("Form")
    .on_action(cx.listener(|model, _: &NextControl, window, cx| {
        advance_focus(model, false, window, cx);
    }))
    .on_action(cx.listener(|model, _: &PreviousControl, window, cx| {
        advance_focus(model, true, window, cx);
    }))
    .on_key_down(cx.listener(|model, event: &gpui::KeyDownEvent, _, cx| {
        if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
            cx.stop_propagation();
            model.dismiss_overlay(cx);
        }
    }))
    .child(
        div()
            .text_size(m.font_headline())
            .font_weight(FontWeight::SEMIBOLD)
            .child(title),
    );
    if form.worktree {
        view = view.child(field(
            &tr!("Name"),
            controls::text_field(style, "git-name", &form.name, None),
            model,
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
        view = view.child(field(
            &tr!("Branch name"),
            controls::text_field(style, "git-branch", &form.branch, None),
            model,
        ));
        if form.worktree {
            view = view.child(branch_picker(form, true, model, cx));
        }
    }
    if form.worktree {
        view = view.child(super::worktree_form::location(form, model, cx));
        view = view.child(super::worktree_form::hooks(form, model, cx));
    }
    let error = form
        .error
        .as_ref()
        .or_else(|| repository.and_then(|r| r.error.as_ref()))
        .or_else(|| repository.and_then(|r| r.load_error(&muxy_protocol::GitAction::Branches)));
    if let Some(error) = error {
        view = view.child(
            accessibility::announced(
                div()
                    .id("git-form-error")
                    .accessibility_id("git-form-error")
                    .debug_selector(|| "git-form-error".into())
                    .text_size(m.font_footnote())
                    .text_color(theme.danger),
                error.clone(),
                true,
            )
            .child(error.clone()),
        );
    } else if !ready {
        let status = tr!("Connect to the server to create.");
        view = view.child(
            accessibility::announced(
                div()
                    .id("git-form-status")
                    .text_size(m.font_footnote())
                    .text_color(theme.fg_muted),
                status.clone(),
                false,
            )
            .child(status),
        );
    } else if busy && form.worktree {
        let status = tr!("Wait for the running Git action to finish.");
        view = view.child(
            accessibility::announced(
                div()
                    .id("git-form-status")
                    .text_size(m.font_footnote())
                    .text_color(theme.fg_muted),
                status.clone(),
                false,
            )
            .child(status),
        );
    }
    view.child(
        div()
            .flex()
            .justify_end()
            .gap(m.spacing3())
            .pt(m.spacing3())
            .child(
                controls::button(
                    style,
                    "git-cancel",
                    controls::Button::secondary(&tr!("Cancel")),
                    cx.listener(|model, _, _, cx| model.dismiss_overlay(cx)),
                )
                .debug_selector(|| "git-cancel".into()),
            )
            .child(
                controls::button(
                    style,
                    "git-submit",
                    controls::Button::primary(&if busy && !form.worktree {
                        tr!("Creating…")
                    } else {
                        tr!("Create")
                    })
                    .enabled(valid && ready && !busy),
                    cx.listener(|model, _, _, cx| model.submit_git_form(cx)),
                )
                .debug_selector(|| "git-submit".into()),
            ),
    )
    .into_any_element()
}

fn advance_focus(model: &AppModel, backwards: bool, window: &mut Window, cx: &mut App) {
    if let Some(Overlay::GitForm(form)) = &model.overlay {
        muxy_ui::form::advance_focus(&form.visible_fields(cx), backwards, window, cx);
    }
}

pub(crate) fn field(label: &str, input: AnyElement, model: &AppModel) -> gpui::Div {
    let selector = format!("git-field-{label}");
    div()
        .debug_selector(move || selector.clone())
        .flex()
        .flex_col()
        .gap(model.metrics.spacing3())
        .child(
            div()
                .text_size(model.metrics.font_footnote())
                .text_color(model.theme.fg_muted)
                .child(label.to_owned()),
        )
        .child(input)
}

fn branch_picker(
    form: &Form,
    base: bool,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let m = model.metrics;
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
    let control = controls::picker_trigger(
        Style {
            theme: &model.theme,
            metrics: &m,
        },
        if base { "git-base" } else { "git-existing" },
        &if base {
            tr!("Base branch")
        } else {
            tr!("Branch")
        },
        placeholder.as_ref().map_or(value, SharedString::as_str),
        None,
        form.chooser.is_some(),
        cx.listener(move |model, _, _, cx| model.choose_worktree_branch(base, cx)),
    );
    let label = if base {
        tr!("Base branch")
    } else {
        tr!("Branch")
    };
    let mut field = field(&label, control, model).relative();
    if let Some(chooser) = &form.chooser {
        field = field.child(
            deferred(
                anchored()
                    .anchor(Anchor::TopLeft)
                    .offset(point(px(0.0), m.control_medium() + m.spacing6()))
                    .snap_to_window_with_margin(px(8.0))
                    .child(chooser.clone()),
            )
            .with_priority(2),
        );
    }
    field.into_any_element()
}
