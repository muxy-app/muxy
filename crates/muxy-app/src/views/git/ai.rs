use muxy_app_core::settings::CommitChoices;
use muxy_protocol::ProjectId;
use muxy_ui::dialog::{
    Parent, PromptCheckbox, PromptChoices, PromptPicker, PromptResponse, Question, ask,
};
use muxy_ui::runtime::AsyncApp;

use crate::ai::Provider;
use crate::l10n::{tr, translate};
use muxy_desktop_core::repository_actions::Action;

pub(crate) struct AiConfirmation {
    pub(crate) project: ProjectId,
    pub(crate) action: Action,
    pub(crate) provider: Provider,
    pub(crate) providers: Vec<Provider>,
    pub(crate) choices: CommitChoices,
    pub(crate) staged: bool,
    pub(crate) branch: String,
    pub(crate) head: Option<String>,
}

impl AiConfirmation {
    fn title(&self) -> String {
        match self.action {
            Action::Commit => tr!("Commit to \"%@\"?", &self.branch).into(),
            Action::CreatePullRequest => {
                tr!("Create a pull request from \"%@\"?", &self.branch).into()
            }
        }
    }

    fn message(&self) -> String {
        match self.action {
            Action::Commit => {
                tr!("Muxy will ask the AI provider for a commit message, then commit.").into()
            }
            Action::CreatePullRequest => tr!(
                "Muxy will stage all changes, ask %@ for a branch name, title, and summary, then create the branch, commit, push, and open the pull request on GitHub.",
                self.provider.name
            )
            .into(),
        }
    }

    fn prompt_choices(&self) -> PromptChoices {
        if self.action != Action::Commit {
            return PromptChoices::default();
        }
        PromptChoices {
            picker: Some(PromptPicker {
                label: tr!("AI Provider").into(),
                items: self
                    .providers
                    .iter()
                    .map(|provider| provider.name.into())
                    .collect(),
                selected: self
                    .providers
                    .iter()
                    .position(|provider| *provider == self.provider)
                    .unwrap_or_default(),
            }),
            checkboxes: vec![
                PromptCheckbox {
                    label: tr!("Include unstaged changes").into(),
                    checked: self.commit_choices().include_unstaged,
                    enabled: self.staged,
                },
                PromptCheckbox {
                    label: tr!("Push after committing").into(),
                    checked: self.choices.push,
                    enabled: true,
                },
            ],
        }
    }

    pub(crate) fn confirm(&mut self, response: &PromptResponse) {
        if let Some(provider) = response.picked.and_then(|index| self.providers.get(index)) {
            self.provider = *provider;
        }
        if let [include_unstaged, push] = response.checked[..] {
            if self.staged {
                self.choices.include_unstaged = include_unstaged;
            }
            self.choices.push = push;
        }
    }

    pub(crate) fn commit_choices(&self) -> CommitChoices {
        match self.action {
            Action::Commit => CommitChoices {
                include_unstaged: self.choices.include_unstaged || !self.staged,
                push: self.choices.push,
            },
            Action::CreatePullRequest => CommitChoices::default(),
        }
    }

    pub(crate) async fn prompt(
        &self,
        parent: &Parent,
        cx: &mut AsyncApp,
    ) -> Result<Option<PromptResponse>, String> {
        let question = Question::Prompt {
            title: &self.title(),
            message: &self.message(),
            confirm: &translate(self.action.settings_title()),
            choices: &self.prompt_choices(),
        };
        ask(parent, question, cx)
            .await
            .map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn confirmation(staged: bool) -> AiConfirmation {
        let providers = crate::ai::PROVIDERS[..2].to_vec();
        AiConfirmation {
            project: ProjectId::new(),
            action: Action::Commit,
            provider: providers[0],
            providers,
            choices: CommitChoices {
                include_unstaged: false,
                push: true,
            },
            staged,
            branch: "feature".into(),
            head: None,
        }
    }

    fn response(picked: usize, checked: [bool; 2]) -> PromptResponse {
        PromptResponse {
            prompt: String::new(),
            picked: Some(picked),
            checked: checked.to_vec(),
        }
    }

    #[test]
    fn nothing_staged_includes_unstaged_changes_but_keeps_the_remembered_choice() {
        let mut confirmation = confirmation(false);
        let checkbox = &confirmation.prompt_choices().checkboxes[0];
        assert!(checkbox.checked && !checkbox.enabled);

        confirmation.confirm(&response(1, [true, true]));

        assert!(!confirmation.choices.include_unstaged);
        assert!(confirmation.commit_choices().include_unstaged);
    }
}
