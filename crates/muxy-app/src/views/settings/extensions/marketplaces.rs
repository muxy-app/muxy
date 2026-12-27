use muxy_app_core::extensions::Marketplace;
use muxy_ui::form::Form;
use muxy_ui::runtime::{self, Context, FluentBuilder, SharedString, Window};
use muxy_ui::task::then;
use muxy_ui::{Align, Direction, Length, Paint, Space, Stack, accessibility, controls};

use super::{ExtensionsView, Mutation, Tab};
use crate::l10n::{tr, tr_key};

impl ExtensionsView {
    pub(super) fn marketplaces(&self, cx: &runtime::App) -> Vec<Marketplace> {
        self.model.upgrade().map_or_else(
            || vec![Marketplace::official()],
            |model| model.read(cx).extensions.registry.marketplaces(),
        )
    }

    pub(super) fn sync_marketplaces(&mut self, cx: &mut Context<Self>) {
        let current = self.marketplaces(cx);
        if current != self.sources && !self.mutating(cx) {
            self.sources = current;
            if self.tab == Tab::Marketplace && self.selected.is_none() {
                self.fetch(true, cx);
            }
        }
    }

    pub(super) fn add_marketplace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mutating(cx) {
            return;
        }
        let text = self.marketplace_input.read(cx).text().to_owned();
        let Ok(marketplace) = Marketplace::parse(&text) else {
            self.error = Some(
                tr!("Enter a GitHub repository like owner/repo, such as muxy-app/extensions.")
                    .to_string(),
            );
            cx.notify();
            return;
        };
        let window = window.window_handle();
        let task = self.model.update(cx, |model, cx| {
            model.add_extension_marketplace(marketplace, window, cx)
        });
        self.mutation = Some(Mutation::AddMarketplace);
        self.error = None;
        then(cx, super::settled(task), move |view, result, cx| {
            view.mutation = None;
            match result {
                Ok(true) => {
                    view.marketplace_input
                        .update(cx, |input, cx| input.set_text("", cx));
                    view.sync_marketplaces(cx);
                }
                Ok(false) => view.sync_marketplaces(cx),
                Err(error) => {
                    view.error = Some(error);
                    view.sync_marketplaces(cx);
                }
            }
            cx.notify();
        })
        .detach();
        cx.notify();
    }

    fn remove_marketplace(&mut self, marketplace: Marketplace, cx: &mut Context<Self>) {
        if self.mutating(cx) {
            return;
        }
        let task = self.model.update(cx, |model, cx| {
            model.remove_extension_marketplace(marketplace, cx)
        });
        self.mutation = Some(Mutation::RemoveMarketplace);
        self.error = None;
        then(cx, super::settled(task), move |view, result, cx| {
            view.mutation = None;
            view.error = result.err();
            view.sync_marketplaces(cx);
            cx.notify();
        })
        .detach();
        cx.notify();
    }

    pub(super) fn marketplaces_section(&self, cx: &Context<Self>) -> Stack {
        let mut rows = Stack::new(&self.style())
            .direction(Direction::Column)
            .gap(Space::S4);
        for (index, marketplace) in self.marketplaces(cx).into_iter().enumerate() {
            let unavailable = self.unavailable.contains(&marketplace);
            let name = marketplace.to_string();
            let mut row = Stack::new(&self.style())
                .align(Align::Center)
                .id(SharedString::from(format!("extension-marketplace-{index}")))
                .gap(Space::S5)
                .child(
                    Stack::block(&self.style())
                        .flexible()
                        .min_width(Length::ZERO)
                        .truncate()
                        .child(accessibility::label(
                            SharedString::from(format!("extension-marketplace-name-{index}")),
                            name.clone(),
                        )),
                );
            if marketplace.is_official() {
                row = row.child(self.badge(tr!("Official"), false));
            } else {
                if unavailable {
                    row = row.child(self.badge(tr!("Unavailable"), false));
                }
                let removed = marketplace.clone();
                row = row.child(self.button(
                    format!("extension-marketplace-remove-{index}"),
                    tr_key!("Remove"),
                    move |view, _, cx| view.remove_marketplace(removed.clone(), cx),
                    cx,
                ));
            }
            rows = rows.child(row);
        }
        let add = Stack::new(&self.style())
            .align(Align::Center)
            .wrap(true)
            .gap(Space::S4)
            .child(
                Stack::block(&self.style())
                    .flexible()
                    .min_width(Length::scaled(180.0))
                    .child(controls::text_field(
                        &self.layout_style(),
                        "extension-marketplace-input",
                        &self.marketplace_input,
                        None,
                    )),
            )
            .child(self.button(
                "extension-marketplace-add",
                tr_key!("Add Marketplace"),
                Self::add_marketplace,
                cx,
            ));
        let content = Stack::new(&self.style())
            .direction(Direction::Column)
            .gap(Space::S6)
            .child(
                Stack::block(&self.style())
                    .text_paint(Paint::FgMuted)
                    .child(tr!(
                        "Browse lists extensions from these GitHub repositories. Muxy reviews only the official marketplace. Extensions from others can ask for any permission they list, so add only repositories you trust."
                    )),
            )
            .when(!self.unavailable.is_empty(), |content| {
                let names: Vec<String> = self.unavailable.iter().map(ToString::to_string).collect();
                content
                    .child(Form::new(&self.style()).note(&tr!("Couldn't load %@. Showing the other marketplaces.", names.join(", ")), false))
            })
            .child(rows)
            .child(add);
        self.section_with_actions(&tr!("Marketplaces"), Stack::block(&self.style()), content)
    }
}
