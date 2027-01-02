use muxy_ui::dialog::{ConfirmRole, ConfirmationResponse, Parent, Question, ask, choose};
use muxy_ui::runtime::{self, AsyncApp, Context};

use crate::l10n::{tr, tr_key, translate};
use crate::model::AppModel;
use crate::model::dialogs::DialogId;

impl AppModel {
    pub(crate) fn confirm_close(
        &mut self,
        tab: muxy_app_core::TabId,
        cx: &mut Context<Self>,
    ) -> DialogId {
        self.dismiss_overlay(cx);
        let (title, message, action) = self.close_question();
        self.ask_dialog(
            self.window_for_tab(tab),
            async move |parent, cx| prompt(parent, &title, &message, &action, cx).await,
            move |model, response, cx| model.finish_close_confirmation(tab, response, cx),
            cx,
        )
    }
}

fn program_label(program: &str) -> String {
    if program.is_empty() {
        tr!("A program").to_string()
    } else {
        format!("\u{201c}{program}\u{201d}")
    }
}

pub(crate) fn close_question(
    restart: bool,
    whole_tab: bool,
    tab: &str,
    tabs: usize,
    busy: &[(String, String)],
    busy_tabs: usize,
) -> (String, String, String) {
    let first = busy
        .first()
        .map_or_else(|| program_label(""), |(program, _)| program_label(program));
    if restart {
        return (
            tr!("Restart Terminal?").to_string(),
            tr!(
                "%@ is still running in this pane. Restarting the terminal ends it.",
                first
            )
            .to_string(),
            tr!("Restart Terminal").to_string(),
        );
    }
    if !whole_tab {
        return (
            tr!("Close Pane?").to_string(),
            tr!(
                "%@ is still running in this pane. Closing the pane ends it.",
                first
            )
            .to_string(),
            tr!("Close Pane").to_string(),
        );
    }
    if tabs > 1 {
        let list = busy
            .iter()
            .map(|(program, tab)| {
                if tab.is_empty() {
                    program_label(program)
                } else {
                    tr!("%@ in \u{201c}%@\u{201d}", program_label(program), tab).to_string()
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        return (
            tr!("Close %lld Tabs?", tabs).to_string(),
            tr!(
                "Still running in %lld of these tabs: %@. Closing the tabs ends them.",
                busy_tabs,
                list
            )
            .to_string(),
            tr!("Close Tabs").to_string(),
        );
    }
    let title = if tab.is_empty() {
        tr!("Close Tab?").to_string()
    } else {
        tr!("Close \u{201c}%@\u{201d}?", tab).to_string()
    };
    let message = if busy.len() > 1 {
        let list = busy
            .iter()
            .map(|(program, _)| program_label(program))
            .collect::<Vec<_>>()
            .join(", ");
        tr!(
            "%lld programs are still running in this tab: %@. Closing the tab ends them.",
            busy.len(),
            list
        )
    } else {
        tr!(
            "%@ is still running in this tab. Closing the tab ends it.",
            first
        )
    };
    (title, message.to_string(), tr!("Close Tab").to_string())
}

async fn prompt(
    parent: &Parent,
    title: &str,
    message: &str,
    action: &str,
    cx: &mut AsyncApp,
) -> Result<ConfirmationResponse, String> {
    let question = Question::Confirm {
        title,
        message,
        confirm: action,
        checkbox: Some(&tr!(
            "Don't ask again. You can turn this back on in Settings → General."
        )),
        role: ConfirmRole::DestructiveDefault,
    };
    let answer = ask(parent, question, cx)
        .await
        .map_err(|error| error.to_string())?;
    Ok(answer.map_or(ConfirmationResponse::Cancelled, |answer| {
        ConfirmationResponse::Confirmed {
            dont_ask_again: answer.ticked(),
        }
    }))
}

pub(crate) async fn prompt_server(
    parent: &Parent,
    restart: bool,
    name: Option<&str>,
    cx: &mut AsyncApp,
) -> Result<bool, String> {
    let title = match (restart, name) {
        (true, None) => tr!("Restart Server?"),
        (false, None) => tr!("Stop Server?"),
        (true, Some(name)) => tr!("Restart the Server on %@?", name),
        (false, Some(name)) => tr!("Stop the Server on %@?", name),
    };
    let label = if restart { tr!("Restart") } else { tr!("Stop") };
    let message = match name {
        Some(name) => tr!(
            "All running terminal sessions on %@ will end. Saved terminal output and settings will remain.",
            name
        ),
        None => tr!(
            "All running terminal sessions on this computer will end. Saved terminal output and settings will remain."
        ),
    };
    server_prompt(
        parent,
        &title,
        &label,
        &message,
        ConfirmRole::Destructive,
        cx,
    )
    .await
}

pub(crate) async fn prompt_install_server(
    parent: &Parent,
    name: &str,
    source: &crate::remote_install::Source,
    cx: &mut AsyncApp,
) -> Result<bool, String> {
    let title = tr!("Install muxy-server on %@?", name);
    let message = source.description(name);
    server_prompt(
        parent,
        &title,
        &tr!("Install"),
        &message,
        ConfirmRole::Normal,
        cx,
    )
    .await
}

pub(crate) async fn prompt_update_server(
    parent: &Parent,
    name: &str,
    running: &str,
    version: &str,
    cx: &mut AsyncApp,
) -> Result<bool, String> {
    let title = tr!("Update Muxy on %@?", name);
    let message = tr!(
        "Muxy %@ is downloaded from GitHub and replaces Muxy %@ there. Running terminals keep going, and its server switches to the new version once none are running.",
        version,
        running
    );
    server_prompt(
        parent,
        &title,
        &tr!("Update"),
        &message,
        ConfirmRole::Normal,
        cx,
    )
    .await
}

pub(crate) async fn prompt_forget_server(
    parent: &Parent,
    name: &str,
    cx: &mut AsyncApp,
) -> Result<bool, String> {
    let title = tr!("Forget %@?", name);
    let message = tr!("Its projects and layouts leave this app; nothing on the server changes.");
    server_prompt(
        parent,
        &title,
        &tr!("Forget"),
        &message,
        ConfirmRole::Destructive,
        cx,
    )
    .await
}

pub(crate) async fn prompt_forget_servers(
    parent: &Parent,
    count: usize,
    cx: &mut AsyncApp,
) -> Result<bool, String> {
    let title = tr!("Forget %lld Servers?", count);
    let message = tr!("Their projects and layouts leave this app; nothing on the servers changes.");
    server_prompt(
        parent,
        &title,
        &tr!("Forget"),
        &message,
        ConfirmRole::Destructive,
        cx,
    )
    .await
}

pub(crate) async fn prompt_revoke(
    parent: &Parent,
    device: &str,
    cx: &mut AsyncApp,
) -> Result<bool, String> {
    let title = tr!("Revoke %@?", device);
    let message = tr!("The client disconnects now and must be paired again to reconnect.");
    server_prompt(
        parent,
        &title,
        &tr!("Revoke"),
        &message,
        ConfirmRole::Destructive,
        cx,
    )
    .await
}

pub(crate) async fn prompt_add_marketplace(
    parent: &Parent,
    repository: &str,
    cx: &mut AsyncApp,
) -> Result<bool, String> {
    let title = tr!("Add %@?", repository);
    let message = tr!(
        "Browse will also list the extensions published in the GitHub repository %@. Muxy doesn't review them, and each one can ask for the permissions it lists. Install only from people you trust.",
        repository
    );
    server_prompt(
        parent,
        &title,
        &tr!("Add Marketplace"),
        &message,
        ConfirmRole::Normal,
        cx,
    )
    .await
}

pub(crate) async fn prompt_enable_push(parent: &Parent, cx: &mut AsyncApp) -> Result<bool, String> {
    let title = tr!("Turn On Push Notifications?");
    let message = tr!(
        "Paired phones that turn on notifications in the Muxy app hear when an agent needs attention or finishes. This computer encrypts each notification with a key only it and the phone have, then sends it through the Muxy relay at muxy.app to Apple or Google. The relay can't read it: it sees only that a notification was sent, and stores each phone's push token encrypted. Terminal output, prompts, and code are never sent."
    );
    server_prompt(
        parent,
        &title,
        &tr!("Turn On"),
        &message,
        ConfirmRole::Normal,
        cx,
    )
    .await
}

pub(crate) async fn prompt_pause_push(parent: &Parent, cx: &mut AsyncApp) -> Result<bool, String> {
    let title = tr!("Pause Push Notifications?");
    let message = tr!(
        "Paired phones stop getting notifications, and muxy.app forgets them. This computer keeps their registrations for 90 days, so turning this back on resumes them without reconnecting."
    );
    server_prompt(
        parent,
        &title,
        &tr!("Pause"),
        &message,
        ConfirmRole::Normal,
        cx,
    )
    .await
}

pub(crate) async fn prompt_reset_push(
    parent: &Parent,
    device: &str,
    cx: &mut AsyncApp,
) -> Result<bool, String> {
    let title = tr!("Reset Notifications for %@?", device);
    let message = tr!(
        "This computer forgets the phone's notification key and stops notifying it. The phone stays paired, and gets a new key the next time it connects."
    );
    server_prompt(
        parent,
        &title,
        &tr!("Reset"),
        &message,
        ConfirmRole::Destructive,
        cx,
    )
    .await
}

pub(crate) async fn prompt_reset_terminal(
    parent: &Parent,
    cx: &mut AsyncApp,
) -> Result<bool, String> {
    let title = tr!("Reset Terminal Settings?");
    let message =
        tr!("Every setting on the Terminal page, including key bindings, returns to its default.");
    server_prompt(
        parent,
        &title,
        &tr!("Reset"),
        &message,
        ConfirmRole::Destructive,
        cx,
    )
    .await
}

pub(crate) async fn prompt_end_all(parent: &Parent, cx: &mut AsyncApp) -> Result<bool, String> {
    let title = tr!("End All Sessions and Quit?");
    let message = tr!(
        "Every terminal on this computer ends, including those open in other windows, other apps and on phones. Running programs stop and can't be brought back. To keep them running, choose Quit instead."
    );
    server_prompt(
        parent,
        &title,
        &tr!("End All Sessions"),
        &message,
        ConfirmRole::Destructive,
        cx,
    )
    .await
}

pub(crate) async fn prompt_remove_extension(
    parent: &Parent,
    name: &str,
    unpacked: bool,
    cx: &mut AsyncApp,
) -> Result<bool, String> {
    let (title, label, message) = if unpacked {
        (
            tr!("Unload “%@”?", name),
            tr!("Unload"),
            tr!(
                "The extension stops and leaves Muxy, and every permission answer and secret saved for it is deleted. Its folder stays on disk, so you can load it again, but you will need to enter its secrets again."
            ),
        )
    } else {
        (
            tr!("Uninstall “%@”?", name),
            tr!("Uninstall"),
            tr!(
                "The extension and its files are deleted, along with every permission answer and secret saved for it. You can install it again from Browse."
            ),
        )
    };
    server_prompt(
        parent,
        &title,
        &label,
        &message,
        ConfirmRole::Destructive,
        cx,
    )
    .await
}

pub(crate) async fn prompt_delete(
    parent: &Parent,
    title: &str,
    message: &str,
    label: &str,
    cx: &mut AsyncApp,
) -> Result<bool, String> {
    server_prompt(parent, title, label, message, ConfirmRole::Destructive, cx).await
}

pub(crate) async fn prompt_replace_shortcut(
    parent: &Parent,
    message: &str,
    cx: &mut AsyncApp,
) -> Result<bool, String> {
    server_prompt(
        parent,
        &tr!("Replace Shortcut?"),
        &tr!("Replace"),
        message,
        ConfirmRole::Normal,
        cx,
    )
    .await
}

pub(crate) const BACKGROUND_TITLE: &str = tr_key!("Allow Muxy to Run in the Background?");
pub(crate) const OPEN_LOGIN_ITEMS: &str = tr_key!("Open Login Items");

pub(crate) async fn prompt_background_activity(
    parent: &Parent,
    cx: &mut AsyncApp,
) -> Result<bool, String> {
    let message = tr!(
        "macOS ended your terminals when Muxy quit, because Muxy isn't allowed to run in the background. To keep them running, allow Muxy to run in the background in Login Items settings."
    );
    let labels = [translate(OPEN_LOGIN_ITEMS), tr!("Not Now")];
    let labels = labels.each_ref().map(runtime::SharedString::as_str);
    let title = translate(BACKGROUND_TITLE);
    let answer = choose(parent, &title, &message, &labels, cx)
        .await
        .map_err(|error| error.to_string())?;
    Ok(answer == Some(0))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum UpdateChoice {
    Install,
    Schedule,
    CancelSchedule,
    EndSessions,
    Later,
}

pub(crate) async fn prompt_update(
    parent: &Parent,
    version: &str,
    compatible: bool,
    scheduled: bool,
    sessions: usize,
    cx: &mut AsyncApp,
) -> Result<UpdateChoice, String> {
    if compatible && !scheduled {
        return prompt_install(parent, version, cx).await;
    }
    let message = if scheduled {
        tr!(
            "Muxy %@ will install and restart the app when all terminal sessions end. Currently %lld sessions are running, including idle shells and detached sessions.",
            version,
            sessions
        )
    } else {
        tr!(
            "Muxy %@ requires a server restart. You can update automatically when all terminal sessions end, or end them now. Terminal panes will close. App-only panes and settings will remain.",
            version
        )
    };
    let labels = if scheduled {
        [
            tr!("Keep Waiting"),
            tr!("Update and End Sessions…"),
            tr!("Cancel Scheduled Update"),
        ]
    } else {
        [
            tr!("Update When Sessions End"),
            tr!("Update and End Sessions…"),
            tr!("Not Now"),
        ]
    };
    let labels = labels.each_ref().map(runtime::SharedString::as_str);
    let answer = choose(parent, &tr!("Muxy Update"), &message, &labels, cx)
        .await
        .map_err(|error| error.to_string())?;
    let choice = match (scheduled, answer) {
        (true, Some(2)) => UpdateChoice::CancelSchedule,
        (_, Some(1)) => UpdateChoice::EndSessions,
        (false, Some(0)) => UpdateChoice::Schedule,
        _ => UpdateChoice::Later,
    };
    if choice == UpdateChoice::EndSessions && !server_prompt(parent, &tr!("Update and End All Sessions?"), &tr!("Update and End Sessions"), &tr!("All terminal processes on this computer will end, including sessions used by other clients. Terminal panes will close. App-only panes and settings will remain."), ConfirmRole::Destructive, cx).await? {
        return Ok(UpdateChoice::Later);
    }
    Ok(choice)
}

const INSTALL: &str = tr_key!("Update and Restart App");

async fn prompt_install(
    parent: &Parent,
    version: &str,
    cx: &mut AsyncApp,
) -> Result<UpdateChoice, String> {
    let message = tr!(
        "Install Muxy %@ and restart the app? Running terminals will continue, and the server will update when all terminal sessions end. Restarting the server now ends all terminal sessions on this computer, including sessions used by other clients.",
        version
    );
    Ok(match install_prompt(parent, &message, cx).await? {
        Some(true) => UpdateChoice::EndSessions,
        Some(false) => UpdateChoice::Install,
        None => UpdateChoice::Later,
    })
}

async fn install_prompt(
    parent: &Parent,
    message: &str,
    cx: &mut AsyncApp,
) -> Result<Option<bool>, String> {
    let question = Question::Choose {
        title: &tr!("Muxy Update"),
        message,
        confirm: &translate(INSTALL),
        decline: &tr!("Not Now"),
        checkbox: &tr!("Also restart the server"),
    };
    let answer = ask(parent, question, cx)
        .await
        .map_err(|error| error.to_string())?;
    Ok(answer.map(|answer| answer.ticked()))
}

async fn server_prompt(
    parent: &Parent,
    title: &str,
    label: &str,
    message: &str,
    role: ConfirmRole,
    cx: &mut AsyncApp,
) -> Result<bool, String> {
    let question = Question::Confirm {
        title,
        message,
        confirm: label,
        checkbox: None,
        role,
    };
    let answer = ask(parent, question, cx)
        .await
        .map_err(|error| error.to_string())?;
    Ok(answer.is_some())
}
