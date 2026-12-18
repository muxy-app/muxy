use super::fields::choices;
use super::pickers::FontSlot;
use super::slider::{Commit, Slider};
use super::terminal_lists::{self, BINDING_ACTION};
use super::{Category, PickerKind, SettingsEvent, SettingsView, catalog};
use crate::model::preferences::Change;
use gpui::prelude::FluentBuilder;
use gpui::{AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Styled, div, px};
use muxy_app_core::settings::{CellHeight, PaneSettings, TerminalColor, TerminalSettings};
use muxy_ui::controls;
use muxy_ui::tr;

const PERCENT_RANGE: (f32, f32) = (-50.0, 200.0);
const PIXEL_RANGE: (f32, f32) = (-5.0, 20.0);
pub(super) const PALETTE: [&str; 16] = [
    "palette-0",
    "palette-1",
    "palette-2",
    "palette-3",
    "palette-4",
    "palette-5",
    "palette-6",
    "palette-7",
    "palette-8",
    "palette-9",
    "palette-10",
    "palette-11",
    "palette-12",
    "palette-13",
    "palette-14",
    "palette-15",
];

pub(super) fn owns(id: &str) -> bool {
    PALETTE.contains(&id)
        || catalog::setting(id).is_some_and(|setting| setting.category == Category::Terminal)
}

pub(super) fn palette_values(
    terminal: &TerminalSettings,
) -> impl Iterator<Item = (&'static str, String)> + '_ {
    PALETTE.into_iter().zip(0_u8..).map(|(id, index)| {
        (
            id,
            terminal
                .options
                .palette
                .get(&index)
                .map_or_else(String::new, |rgb| format!("#{rgb:06x}")),
        )
    })
}

pub(super) fn color_text(color: TerminalColor) -> String {
    match color {
        TerminalColor::Rgb(rgb) => format!("#{rgb:06x}"),
        other => String::from(other),
    }
}

fn swatch(pane: &SettingsView, color: Option<TerminalColor>) -> AnyElement {
    div()
        .size(pane.layout_metrics.scaled(16.0))
        .flex_none()
        .rounded(pane.layout_metrics.scaled(3.0))
        .border_1()
        .border_color(pane.theme.border)
        .when_some(
            color.and_then(|color| match color {
                TerminalColor::Rgb(rgb) => Some(rgb),
                _ => None,
            }),
            |swatch, rgb| swatch.bg(gpui::rgb(rgb)),
        )
        .into_any_element()
}

pub(super) fn change_button(
    pane: &SettingsView,
    id: &str,
    label: &str,
    name: &str,
    enabled: bool,
    change: Change,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    controls::button(
        pane.style(),
        id,
        controls::Button::secondary(label)
            .named(name)
            .enabled(enabled),
        cx.listener(move |pane, _, _, cx| {
            pane.recording = None;
            cx.emit(SettingsEvent::Change(change.clone()));
        }),
    )
    .into_any_element()
}

pub(super) fn color_control(
    pane: &SettingsView,
    id: &'static str,
    color: Option<TerminalColor>,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(pane.layout_metrics.scaled(8.0))
        .child(swatch(pane, color))
        .child(pane.field(id))
        .child(change_button(
            pane,
            &format!("{id}-theme"),
            &tr!("Use Theme"),
            &tr!("Use Theme for %@", &super::control_name(id)),
            color.is_some(),
            Change::Terminal(id, String::new()),
            cx,
        ))
        .into_any_element()
}

pub(super) fn palette_control(pane: &SettingsView, _: &mut Context<SettingsView>) -> AnyElement {
    let palette = &pane.snapshot.terminal.options.palette;
    div()
        .flex()
        .flex_col()
        .gap(pane.layout_metrics.scaled(8.0))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(pane.layout_metrics.scaled(8.0))
                .children(PALETTE.into_iter().zip(0_u8..).map(|(id, index)| {
                    div()
                        .flex()
                        .items_center()
                        .gap(pane.layout_metrics.scaled(4.0))
                        .child(
                            div()
                                .w(pane.layout_metrics.scaled(18.0))
                                .text_size(pane.layout_metrics.scaled(12.0))
                                .text_color(pane.theme.fg_muted)
                                .child(index.to_string()),
                        )
                        .child(swatch(
                            pane,
                            palette.get(&index).copied().map(TerminalColor::Rgb),
                        ))
                        .child(controls::text_field(
                            pane.style(),
                            id,
                            &pane.fields[id],
                            Some(84.0),
                        ))
                })),
        )
        .children(PALETTE.into_iter().filter_map(|id| {
            pane.errors
                .get(id)
                .map(|error| super::announced_error(pane.note(error, true), id, error))
        }))
        .into_any_element()
}

pub(super) fn style_font(
    pane: &SettingsView,
    slot: FontSlot,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let font = &pane.snapshot.terminal.font;
    let current = match slot {
        FontSlot::Bold => font.bold.first(),
        FontSlot::Italic => font.italic.first(),
        _ => font.bold_italic.first(),
    };
    let default = tr!("Default");
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(pane.layout_metrics.scaled(8.0))
        .child(pane.picker(
            PickerKind::Font(slot),
            current.map_or(default.as_ref(), String::as_str),
            cx,
        ))
        .when(current.is_some(), |row| {
            row.child(change_button(
                pane,
                &format!("{}-default", slot.id()),
                &tr!("Use Default"),
                &tr!("Use Default for %@", &super::control_name(slot.id())),
                true,
                Change::Terminal(slot.id(), String::new()),
                cx,
            ))
        })
        .into_any_element()
}

pub(super) fn choice_change(pane: &SettingsView, id: &'static str, value: &str) -> Change {
    if let Some(adjustment) = super::fields::adjustment(&pane.snapshot.terminal, id) {
        let amount = match adjustment {
            CellHeight::Natural => 0.0,
            CellHeight::Pixels(value) => f32::from(value),
            CellHeight::Percent(value) => value,
        };
        return Change::Terminal(
            id,
            if value == "percent" {
                format!("{}%", amount.clamp(PERCENT_RANGE.0, PERCENT_RANGE.1))
            } else {
                amount
                    .round()
                    .clamp(PIXEL_RANGE.0, PIXEL_RANGE.1)
                    .to_string()
            },
        );
    }
    Change::Terminal(id, value.to_owned())
}

pub(super) fn picker(
    pane: &SettingsView,
    id: &'static str,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let (selected, choices) = choices(pane, id);
    let label = choices
        .iter()
        .find(|(id, _)| *id == selected)
        .map_or("", |(_, label)| label.as_str());
    pane.picker(PickerKind::Terminal(id), label, cx)
}

pub(super) fn adjustment_slider(
    pane: &SettingsView,
    id: &'static str,
    adjustment: CellHeight,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let (value, suffix) = match adjustment {
        CellHeight::Natural => (0.0, ""),
        CellHeight::Pixels(value) => (f32::from(value), ""),
        CellHeight::Percent(value) => (value, "%"),
    };
    let range = if suffix == "%" {
        PERCENT_RANGE
    } else {
        PIXEL_RANGE
    };
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(pane.layout_metrics.scaled(8.0))
        .child(pane.slider(
            Slider::new(id, range, 1.0, suffix, Commit::Terminal),
            value,
            cx,
        ))
        .child(picker(pane, id, cx))
        .into_any_element()
}

pub(super) fn padding(
    pane: &SettingsView,
    horizontal: bool,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let options = &pane.snapshot.terminal.options;
    let items = if horizontal {
        [
            ("padding-left", tr!("Left"), options.padding_x[0]),
            ("padding-right", tr!("Right"), options.padding_x[1]),
        ]
    } else {
        [
            ("padding-top", tr!("Top"), options.padding_y[0]),
            ("padding-bottom", tr!("Bottom"), options.padding_y[1]),
        ]
    };
    div()
        .flex()
        .flex_col()
        .gap(pane.layout_metrics.scaled(8.0))
        .children(items.into_iter().map(|(id, label, value)| {
            div()
                .flex()
                .items_center()
                .gap(pane.layout_metrics.scaled(8.0))
                .child(div().w(pane.layout_metrics.scaled(60.0)).child(label))
                .child(pane.slider(
                    Slider::new(id, (0.0, 64.0), 1.0, "", Commit::Terminal),
                    value,
                    cx,
                ))
        }))
        .into_any_element()
}

pub(super) fn import_notes(pane: &SettingsView, cx: &mut Context<SettingsView>) -> AnyElement {
    let terminal = &pane.snapshot.terminal;
    let messages = terminal.diagnostics.iter().map(|note| {
        note.split_once(": ")
            .map_or(note.as_str(), |(_, text)| text)
    });
    let notes = div()
        .w_full()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .gap(pane.layout_metrics.scaled(8.0))
        .children(messages.map(|text| div().min_w(px(0.0)).child(text.to_owned())))
        .into_any_element();
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(pane.layout_metrics.scaled(8.0))
        .child(notes)
        .child(div().flex().child(change_button(
            pane,
            "dismiss-import-notes",
            &tr!("Dismiss"),
            &tr!("Dismiss %@", &super::control_name("terminal-import-notes")),
            true,
            Change::Terminal("dismiss-import-notes", String::new()),
            cx,
        )))
        .into_any_element()
}

pub(super) fn reset(pane: &SettingsView, cx: &mut Context<SettingsView>) -> AnyElement {
    let terminal = &pane.snapshot.terminal;
    let id = "terminal-reset";
    controls::button(
        pane.style(),
        id,
        controls::Button::secondary(&tr!("Reset"))
            .named(&super::control_name(id))
            .enabled(
                *terminal != TerminalSettings::default()
                    || pane.snapshot.settings.panes != PaneSettings::default(),
            ),
        cx.listener(|pane, _, _, cx| {
            pane.recording = None;
            cx.emit(SettingsEvent::ResetTerminal);
        }),
    )
    .debug_selector(|| "settings-button-terminal-reset".into())
    .into_any_element()
}

impl SettingsView {
    pub(super) fn active_font(&self, slot: FontSlot) -> String {
        let terminal = &self.snapshot.terminal;
        match slot {
            FontSlot::Regular => terminal.font_families.first(),
            FontSlot::Fallback => None,
            FontSlot::Bold => terminal.font.bold.first(),
            FontSlot::Italic => terminal.font.italic.first(),
            FontSlot::BoldItalic => terminal.font.bold_italic.first(),
            FontSlot::Codepoint => self
                .codepoint_editor
                .as_ref()
                .map(terminal_lists::CodepointEditor::family),
        }
        .cloned()
        .unwrap_or_default()
    }

    pub(super) fn select_font(&mut self, slot: FontSlot, name: String, cx: &mut Context<Self>) {
        match slot {
            FontSlot::Fallback => self.add_fallback(name, cx),
            FontSlot::Codepoint => self.choose_codepoint_font(name, cx),
            slot => cx.emit(SettingsEvent::Change(Change::Terminal(slot.id(), name))),
        }
    }

    pub(super) fn choose_terminal_option(
        &mut self,
        id: &'static str,
        value: &str,
        cx: &mut Context<Self>,
    ) {
        if id == BINDING_ACTION {
            self.choose_binding_action(value, cx);
        } else {
            cx.emit(SettingsEvent::Change(choice_change(self, id, value)));
        }
    }
}
