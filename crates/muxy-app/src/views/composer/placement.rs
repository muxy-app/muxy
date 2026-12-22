use super::PANEL;
use crate::l10n::tr;
use crate::model::AppModel;
use muxy_app_core::settings::ComposerPresentation;
use muxy_ui::panel::{PanelId, PanelMode, PanelPosition};
use muxy_ui::runtime::{self, Context, FluentBuilder, IntoElement, Window};
use muxy_ui::{Align, Direction, Justify, Length, Sides, Stack};

impl AppModel {
    pub(crate) fn composer_content(
        &self,
        content: runtime::AnyElement,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> runtime::AnyElement {
        let Some(view) = &self.composer.view else {
            return content;
        };
        let menu_open = self.composer_menu_open();
        let target_label = if self.settings.composer.broadcast {
            tr!("All split panes").to_string()
        } else {
            self.active_pane()
                .and_then(|id| self.composer_pane_title(id, cx))
                .map_or_else(
                    || tr!("Active pane").to_string(),
                    |title| tr!("Active pane: %@", title).to_string(),
                )
        };
        view.update(cx, |view, _| {
            view.menu_open = menu_open;
            view.target_label = target_label;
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
        if self.settings.composer.presentation == ComposerPresentation::Floating {
            return content;
        }
        let dimension = runtime::px(view.read(cx).sizing(window).layout().dimension() + 1.0);
        let Some(placement) = self.panels.placement(&PanelId::new(PANEL)) else {
            return content;
        };
        let right = placement.position == PanelPosition::Right;
        let pinned = placement.mode == PanelMode::Pinned;
        let style = &self.style();
        let body = Stack::new(style)
            .relative()
            .fill()
            .min_width(Length::ZERO)
            .min_height(Length::ZERO)
            .when(!right, |body| body.direction(Direction::Column))
            .child(
                Stack::block(style)
                    .flexible()
                    .min_width(Length::ZERO)
                    .min_height(Length::ZERO)
                    .clip(true)
                    .child(content),
            );
        if pinned {
            return body.child(view.clone()).into_any_element();
        }
        body.child(
            Stack::block(style)
                .id("floating-composer")
                .absolute()
                .right(Length::ZERO)
                .bottom(Length::ZERO)
                .when(right, |frame| frame.top(Length::ZERO).width(dimension))
                .when(!right, |frame| frame.left(Length::ZERO).height(dimension))
                .on_press_outside(cx.listener(|model, _, _, cx| {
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
    ) -> runtime::AnyElement {
        let Some(view) = self
            .composer
            .view
            .as_ref()
            .or(self.composer.closing.as_ref())
        else {
            return muxy_ui::empty();
        };
        if self.settings.composer.presentation != ComposerPresentation::Floating {
            return muxy_ui::empty();
        }
        Stack::new(&self.style())
            .align(Align::Center)
            .absolute()
            .inset(Sides::ALL, Length::ZERO)
            .justify(Justify::Center)
            .opacity(view.read(cx).visibility.sample(window))
            .background(muxy_ui::popover::modal_backdrop(&self.theme))
            .occlude(true)
            .on_press(
                runtime::MouseButton::Left,
                cx.listener(|model, _, _, cx| model.close_composer(cx)),
            )
            .child(view.clone())
            .into_any_element()
    }
}
