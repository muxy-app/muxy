use super::fields::Choices;
use super::pickers::FontSlot;
use super::slider::{Commit, Slider};
use super::terminal_lists::{self, BINDING_ACTION};
use super::{Category, PickerKind, SettingsEvent, SettingsView, catalog};
use crate::l10n::{tr, tr_key, translate};
use crate::model::preferences::Change;
use muxy_app_core::settings::{
    CellHeight, ComposerSettings, PaneSettings, TerminalColor, TerminalSettings,
};
use muxy_ui::runtime::{AnyElement, Context, FluentBuilder, IntoElement};
use muxy_ui::{
    Align, BorderWidth, Direction, Length, Paint, Radius, Sides, Space, Stack, TextStyle, controls,
};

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
    Stack::block(&pane.layout_style())
        .size(Length::scaled(16.0))
        .fixed()
        .radius(Radius::scaled(3.0))
        .border_width(Sides::ALL, BorderWidth::Hairline)
        .border_paint(Paint::Border)
        .when_some(
            color.and_then(|color| match color {
                TerminalColor::Rgb(rgb) => Some(rgb),
                _ => None,
            }),
            |swatch, rgb| swatch.background(muxy_ui::color::rgb(rgb)),
        )
        .into_any_element()
}

pub(super) fn change_button(
    pane: &SettingsView,
    id: &str,
    button: controls::Button<'_>,
    change: Change,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let selector = format!("settings-button-{id}");
    button
        .target(&pane.layout_style(), selector.clone())
        .test_selector(move || selector)
        .on_activate(cx.listener(move |pane, _, _, cx| {
            pane.recording = None;
            cx.emit(SettingsEvent::Change(change.clone()));
        }))
        .into_any_element()
}

pub(super) fn color_control(
    pane: &SettingsView,
    id: &'static str,
    label: &str,
    color: Option<TerminalColor>,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    Stack::new(&pane.layout_style())
        .align(Align::Center)
        .gap(Space::S4)
        .child(swatch(pane, color))
        .child(pane.field(id))
        .child(change_button(
            pane,
            &format!("{id}-theme"),
            controls::Button::secondary(&tr!("Use Theme"))
                .named(&tr!("Use Theme for %@", label))
                .enabled(color.is_some()),
            Change::Terminal(id, String::new()),
            cx,
        ))
        .into_any_element()
}

pub(super) fn palette_control(pane: &SettingsView, _: &mut Context<SettingsView>) -> AnyElement {
    let palette = &pane.snapshot.terminal.options.palette;
    Stack::new(&pane.layout_style())
        .direction(Direction::Column)
        .gap(Space::S4)
        .child(
            Stack::new(&pane.layout_style())
                .wrap(true)
                .gap(Space::S4)
                .children(PALETTE.into_iter().zip(0_u8..).map(|(id, index)| {
                    Stack::new(&pane.layout_style())
                        .align(Align::Center)
                        .gap(Space::S2)
                        .child(
                            Stack::block(&pane.layout_style())
                                .width(Length::scaled(18.0))
                                .text_style(TextStyle::BODY)
                                .text_paint(Paint::FgMuted)
                                .child(index.to_string()),
                        )
                        .child(swatch(
                            pane,
                            palette.get(&index).copied().map(TerminalColor::Rgb),
                        ))
                        .child(pane.text_field(id, Some(84.0)))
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
    label: &str,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let font = &pane.snapshot.terminal.font;
    let standard = ComposerSettings::default().font_family;
    let composer = &pane.snapshot.settings.composer.font_family;
    let current = match slot {
        FontSlot::Bold => font.bold.first(),
        FontSlot::Italic => font.italic.first(),
        FontSlot::Composer => {
            Some(composer).filter(|family| !family.is_empty() && **family != standard)
        }
        _ => font.bold_italic.first(),
    };
    let reset = match slot {
        FontSlot::Composer => Change::Field(slot.id(), standard.clone()),
        _ => Change::Terminal(slot.id(), String::new()),
    };
    let default = tr!("Default");
    Stack::new(&pane.layout_style())
        .align(Align::Center)
        .wrap(true)
        .gap(Space::S4)
        .child(pane.picker(
            PickerKind::Font(slot),
            label,
            current.map_or(default.as_ref(), String::as_str),
            cx,
        ))
        .when(current.is_some(), |row| {
            row.child(change_button(
                pane,
                &format!("{}-default", slot.id()),
                controls::Button::secondary(&tr!("Use Default"))
                    .named(&tr!("Use Default for %@", label)),
                reset,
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

const PIXELS: (&str, &str) = ("pixels", tr_key!("Pixels"));
const PERCENT: (&str, &str) = ("percent", tr_key!("Percent"));
pub(super) const UNITS: Choices = &[PIXELS, PERCENT];

pub(super) fn unit(adjustment: CellHeight) -> (&'static str, &'static str) {
    match adjustment {
        CellHeight::Percent(_) => PERCENT,
        CellHeight::Natural | CellHeight::Pixels(_) => PIXELS,
    }
}

pub(super) fn adjustment_slider(
    pane: &SettingsView,
    id: &'static str,
    label: &str,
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
    Stack::new(&pane.layout_style())
        .align(Align::Center)
        .wrap(true)
        .gap(Space::S4)
        .child(pane.slider(
            Slider::new(id, range, 1.0, suffix, Commit::Terminal),
            label,
            value,
            cx,
        ))
        .child(pane.picker(
            PickerKind::Terminal(id),
            &tr!("%@ unit", label),
            &translate(unit(adjustment).1),
            cx,
        ))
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
    Stack::new(&pane.layout_style())
        .direction(Direction::Column)
        .gap(Space::S4)
        .children(items.into_iter().map(|(id, label, value)| {
            Stack::new(&pane.layout_style())
                .align(Align::Center)
                .gap(Space::S4)
                .child(
                    Stack::block(&pane.layout_style())
                        .width(Length::scaled(60.0))
                        .child(label),
                )
                .child(pane.slider(
                    Slider::new(id, (0.0, 64.0), 1.0, "", Commit::Terminal),
                    &super::control_name(id),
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
    let notes = Stack::new(&pane.layout_style())
        .direction(Direction::Column)
        .width(Length::FULL)
        .min_width(Length::ZERO)
        .gap(Space::S4)
        .children(messages.map(|text| {
            Stack::block(&pane.layout_style())
                .min_width(Length::ZERO)
                .child(text.to_owned())
        }))
        .into_any_element();
    Stack::new(&pane.layout_style())
        .direction(Direction::Column)
        .width(Length::FULL)
        .gap(Space::S4)
        .child(notes)
        .child(Stack::new(&pane.layout_style()).child(change_button(
            pane,
            "dismiss-import-notes",
            controls::Button::secondary(&tr!("Dismiss")).named(&tr!(
                "Dismiss %@",
                &super::control_name("terminal-import-notes")
            )),
            Change::Terminal("dismiss-import-notes", String::new()),
            cx,
        )))
        .into_any_element()
}

pub(super) fn reset(pane: &SettingsView, cx: &mut Context<SettingsView>) -> AnyElement {
    let terminal = &pane.snapshot.terminal;
    let id = "terminal-reset";
    controls::Button::new(
        &pane.layout_style(),
        format!("settings-button-{id}"),
        &tr!("Reset"),
    )
    .named(&super::control_name(id))
    .enabled(
        *terminal != TerminalSettings::default()
            || pane.snapshot.settings.panes != PaneSettings::default(),
    )
    .on_activate(cx.listener(|pane, _, _, cx| {
        pane.recording = None;
        cx.emit(SettingsEvent::ResetTerminal);
    }))
    .test_selector(|| "settings-button-terminal-reset".into())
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
            FontSlot::Composer => Some(&self.snapshot.settings.composer.font_family),
        }
        .cloned()
        .unwrap_or_default()
    }

    pub(super) fn select_font(&mut self, slot: FontSlot, name: String, cx: &mut Context<Self>) {
        match slot {
            FontSlot::Fallback => self.add_fallback(name, cx),
            FontSlot::Codepoint => self.choose_codepoint_font(name, cx),
            FontSlot::Composer => cx.emit(SettingsEvent::Change(Change::Field(slot.id(), name))),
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
