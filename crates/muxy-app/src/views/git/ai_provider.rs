use muxy_protocol::ProjectId;
use muxy_ui::activity::{LampSize, lamp};
use muxy_ui::components::IconGlyph;
use muxy_ui::icon::Icon;
use muxy_ui::menu::{FlatMenu, Host, Item, List, Popup};
use muxy_ui::popover::Popover;
use muxy_ui::runtime::{
    self, AnyElement, AppContext, Context, Entity, FluentBuilder, Focusable, FontWeight,
    IntoElement, Role, Subscription, Window, px,
};
use muxy_ui::text_input::{InputEvent, TextInput};
use muxy_ui::{Align, Direction, Length, Paint, Space, Spacer, Stack, TextStyle, controls};

use crate::ai::{PROVIDERS, Provider};
use crate::l10n::{tr, tr_key, translate};
use crate::model::AppModel;
use crate::views::menu;
use crate::views::overlays::{Dismissal, Mark, Overlay, OverlayView, Placement};
use muxy_desktop_core::repository_actions::Action;

#[derive(Clone, Copy)]
enum Choice {
    Provider(Option<&'static Provider>),
    Prompt,
}

pub(crate) struct AiProviderMenu {
    pub(crate) action: Action,
    pub(crate) project: ProjectId,
    pub(crate) prompt: Option<Entity<TextInput>>,
    choices: Box<FlatMenu<Choice>>,
    subscription: Option<Subscription>,
}

impl Host<Choice, false> for AppModel {
    fn menu(&mut self) -> Option<&mut FlatMenu<Choice>> {
        match &mut self.overlay {
            Some(Overlay::AiProvider(menu)) if menu.prompt.is_none() => Some(&mut menu.choices),
            _ => None,
        }
    }

    fn finish(&mut self, choice: Option<Choice>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Overlay::AiProvider(menu)) = &self.overlay else {
            return;
        };
        match choice {
            Some(Choice::Prompt) => return self.edit_project_pr_prompt(window, cx),
            Some(Choice::Provider(provider)) => {
                self.set_ai_provider(menu.action, provider.map_or("", |p| p.id), cx);
            }
            None => {}
        }
        self.dismiss_overlay(cx);
    }
}

impl AppModel {
    pub(crate) fn open_ai_provider_menu(
        &mut self,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(project) = self.state.current_project_id() else {
            return;
        };
        if self.ai.running(project) {
            return;
        }
        if matches!(&self.overlay, Some(Overlay::AiProvider(menu)) if menu.action == action) {
            self.dismiss_overlay(cx);
            return;
        }
        #[cfg(not(test))]
        self.ai.refresh_installed();
        self.dismiss_overlay(cx);
        let configured = self
            .settings
            .ai
            .providers
            .get(action.key())
            .map_or("", String::as_str);
        let selected = if configured.is_empty() {
            self.ai.installed.first().copied()
        } else {
            crate::ai::provider(configured)
        };
        let auto = selected.map_or_else(|| tr!("Auto"), |p| tr!("Auto · %@", p.name));
        let mut items = vec![
            Item::heading(translate(action.settings_title())),
            Item::action(auto, Choice::Provider(None)).checked_if(configured.is_empty()),
        ];
        for (i, provider) in PROVIDERS.iter().enumerate() {
            let label = if self.ai.installed.contains(provider) {
                provider.name.into()
            } else {
                tr!("%@ · Not installed", provider.name)
            };
            items.push(
                Item::action(label, Choice::Provider(Some(provider)))
                    .checked_if(configured == provider.id)
                    .separated_if(i == 0),
            );
        }
        if action == Action::CreatePullRequest {
            items
                .push(Item::action(tr!("Edit Project Prompt…"), Choice::Prompt).separated_if(true));
        }
        self.open_overlay(
            Overlay::AiProvider(AiProviderMenu {
                action,
                project: self.ai_prompt_project(project),
                prompt: None,
                choices: Box::new(FlatMenu::new(items, runtime::Point::default())),
                subscription: None,
            }),
            cx,
        );
        self.overlay_focus.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn edit_project_pr_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Overlay::AiProvider(menu)) = &self.overlay else {
            return;
        };
        let text = self.configured_ai_prompt(Action::CreatePullRequest, Some(menu.project));
        let input = cx.new(|cx| {
            TextInput::new(controls::ControlSize::Small.input_style(&self.style()), cx)
                .with_font_family(muxy_ui::font::monospace())
                .multiline()
                .with_accessible_label(tr_key!("Create PR Prompt"))
                .with_accessibility_id("settings-area-ai-project-pr-prompt")
                .with_text(text)
        });
        let subscription =
            cx.subscribe_in(&input, window, |model, _, event, window, cx| match event {
                InputEvent::Submitted => model.save_project_pr_prompt(false, cx),
                InputEvent::Cancelled => model.cancel_project_pr_prompt(window, cx),
                InputEvent::Changed => cx.notify(),
            });
        input.focus_handle(cx).focus(window, cx);
        if let Some(Overlay::AiProvider(menu)) = &mut self.overlay {
            menu.prompt = Some(input);
            menu.subscription = Some(subscription);
        }
        cx.notify();
    }

    fn cancel_project_pr_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Overlay::AiProvider(menu)) = &mut self.overlay {
            menu.prompt = None;
            menu.subscription = None;
        }
        self.overlay_focus.focus(window, cx);
        cx.notify();
    }
}

fn provider_icon(provider: Option<Provider>, model: &AppModel) -> AnyElement {
    let size = model.metrics.icon_md();
    match provider {
        None => IconGlyph::new(Icon::Sparkles, size, model.theme.fg).into_any_element(),
        Some(provider) => {
            let path = crate::assets::provider_icon_path(provider.id);
            if provider.id == "claude" {
                muxy_ui::Image::asset(&model.style(), path)
                    .size(size)
                    .into_any_element()
            } else {
                muxy_ui::Image::svg(&model.style(), path, Paint::Fg)
                    .size(size)
                    .into_any_element()
            }
        }
    }
}

impl OverlayView for AiProviderMenu {
    fn render(
        &self,
        _: Option<Mark>,
        model: &AppModel,
        window: &Window,
        cx: &mut Context<AppModel>,
    ) -> AnyElement {
        render_provider_menu(self, model, window, cx)
    }

    fn placement(&self, model: &AppModel) -> Placement {
        Placement::StatusBar(model.ai.anchors[self.action.index()].clone())
    }

    fn marks_bounds(&self, _: &AppModel) -> bool {
        true
    }

    fn on_dismiss(&self, model: &mut AppModel, _: &mut Context<AppModel>) -> Dismissal {
        super::end_git_interaction(model)
    }

    fn holds_typed_text(&self, _: &AppModel, cx: &runtime::App) -> bool {
        self.prompt
            .as_ref()
            .is_some_and(|input| input.read(cx).edited())
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "Declarative provider menu and project prompt editor"
)]
fn render_provider_menu(
    menu: &AiProviderMenu,
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let m = model.metrics;
    let theme = &model.theme;
    let style = &model.style();
    let project_name = model
        .state
        .project(menu.project)
        .map_or("", |project| project.name.as_str());
    let overridden = model
        .settings
        .ai
        .project_pr_prompts
        .get(&menu.project.to_string())
        .is_some_and(|prompt| !prompt.trim().is_empty());
    let Some(input) = &menu.prompt else {
        let popup = Popup {
            theme,
            metrics: m,
            focus: &model.overlay_focus,
        };
        return popup
            .list(
                &menu.choices,
                List::Anchored("ai-provider-menu"),
                window,
                cx,
                |choice, label, row| {
                    let row = row.min_width(Length::scaled(220.0));
                    match choice {
                        Choice::Provider(provider) => {
                            let id = provider.map_or("", |p| p.id);
                            let key = if id.is_empty() { "auto" } else { id };
                            row.accessibility_id(format!("ai-provider-{key}"))
                                .test_selector(move || format!("ai-provider-{id}"))
                                .child(provider_icon(provider.copied(), model))
                                .child(label)
                        }
                        Choice::Prompt => {
                            let row = row
                                .accessibility_id("ai-project-prompt-edit")
                                .test_selector(|| "ai-project-prompt-edit".into());
                            row.description(project_name.to_owned())
                                .height(Length::scaled(44.0))
                                .child(IconGlyph::new(Icon::Quote, m.icon_md(), theme.fg))
                                .child(
                                    Stack::new(style)
                                        .direction(Direction::Column)
                                        .gap(Space::S1)
                                        .child(label)
                                        .child(
                                            Stack::block(style)
                                                .text_style(TextStyle::CAPTION)
                                                .text_paint(Paint::FgMuted)
                                                .child(project_name.to_owned()),
                                        ),
                                )
                                .child(Stack::block(style).flexible().min_width(Space::S6))
                                .when(overridden, |row| {
                                    row.child(lamp(style, LampSize::ExtraSmall, Paint::Accent))
                                })
                        }
                    }
                },
            )
            .into_any_element();
    };
    Popover::new(style)
        .scroll("ai-provider-menu")
        .role(Role::Dialog)
        .label(tr!("Create PR Prompt"))
        .test_selector(|| "ai-provider-menu".into())
        .key_context(muxy_ui::menu::KEY_CONTEXT)
        .contain_focus(&model.overlay_focus)
        .max_height((window.viewport_size().height - m.scaled(40.0)).max(px(0.0)))
        .on_press(runtime::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_key_down(cx.listener(|model, event: &runtime::KeyDownEvent, _, cx| {
            if event.keystroke.key == "enter" && event.keystroke.modifiers.secondary(cx) {
                cx.stop_propagation();
                model.save_project_pr_prompt(false, cx);
            }
        }))
        .on_action(cx.listener(|model, _: &menu::DismissMenu, window, cx| {
            if !model
                .overlay
                .as_ref()
                .is_some_and(|overlay| overlay.view().holds_typed_text(model, cx))
            {
                model.cancel_project_pr_prompt(window, cx);
            }
        }))
        .on_action(cx.listener(|model, _: &menu::ConfirmHighlighted, _, cx| {
            model.save_project_pr_prompt(false, cx);
        }))
        .width(m.scaled(360.0).min(window.viewport_size().width - px(16.0)))
        .gap(Space::S4)
        .child(
            Popover::new(style)
                .header()
                .direction(Direction::Column)
                .align(Align::Start)
                .gap(Space::S1)
                .child(
                    Stack::block(style)
                        .text_style(TextStyle::EMPHASIS.weight(FontWeight::SEMIBOLD))
                        .text_paint(Paint::Fg)
                        .child(tr!("Create PR Prompt")),
                )
                .child(
                    Stack::block(style)
                        .text_style(TextStyle::CAPTION)
                        .text_paint(Paint::FgMuted)
                        .child(project_name.to_owned()),
                ),
        )
        .child(
            Popover::new(style)
                .body()
                .child(
                    controls::text_area(
                        style,
                        "ai-project-pr-prompt",
                        input,
                        Some(style.metrics.scaled(166.0)),
                    )
                    .size(controls::ControlSize::Small),
                )
                .child(
                    Stack::block(style)
                        .text_style(TextStyle::CAPTION)
                        .text_paint(Paint::FgMuted)
                        .child(tr!(
                            "This prompt overrides Settings → AI only for this project."
                        )),
                ),
        )
        .child(
            Popover::new(style)
                .footer()
                .child(
                    controls::Button::new(
                        style,
                        "settings-button-ai-project-prompt-reset",
                        &tr!("Use Global Prompt"),
                    )
                    .size(controls::ControlSize::Small)
                    .enabled(overridden)
                    .on_activate(
                        cx.listener(|model, _, _, cx| model.save_project_pr_prompt(true, cx)),
                    )
                    .text_paint(Paint::Accent),
                )
                .child(Spacer::new(style))
                .child(
                    controls::Button::new(
                        style,
                        "settings-button-ai-project-prompt-cancel",
                        &tr!("Cancel"),
                    )
                    .size(controls::ControlSize::Small)
                    .on_activate(cx.listener(|model, _, window, cx| {
                        model.cancel_project_pr_prompt(window, cx);
                    })),
                )
                .child(
                    controls::Button::new(
                        style,
                        "settings-button-ai-project-prompt-save",
                        &tr!("Save"),
                    )
                    .size(controls::ControlSize::Small)
                    .kind(controls::ButtonKind::Primary)
                    .enabled(!input.read(cx).text().trim().is_empty())
                    .on_activate(
                        cx.listener(|model, _, _, cx| model.save_project_pr_prompt(false, cx)),
                    ),
                ),
        )
        .into_any_element()
}
