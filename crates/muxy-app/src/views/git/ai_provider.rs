use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, AppContext, Context, Entity, Focusable, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Role, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Window, div, px, svg,
};
use muxy_protocol::ProjectId;
use muxy_ui::components::{IconGlyph, v_flex};
use muxy_ui::controls::{self, Style};
use muxy_ui::icon::Icon;
use muxy_ui::l10n::{tr_key, translate};
use muxy_ui::menu::{FlatMenu, Host, Item, List, Popup};
use muxy_ui::popover;
use muxy_ui::text_input::{InputEvent, InputStyle, TextInput};
use muxy_ui::tr;

use crate::ai::{PROVIDERS, Provider};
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
                choices: Box::new(FlatMenu::new(items, gpui::Point::default())),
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
            TextInput::new(InputStyle::field(&self.theme, &self.metrics), cx)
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

pub(crate) fn provider_icon_path(provider: Provider) -> SharedString {
    let name = if provider.id == "droid" {
        "factory"
    } else {
        provider.id
    };
    SharedString::from(format!("icons/provider-{name}.svg"))
}

fn provider_icon(provider: Option<Provider>, model: &AppModel) -> AnyElement {
    let size = model.metrics.icon_md();
    match provider {
        None => IconGlyph::new(Icon::Sparkles, size, model.theme.fg).into_any_element(),
        Some(provider) => {
            let path = provider_icon_path(provider);
            if provider.id == "claude" {
                gpui::img(path).size(size).into_any_element()
            } else {
                svg()
                    .path(path)
                    .size(size)
                    .text_color(model.theme.fg)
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
        Placement::Above(model.ai.anchors[self.action.index()].clone())
    }

    fn marks_bounds(&self, _: &AppModel) -> bool {
        true
    }

    fn on_dismiss(&self, model: &mut AppModel, _: &mut Context<AppModel>) -> Dismissal {
        super::end_git_interaction(model)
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
    let style = Style { theme, metrics: &m };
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
                    let row = row.min_w(m.scaled(220.0));
                    match choice {
                        Choice::Provider(provider) => {
                            let id = provider.map_or("", |p| p.id);
                            let key = if id.is_empty() { "auto" } else { id };
                            row.accessibility_id(format!("ai-provider-{key}"))
                                .debug_selector(move || format!("ai-provider-{id}"))
                                .child(provider_icon(provider.copied(), model))
                                .child(div().text_size(m.font_body()).child(label))
                        }
                        Choice::Prompt => {
                            let row = row
                                .accessibility_id("ai-project-prompt-edit")
                                .debug_selector(|| "ai-project-prompt-edit".into());
                            row.aria_description(project_name.to_owned())
                                .h(m.scaled(44.0))
                                .child(IconGlyph::new(Icon::Quote, m.icon_md(), theme.fg))
                                .child(
                                    v_flex().gap(m.spacing1()).child(label).child(
                                        div()
                                            .text_size(m.font_caption())
                                            .text_color(theme.fg_muted)
                                            .child(project_name.to_owned()),
                                    ),
                                )
                                .child(div().flex_1().min_w(m.spacing6()))
                                .when(overridden, |row| {
                                    row.child(
                                        div().size(m.scaled(6.0)).rounded_full().bg(theme.accent),
                                    )
                                })
                        }
                    }
                },
            )
            .into_any_element();
    };
    popover::surface(theme, m)
        .id("ai-provider-menu")
        .role(Role::Dialog)
        .aria_label(tr!("Create PR Prompt"))
        .debug_selector(|| "ai-provider-menu".into())
        .key_context("Menu")
        .track_focus(&model.overlay_focus)
        .max_h((window.viewport_size().height - m.scaled(40.0)).max(px(0.0)))
        .overflow_y_scroll()
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_action(cx.listener(|model, _: &menu::DismissMenu, window, cx| {
            model.cancel_project_pr_prompt(window, cx);
        }))
        .on_action(cx.listener(|model, _: &menu::ConfirmHighlighted, _, cx| {
            model.save_project_pr_prompt(false, cx);
        }))
        .w(m.scaled(380.0).min(window.viewport_size().width - px(16.0)))
        .gap(m.spacing4())
        .child(
            popover::header(theme, m)
                .flex_col()
                .items_start()
                .gap(m.spacing1())
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(tr!("Create PR Prompt")),
                )
                .child(
                    div()
                        .text_size(m.font_caption())
                        .text_color(theme.fg_muted)
                        .child(project_name.to_owned()),
                ),
        )
        .child(controls::text_area(
            style,
            "ai-project-pr-prompt",
            input,
            Some(150.0),
        ))
        .child(
            div()
                .text_size(m.font_caption())
                .text_color(theme.fg_muted)
                .child(tr!(
                    "This prompt overrides Settings → AI only for this project."
                )),
        )
        .child(
            popover::footer(theme, m)
                .child(
                    controls::button(
                        style,
                        "ai-project-prompt-reset",
                        controls::Button::secondary(&tr!("Use Global Prompt")).enabled(overridden),
                        cx.listener(|model, _, _, cx| model.save_project_pr_prompt(true, cx)),
                    )
                    .text_color(theme.accent),
                )
                .child(div().flex_1())
                .child(controls::button(
                    style,
                    "ai-project-prompt-cancel",
                    controls::Button::secondary(&tr!("Cancel")),
                    cx.listener(|model, _, window, cx| {
                        model.cancel_project_pr_prompt(window, cx);
                    }),
                ))
                .child(controls::button(
                    style,
                    "ai-project-prompt-save",
                    controls::Button::secondary(&tr!("Save"))
                        .enabled(!input.read(cx).text().trim().is_empty()),
                    cx.listener(|model, _, _, cx| model.save_project_pr_prompt(false, cx)),
                )),
        )
        .into_any_element()
}
