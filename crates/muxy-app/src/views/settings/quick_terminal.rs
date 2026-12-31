use super::slider::{Commit, Slider};
use super::{Category, SettingsEvent, SettingsView, fields};
use crate::l10n::{tr, translate};
use crate::model::capabilities::service_error;
use crate::model::preferences::Change;
use crate::model::quick_terminal::stored_shortcut;
use crate::views::command_palette::combo_label;
use muxy_app_core::settings::QuickTerminalSettings;
use muxy_core::capability::Feature;
use muxy_core::quick_terminal::QuickTerminalShortcut;
use muxy_core::quick_terminal::limits::{
    DEFAULT_BLUR, DEFAULT_HEIGHT, DEFAULT_TRANSPARENCY, DEFAULT_WIDTH, HEIGHT, WIDTH,
};
use muxy_ui::runtime::{self, AnyElement, Context, IntoElement, Window};
use muxy_ui::task::then;
use muxy_ui::{Align, Direction, Length, LiveRegion, Sides, Space, Stack, controls};

pub(super) fn theme_label(settings: &QuickTerminalSettings, dark: bool) -> runtime::SharedString {
    settings
        .theme(dark)
        .map_or_else(|| tr!("Same as App"), |name| name.to_owned().into())
}

pub(super) fn rows(view: &SettingsView, cx: &mut Context<SettingsView>) -> Vec<AnyElement> {
    let settings = &view.snapshot.settings.quick_terminal;
    let reason = view.snapshot.capabilities.reason(Feature::QuickTerminal);
    let mut rows = Vec::new();
    for field in fields::matching(view, Category::QuickTerminal) {
        let id = field.setting.id;
        if let Some(reason) = &reason {
            let value = match id {
                "quick-enabled" => {
                    if settings.enabled {
                        tr!("On")
                    } else {
                        tr!("Off")
                    }
                }
                "quick-pinned" => {
                    if settings.pinned {
                        tr!("On")
                    } else {
                        tr!("Off")
                    }
                }
                "quick-shortcut" => settings
                    .shortcut
                    .key_combo()
                    .map_or_else(|| tr!("Not assigned"), |combo| combo_label(combo).into()),
                "quick-size" => format!("{} × {}", settings.width, settings.height).into(),
                "quick-light-theme" => theme_label(settings, false),
                "quick-dark-theme" => theme_label(settings, true),
                "quick-transparency" => tr!("%lld%%", settings.transparency),
                "quick-blur" => tr!("%lld%%", settings.blur),
                _ => continue,
            };
            let label = translate(field.setting.label);
            let button = controls::Button::new(
                &view.layout_style(),
                format!("settings-button-{id}"),
                &value,
            )
            .named(&tr!("%@: %@", &label, &value))
            .enabled(false)
            .on_activate(|_, _, _| {});
            rows.push(field.control_row(
                view,
                &label,
                None,
                button.into_any_element(),
                view.compact,
            ));
            if rows.len() == 1 {
                rows.push(view.note(reason, false).into_any_element());
            }
        } else {
            rows.push(field.row(view, cx));
            if id == "quick-enabled" && !settings.enabled {
                rows.push(view.note(&tr!("The Quick Terminal shortcut listener and shell are off. Your shortcut, size, and appearance settings are preserved."), false).into_any_element());
            }
        }
    }
    rows
}

pub(super) fn toggle(
    view: &SettingsView,
    id: &'static str,
    label: &str,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let mut next = view.snapshot.settings.quick_terminal.clone();
    let value = if id == "quick-enabled" {
        &mut next.enabled
    } else {
        &mut next.pinned
    };
    let current = *value;
    *value = !current;
    view.toggle(id, label, current, Change::QuickTerminal(next), true, cx)
}

pub(super) fn shortcut(
    view: &SettingsView,
    _: &'static str,
    name: &str,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let settings = &view.snapshot.settings.quick_terminal;
    let style = &view.layout_style();
    let recording = view.quick_recording.is_some();
    let combo = settings.shortcut.key_combo();
    let label: runtime::SharedString = if recording {
        tr!("Press a shortcut…")
    } else {
        combo.map_or_else(|| tr!("Not assigned"), |combo| combo_label(combo).into())
    };
    let mut unassigned = settings.clone();
    unassigned.shortcut = QuickTerminalShortcut::Unassigned;
    let buttons = controls::collection::actions(style)
        .min_height(view.metrics.control_medium())
        .wrap(true)
        .child(
            controls::Button::new(style, "settings-button-quick-record", &label)
                .kind(controls::ButtonKind::Recorder { recording })
                .size(controls::ControlSize::Small)
                .named(&tr!("%@: %@", name, &label))
                .on_activate(
                    cx.listener(|view, _, window, cx| view.record_quick_shortcut(window, cx)),
                )
                .test_selector(|| "settings-quick-record".to_owned()),
        )
        .child(
            controls::Button::new(style, "settings-button-quick-unassign", &tr!("Unassign"))
                .size(controls::ControlSize::Small)
                .named(&tr!("Unassign %@", name))
                .enabled(combo.is_some())
                .on_activate(cx.listener(move |view: &mut SettingsView, _, _, cx| {
                    view.cancel_quick_recording(cx);
                    cx.emit(SettingsEvent::Change(Change::QuickTerminal(
                        unassigned.clone(),
                    )));
                }))
                .test_selector(|| "settings-quick-unassign".to_owned()),
        );
    let status = if settings.enabled {
        combo.map(|_| view.snapshot.quick_shortcut_status.clone().into())
    } else {
        Some(tr!("Disabled"))
    };
    Stack::new(style)
        .direction(Direction::Column)
        .align(if view.compact {
            Align::Start
        } else {
            Align::End
        })
        .gap(Space::S4)
        .child(buttons)
        .children(status.map(|status: runtime::SharedString| {
            view.note(&status, false)
                .padding_on(Sides::VERTICAL, Space::ZERO)
                .id("settings-quick-shortcut-status")
                .label(status.clone())
                .live_region(LiveRegion::Polite)
        }))
        .into_any_element()
}

pub(super) fn size(
    view: &SettingsView,
    _: &'static str,
    label: &str,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let settings = &view.snapshot.settings.quick_terminal;
    let mut next = settings.clone();
    next.width = DEFAULT_WIDTH;
    next.height = DEFAULT_HEIGHT;
    let sizes = [
        ("quick-width", tr!("Width"), settings.width, &WIDTH),
        ("quick-height", tr!("Height"), settings.height, &HEIGHT),
    ];
    Stack::new(&view.layout_style())
        .direction(Direction::Column)
        .gap(Space::S4)
        .children(sizes.into_iter().map(|(id, label, value, range)| {
            Stack::new(&view.layout_style())
                .align(Align::Center)
                .gap(Space::S4)
                .child(
                    Stack::block(&view.layout_style())
                        .width(Length::scaled(60.0))
                        .child(label.clone()),
                )
                .child(view.slider(
                    Slider::new(
                        id,
                        (f32::from(*range.start()), f32::from(*range.end())),
                        10.0,
                        "",
                        Commit::Quick,
                    ),
                    &label,
                    f32::from(value),
                    cx,
                ))
        }))
        .child(
            Stack::new(&view.layout_style()).child(
                controls::Button::new(
                    &view.layout_style(),
                    "settings-button-quick-size-reset",
                    &tr!("Reset"),
                )
                .named(&tr!("Reset %@", label))
                .on_activate(cx.listener(move |_: &mut SettingsView, _, _, cx| {
                    cx.emit(SettingsEvent::Change(Change::QuickTerminal(next.clone())));
                })),
            ),
        )
        .into_any_element()
}

pub(super) fn resettable(
    view: &SettingsView,
    id: &'static str,
    label: &str,
    slider: AnyElement,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let standard = u16::from(if id == "quick-blur" {
        DEFAULT_BLUR
    } else {
        DEFAULT_TRANSPARENCY
    });
    let reset = controls::Button::new(
        &view.layout_style(),
        format!("settings-button-{id}-reset"),
        &tr!("Reset"),
    )
    .named(&tr!("Reset %@", label))
    .test_selector(move || format!("settings-button-{id}-reset"))
    .on_activate(cx.listener(move |_, _, _, cx| {
        cx.emit(SettingsEvent::Change(Change::QuickNumber(id, standard)));
    }));
    Stack::new(&view.layout_style())
        .direction(Direction::Column)
        .gap(Space::S4)
        .child(slider)
        .child(Stack::new(&view.layout_style()).child(reset))
        .into_any_element()
}

impl SettingsView {
    pub(crate) fn show_quick_terminal(&mut self, cx: &mut Context<Self>) {
        self.finish_slider(cx);
        self.category = Category::QuickTerminal;
        self.section = None;
        self.query.clear();
        self.search.update(cx, |search, cx| search.set_text("", cx));
        self.results.reset();
        cx.notify();
    }

    fn record_quick_shortcut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.cancel_quick_recording(cx) {
            self.results.dirty = true;
            cx.notify();
            return;
        }
        self.focus.focus(window, cx);
        match muxy_ui::drop_down_panel::start_shortcut_recording() {
            Ok((recorder, receiver)) => {
                self.recording = None;
                cx.emit(SettingsEvent::QuickRecording(true));
                let task = then(
                    cx,
                    async move { receiver.recv().await },
                    move |view, result, cx| {
                        if let Ok(event) = result {
                            use muxy_ui::drop_down_panel::ShortcutRecordingEvent;
                            view.cancel_quick_recording(cx);
                            match event {
                                ShortcutRecordingEvent::Captured(capture) => {
                                    let mut settings =
                                        view.snapshot.settings.quick_terminal.clone();
                                    settings.shortcut = stored_shortcut(capture);
                                    cx.emit(SettingsEvent::Change(Change::QuickTerminal(settings)));
                                }
                                ShortcutRecordingEvent::Rejected(error) => {
                                    view.errors.insert("quick-shortcut".into(), error);
                                }
                                ShortcutRecordingEvent::Cancelled => {}
                            }
                            view.results.dirty = true;
                            cx.notify();
                        }
                    },
                );
                self.quick_recording = Some((recorder, task));
            }
            Err(error) => {
                self.errors.insert(
                    "quick-shortcut".into(),
                    service_error(Feature::QuickTerminal, error),
                );
            }
        }
        self.results.dirty = true;
        cx.notify();
    }

    pub(super) fn cancel_quick_recording(&mut self, cx: &mut Context<Self>) -> bool {
        if self.quick_recording.take().is_none() {
            return false;
        }
        cx.emit(SettingsEvent::QuickRecording(false));
        self.results.dirty = true;
        cx.notify();
        true
    }
}
