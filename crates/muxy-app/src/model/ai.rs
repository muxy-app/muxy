use std::collections::HashMap;

use gpui::{Context, Window};
use muxy_protocol::{GitAction, GitPullRequestAction, ProjectId};
use muxy_ui::dialog::ADDITIONAL_PROMPT_LIMIT;
use muxy_ui::l10n::translate;
use muxy_ui::tr;

use super::{AppModel, Work, git::Presence};
use crate::ai::{Cancellation, Provider};
use crate::views::git::AiConfirmation;
use crate::views::overlays::Overlay;
use muxy_desktop_core::repository_actions::{self, Action, Outcome, Step};

pub(crate) struct Runtime {
    pub(crate) installed: Vec<Provider>,
    #[cfg(not(test))]
    installed_generation: u64,
    pub(crate) confirmation: Option<PendingConfirmation>,
    runs: HashMap<ProjectId, Run>,
    next: u64,
    pub(crate) anchors: [muxy_ui::popover::PopoverAnchor; 2],
}

pub(crate) struct PendingConfirmation {
    pub(crate) project: ProjectId,
    pub(crate) dialog: super::dialogs::DialogId,
}

struct Run {
    id: u64,
    action: Action,
    step: Step,
    cancellation: Cancellation,
}

impl Drop for Run {
    fn drop(&mut self) {
        self.cancellation.cancel();
    }
}

impl Default for Runtime {
    fn default() -> Self {
        Self {
            installed: if cfg!(test) {
                Vec::new()
            } else {
                Provider::installed()
            },
            #[cfg(not(test))]
            installed_generation: 0,
            confirmation: None,
            runs: HashMap::new(),
            next: 0,
            anchors: Default::default(),
        }
    }
}

pub(crate) enum Availability {
    Available(Provider),
    Disabled(String),
    Hidden,
}

impl Runtime {
    #[cfg(not(test))]
    pub(crate) fn refresh_installed(&mut self) {
        self.installed_generation = self.installed_generation.wrapping_add(1);
        self.installed = Provider::installed();
    }

    pub(crate) fn running(&self, project: ProjectId) -> bool {
        self.runs.contains_key(&project)
    }

    pub(crate) fn running_action(&self, project: ProjectId) -> Option<Action> {
        self.runs.get(&project).map(|run| run.action)
    }

    pub(crate) fn running_step(&self, project: ProjectId) -> Option<Step> {
        self.runs.get(&project).map(|run| run.step)
    }

    pub(crate) fn provider(
        &self,
        settings: &muxy_app_core::settings::Settings,
        action: Action,
    ) -> Result<Provider, String> {
        match settings
            .ai
            .providers
            .get(action.key())
            .filter(|id| !id.is_empty())
        {
            Some(id) => match crate::ai::provider(id) {
                None => Err(tr!(
                    "The selected AI provider \"%@\" is no longer supported. Choose another one in Settings → AI.",
                    id
                )
                .to_string()),
                Some(provider) if self.installed.contains(&provider) => Ok(provider),
                Some(provider) => Err(tr!(
                    "%@ CLI is not installed. Choose another provider or install its CLI.",
                    provider.name
                )
                .to_string()),
            },
            None => crate::ai::selected(&self.installed, None).ok_or_else(|| {
                tr!("Install a supported AI provider CLI or choose one in Settings → AI.").to_string()
            }),
        }
    }

    fn start(&mut self, project: ProjectId, id: u64, action: Action) -> Cancellation {
        let cancellation = Cancellation::default();
        self.runs.insert(
            project,
            Run {
                id,
                action,
                step: Step::Reading,
                cancellation: cancellation.clone(),
            },
        );
        cancellation
    }

    fn advance(&mut self, project: ProjectId, id: u64, step: Step) {
        if let Some(run) = self.runs.get_mut(&project).filter(|run| run.id == id) {
            run.step = step;
        }
    }

    fn finish(&mut self, project: ProjectId, id: u64) {
        if self.runs.get(&project).is_some_and(|run| run.id == id) {
            self.runs.remove(&project);
        }
    }
}

impl AppModel {
    #[cfg(not(test))]
    pub(crate) fn refresh_ai_installed(&mut self, cx: &mut Context<Self>) {
        self.ai.refresh_installed();
        self.sync_preferences(cx);
    }

    #[cfg(not(test))]
    pub(crate) fn discover_ai_providers(&self, cx: &mut Context<Self>) {
        let generation = self.ai.installed_generation;
        cx.spawn(async move |this, cx| {
            let installed = crate::ai::run(|| Ok(Provider::discover())).await;
            if let Ok(installed) = installed {
                let _ = this.update(cx, |model, cx| {
                    let previous = model.ai.installed.clone();
                    if model.ai.installed_generation == generation {
                        model.ai.installed = installed;
                    } else {
                        model.ai.refresh_installed();
                    }
                    if model.ai.installed != previous {
                        model.sync_preferences(cx);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub(crate) fn set_ai_provider(&mut self, action: Action, id: &str, cx: &mut Context<Self>) {
        if !id.is_empty() && crate::ai::provider(id).is_none() {
            return;
        }
        self.save_ai_entry(
            "providers",
            action.key(),
            Some(id).filter(|id| !id.is_empty()),
            cx,
        );
    }

    pub(crate) fn set_prompt_provider(&mut self, id: &str, cx: &mut Context<Self>) {
        if !id.is_empty() && crate::ai::provider(id).is_none() {
            return;
        }
        self.save_ai_entry(
            "providers",
            crate::prompt::PROMPT_PROVIDER,
            Some(id).filter(|id| !id.is_empty()),
            cx,
        );
    }

    fn save_ai_entry(
        &mut self,
        table: &str,
        key: &str,
        value: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        match muxy_app_core::settings::Settings::save_ai_entry(
            &self.path.with_file_name("settings.toml"),
            table,
            key,
            value,
        ) {
            Ok(saved) => self.settings.ai = saved,
            Err(error) => self.fail(
                tr!("Could not save AI settings: %@", error.to_string()).to_string(),
                cx,
            ),
        }
        self.sync_preferences(cx);
        cx.notify();
    }

    pub(crate) fn ai_availability(&self, action: Action) -> Availability {
        let Some(project) = self.state.current_project_id() else {
            return Availability::Hidden;
        };
        let Some(repository) = self.git.projects.get(&project) else {
            return Availability::Hidden;
        };
        let Some(summary) = &repository.summary else {
            return Availability::Hidden;
        };
        if action == Action::CreatePullRequest
            && repository.pull_request_presence() != Presence::None
        {
            return Availability::Hidden;
        }
        if let Some(running) = self.ai.running_action(project) {
            return Availability::Disabled(if running == action {
                tr!("%@ is running", &translate(action.settings_title())).to_string()
            } else {
                tr!("Wait for the current AI action to finish").to_string()
            });
        }
        if !self.session_listing_ready() {
            return Availability::Disabled(tr!("Connect to the server first").to_string());
        }
        if repository.busy() {
            return Availability::Disabled(
                tr!("Wait for the current Git action to finish").to_string(),
            );
        }
        let Some(_) = &summary.branch else {
            return Availability::Disabled(match action {
                Action::Commit => tr!("Switch to a branch before committing").to_string(),
                Action::CreatePullRequest => {
                    tr!("Switch to a branch before creating a pull request").to_string()
                }
            });
        };
        if summary.conflicted > 0 {
            return Availability::Disabled(tr!("Resolve merge conflicts first").to_string());
        }
        if summary.changed == 0 {
            return Availability::Disabled(tr!("The working tree is clean.").to_string());
        }
        match self.ai.provider(&self.settings, action) {
            Ok(provider) => Availability::Available(provider),
            Err(reason) => Availability::Disabled(reason),
        }
    }

    pub(crate) fn open_ai_action(
        &mut self,
        action: Action,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.ai.confirmation.is_some() {
            return;
        }
        #[cfg(not(test))]
        self.ai.refresh_installed();
        let provider = match self.ai_availability(action) {
            Availability::Available(provider) => provider,
            Availability::Disabled(reason) => {
                self.fail_detail(
                    tr!("Couldn't start %@", &translate(action.settings_title())).to_string(),
                    &reason,
                    cx,
                );
                return;
            }
            Availability::Hidden => return,
        };
        let Some(project) = self.state.current_project_id() else {
            return;
        };
        let Some(summary) = self
            .git
            .projects
            .get(&project)
            .and_then(|repository| repository.summary.clone())
        else {
            return;
        };
        let Some(branch) = summary.branch else {
            return;
        };
        let providers = match action {
            Action::Commit => self.ai.installed.clone(),
            Action::CreatePullRequest => Vec::new(),
        };
        let confirmation = AiConfirmation {
            project,
            action,
            provider,
            providers,
            choices: self.settings.ai.commit,
            staged: summary.staged > 0,
            branch,
            head: summary.head,
        };
        self.dismiss_overlay(cx);
        let dialog = self.ask_dialog(
            self.window,
            async move |parent, cx| {
                let response = confirmation.prompt(parent, cx).await;
                (confirmation, response)
            },
            move |model, (mut confirmation, response), cx| {
                model.ai.confirmation = None;
                match response {
                    Ok(Some(response)) => {
                        confirmation.confirm(&response);
                        model.remember_commit_choices(&confirmation, cx);
                        model.advance_ai_action(confirmation, &response.prompt, cx);
                    }
                    Ok(None) => {}
                    Err(error) => model.fail_detail(
                        tr!("Couldn't start %@", &translate(action.settings_title())).to_string(),
                        &error,
                        cx,
                    ),
                }
            },
            cx,
        );
        self.ai.confirmation = Some(PendingConfirmation { project, dialog });
    }

    fn remember_commit_choices(&mut self, confirmation: &AiConfirmation, cx: &mut Context<Self>) {
        if confirmation.action != Action::Commit {
            return;
        }
        if self.ai.provider(&self.settings, Action::Commit).ok() != Some(confirmation.provider) {
            self.set_ai_provider(Action::Commit, confirmation.provider.id, cx);
        }
        if self.settings.ai.commit == confirmation.choices {
            return;
        }
        match muxy_app_core::settings::Settings::save_commit_choices(
            &self.path.with_file_name("settings.toml"),
            confirmation.choices,
        ) {
            Ok(saved) => self.settings.ai = saved,
            Err(error) => self.fail(
                tr!("Could not save AI settings: %@", error.to_string()).to_string(),
                cx,
            ),
        }
    }

    fn with_client<T: Send + 'static>(
        &mut self,
        project: ProjectId,
        cx: &mut Context<Self>,
        operation: impl FnOnce(muxy_client::Client) -> Result<T, String> + Send + 'static,
        finish: impl FnOnce(&mut Self, Result<T, String>, &mut Context<Self>) + 'static,
    ) {
        let (sender, receiver) = async_channel::bounded(1);
        self.send(
            self.project_server_or_local(project),
            Work::ExtensionClient(sender),
            cx,
        );
        cx.spawn(async move |this, cx| {
            let result = match receiver.recv().await {
                Ok(Some(client)) => crate::ai::run(move || operation(client)).await,
                _ => Err(tr!("Connect to the server first").to_string()),
            };
            let _ = this.update(cx, |model, cx| finish(model, result, cx));
        })
        .detach();
    }

    pub(crate) fn save_project_pr_prompt(&mut self, reset: bool, cx: &mut Context<Self>) {
        let Some(Overlay::AiProvider(menu)) = &self.overlay else {
            return;
        };
        let Some(input) = &menu.prompt else {
            return;
        };
        let text = input.read(cx).text();
        if !reset && text.trim().is_empty() {
            return;
        }
        let key = menu.project.to_string();
        match muxy_app_core::settings::Settings::save_ai_entry(
            &self.path.with_file_name("settings.toml"),
            "project_pr_prompts",
            &key,
            (!reset).then_some(text),
        ) {
            Ok(saved) => {
                self.settings.ai = saved;
                self.dismiss_overlay(cx);
            }
            Err(error) => self.fail(
                tr!("Could not save project prompt: %@", error.to_string()).to_string(),
                cx,
            ),
        }
    }

    pub(crate) fn ai_prompt_project(&self, project: ProjectId) -> ProjectId {
        self.state
            .project(project)
            .and_then(|project| project.parent_id)
            .unwrap_or(project)
    }

    pub(crate) fn configured_ai_prompt(
        &self,
        action: Action,
        project: Option<ProjectId>,
    ) -> String {
        project
            .filter(|_| action == Action::CreatePullRequest)
            .and_then(|project| {
                self.settings
                    .ai
                    .project_pr_prompts
                    .get(&self.ai_prompt_project(project).to_string())
            })
            .filter(|prompt| !prompt.trim().is_empty())
            .or_else(|| {
                self.settings
                    .ai
                    .prompts
                    .get(action.key())
                    .filter(|prompt| !prompt.trim().is_empty())
            })
            .cloned()
            .unwrap_or_else(|| action.default_prompt().into())
    }

    fn advance_ai_action(
        &mut self,
        confirmation: AiConfirmation,
        additional: &str,
        cx: &mut Context<Self>,
    ) {
        let choices = confirmation.commit_choices();
        let AiConfirmation {
            project,
            action,
            provider,
            branch,
            head,
            ..
        } = confirmation;
        let valid = self.state.current_project_id() == Some(project)
            && matches!(self.ai_availability(action), Availability::Available(_))
            && self
                .git
                .projects
                .get(&project)
                .and_then(|repository| repository.summary.as_ref())
                .is_some_and(|summary| {
                    summary.branch.as_deref() == Some(&branch) && summary.head == head
                });
        if !valid {
            self.fail(
                tr!(
                    "%@ is no longer available. Try again.",
                    &translate(action.settings_title())
                )
                .to_string(),
                cx,
            );
            return;
        }
        let configured = self.configured_ai_prompt(action, Some(project));
        let instructions = ai_instructions(&configured, additional);
        let Some(directory) = self
            .state
            .current_project()
            .map(|project| project.directory.clone())
        else {
            return;
        };
        self.ai.next += 1;
        let id = self.ai.next;
        let cancellation = self.ai.start(project, id, action);
        let (progress, steps) = async_channel::unbounded();
        cx.spawn(async move |model, cx| {
            while let Ok(step) = steps.recv().await {
                let updated = model.update(cx, |model, cx| {
                    model.ai.advance(project, id, step);
                    cx.notify();
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();
        self.with_client(
            project,
            cx,
            move |client| {
                let report = |step| {
                    let _ = progress.try_send(step);
                };
                let plan = repository_actions::prepare(
                    &client,
                    project,
                    action,
                    choices,
                    &branch,
                    head.as_deref(),
                )?;
                report(Step::Writing);
                let prompt = repository_actions::prompt(&plan, &instructions);
                let output = provider.generate(&prompt, &directory, &cancellation)?;
                let draft = repository_actions::parse_draft(&plan, &output)?;
                Ok(repository_actions::apply(&client, &plan, &draft, report))
            },
            move |model, result, cx| model.ai_applied(id, project, action, result, cx),
        );
        cx.notify();
    }

    fn ai_applied(
        &mut self,
        id: u64,
        project: ProjectId,
        action: Action,
        result: Result<Result<Outcome, repository_actions::Failure>, String>,
        cx: &mut Context<Self>,
    ) {
        self.ai.finish(project, id);
        let elsewhere = (self.state.current_project_id() != Some(project))
            .then(|| {
                self.state
                    .project(project)
                    .map(|record| record.name.clone())
            })
            .flatten();
        let located = |detail: String| match &elsewhere {
            Some(name) => format!("{name}: {detail}"),
            None => detail,
        };
        match result {
            Ok(Ok(Outcome::Committed {
                hash,
                branch,
                pushed,
            })) => {
                let short = &hash[..hash.len().min(7)];
                let (title, detail) = match pushed {
                    Some(destination) => (
                        tr!("Committed and pushed"),
                        format!("{short} → {}/{}", destination.remote, destination.branch),
                    ),
                    None => (
                        tr!("Committed locally"),
                        tr!("%@ on %@", short, &branch).to_string(),
                    ),
                };
                self.show_toast(title.to_string(), Some(located(detail)), cx);
            }
            Ok(Ok(Outcome::PullRequest(url))) => {
                self.notifications.inform(
                    &format!("pull-request:{url}"),
                    &tr!("Pull request created"),
                    &url,
                );
                self.show_toast(
                    tr!("Pull request created").to_string(),
                    Some(located(url)),
                    cx,
                );
            }
            Ok(Err(failure)) => {
                self.fail_detail(failure.title, &located(failure.detail), cx);
            }
            Err(error) => self.fail_detail(
                match action {
                    Action::Commit => tr!("Couldn't commit"),
                    Action::CreatePullRequest => tr!("Couldn't create pull request"),
                }
                .to_string(),
                &located(error),
                cx,
            ),
        }
        self.queue_git_refresh(
            project,
            vec![
                GitAction::Summary,
                GitAction::Branches,
                GitAction::PullRequest(GitPullRequestAction::Info),
            ],
            cx,
        );
        cx.notify();
    }
}

fn ai_instructions(configured: &str, additional: &str) -> String {
    let additional: String = additional.chars().take(ADDITIONAL_PROMPT_LIMIT).collect();
    let additional = additional.trim();
    if additional.is_empty() {
        configured.into()
    } else {
        format!("{configured}\n\n{additional}")
    }
}
