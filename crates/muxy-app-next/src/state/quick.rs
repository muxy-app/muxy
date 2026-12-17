use super::{Effect, Effects, Msg, S, Then, Win, messages::change, transact};
#[cfg(unix)]
use crate::{
    desktop::{Desktop, dispatch},
    state::TimerKey,
};
use muxy_app_core::ServerId;
use muxy_core::{capability::Feature, tr};
#[cfg(unix)]
use std::time::Duration;

#[cfg(unix)]
use {
    crate::desktop::Bridge, muxy_app_core::settings::QuickTerminalSettings as Settings,
    shortcut_service::QuickTerminalShortcutService as Service,
};
#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "AppKit panel mask, system observers and Carbon physical shortcuts"
)]
mod macos;
#[cfg(unix)]
#[path = "../../../muxy-ui/src/quick_terminal/shortcut_service.rs"]
#[allow(
    unreachable_pub,
    dead_code,
    clippy::unwrap_used,
    clippy::unused_self,
    reason = "Shared registration service and rollback tests"
)]
mod shortcut_service;
#[cfg(target_os = "macos")]
use macos::PanelAdapter;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
mod shortcut;
#[cfg(target_os = "linux")]
use linux::PanelAdapter;

#[derive(Default)]
pub(crate) struct Quick {
    pub(crate) visible: bool,
    pub(crate) opaque: bool,
    pub(super) error: Option<String>,
    #[cfg(unix)]
    native: Option<Native>,
}
#[cfg(unix)]
struct Native {
    window: rune::WindowHandle,
    panel: PanelAdapter,
    service: std::cell::RefCell<Service>,
    _keys: Bridge<()>,
    settings: Settings,
    recording: bool,
    restore: bool,
    #[cfg(target_os = "macos")]
    _system: (macos::SystemObservers, Bridge<macos::SystemMutation>),
    #[cfg(target_os = "linux")]
    triggers: (shortcut::Triggers, Bridge<u64>),
    #[cfg(target_os = "linux")]
    slide: Option<(std::time::Instant, Duration)>,
    #[cfg(target_os = "linux")]
    scale: f32,
}
impl S {
    #[cfg_attr(
        windows,
        allow(clippy::unused_self, reason = "No native registration on Windows")
    )]
    pub(super) fn save_quick_shortcut(
        &self,
        settings: &muxy_app_core::settings::QuickTerminalSettings,
        path: &std::path::Path,
    ) -> Result<(), Box<dyn std::error::Error>> {
        #[cfg(unix)]
        if let Some(native) = &self.quick.native {
            let mut service = native.service.borrow_mut();
            let update = service
                .prepare_shortcut_for_enabled(settings.shortcut.clone(), &[], settings.enabled)
                .map_err(|e| e.to_string())?;
            if let Err(e) = settings.save(path) {
                service.cancel_prepared(update);
                return Err(e.into());
            }
            service.commit_prepared(update);
            return Ok(());
        }
        Ok(settings.save(path)?)
    }
    pub(crate) fn quick_alpha(&self) -> f32 {
        if self.quick.opaque {
            1.
        } else {
            (1. - f32::from(self.settings.quick_terminal.transparency) / 100.)
                * self.terminal.options.background_opacity.unwrap_or(1.)
        }
    }
    pub(super) fn quick_action(
        &mut self,
        action: &str,
        pin: Option<bool>,
        out: &mut Effects,
    ) -> Result<(), String> {
        if self.quitting != super::Quitting::Idle {
            return Ok(());
        }
        #[cfg(unix)]
        if action == "toggle" && self.preferences.recording_quick() {
            return Ok(());
        }
        if !self.settings.quick_terminal.enabled
            || !self.capabilities.supports(Feature::QuickTerminal)
        {
            return Err("the Quick Terminal is turned off".into());
        }
        match action {
            "toggle" | "show" | "hide" => {
                let visible = match action {
                    "toggle" => !self.quick.visible,
                    "show" => true,
                    _ => false,
                };
                if visible && !self.quick.visible {
                    transact(out, Then::Quick, |s| s.prepare_quick_terminal().map(drop));
                } else if !visible && self.quick.visible {
                    self.hide_quick(true, out);
                }
            }
            "pin" => {
                let pinned = pin.unwrap_or(!self.settings.quick_terminal.pinned);
                if pinned != self.settings.quick_terminal.pinned {
                    self.settings.quick_terminal.pinned = pinned;
                    out.push(Effect::SaveQuickTheme);
                    out.push(Effect::RedrawShared);
                }
            }
            "close" => self.begin_close(Win::Quick, vec![], self.active(Win::Quick), None, out),
            "settings" => {
                self.hide_quick(false, out);
                out.push(Effect::Raise);
                transact(
                    out,
                    Then::Settings(Some(super::preferences::Category::QuickTerminal)),
                    |s| {
                        s.show_settings_tab(s.current_project_id(), &tr!("Settings"))
                            .map(drop)
                    },
                );
            }
            _ => return Err(format!("invalid action '{action}'")),
        }
        Ok(())
    }
    pub(super) fn show_quick(&mut self, out: &mut Effects) {
        self.windows.entry(Win::Quick).or_default();
        self.quick.visible = true;
        self.replay(ServerId::local(), out);
        self.sync_visible(out);
        self.present_quick(false, out);
        if let Some(id) = self.active(Win::Quick) {
            out.push(Effect::Focus(Win::Quick, id));
        }
    }
    fn hide_quick(&mut self, restore: bool, out: &mut Effects) {
        self.quick.visible = false;
        if let Some(ui) = self.windows.get_mut(&Win::Quick) {
            ui.active = false;
        }
        if self.foreground == Win::Quick {
            self.foreground = Win::Main;
        }
        self.present_quick(restore, out);
        self.sync_screens(out);
        out.push(Effect::RedrawShared);
    }
    pub(super) fn sync_quick(&mut self, out: &mut Effects) {
        if self.quick.visible && self.state.quick_terminal().is_none() {
            self.hide_quick(true, out);
        }
    }
    pub(super) fn remove_quick(&self, out: &mut Effects) {
        if self.state.quick_terminal().is_none() {
            return;
        }
        transact(out, Then::Removed(ServerId::local()), |s| {
            s.close_quick_terminal();
            Ok(())
        });
    }
    pub(super) fn quick_focus(&mut self, active: bool, out: &mut Effects) {
        #[cfg(unix)]
        let active = self
            .quick
            .native
            .as_ref()
            .map_or(active, |n| n.panel.is_active(active));
        if !active && self.quick.visible {
            #[cfg(unix)]
            if let Some(n) = &mut self.quick.native {
                n.panel.forget_previous_focus();
            }
            if !self.settings.quick_terminal.pinned
                && !self
                    .windows
                    .get(&Win::Quick)
                    .is_some_and(super::window::WindowUi::modal)
            {
                self.hide_quick(false, out);
            }
        }
    }
    #[cfg(windows)]
    #[allow(clippy::unused_self, reason = "No native panel on Windows")]
    fn present_quick(&mut self, _: bool, _: &mut Effects) {}
    #[cfg(unix)]
    fn present_quick(&mut self, restore: bool, out: &mut Effects) {
        let Some(n) = &mut self.quick.native else {
            return;
        };
        let visible = self.quick.visible;
        let mut duration = Duration::from_millis(if visible { 340 } else { 180 });
        #[cfg(target_os = "macos")]
        if macos::accessibility_preferences().reduce_motion {
            duration = Duration::ZERO;
        }
        n.restore = restore;
        if visible {
            if let Err(e) = n.prepare() {
                self.quick.visible = false;
                self.sync_screens(out);
                return self.fail(e, out);
            }
            #[cfg(target_os = "linux")]
            n.panel.slide(1.);
            n.panel.show(duration);
            n.window.set_visible(true);
        } else {
            #[cfg(target_os = "macos")]
            n.panel.begin_hide(duration);
        }
        #[cfg(target_os = "linux")]
        {
            n.slide = Some((std::time::Instant::now(), duration));
            duration = Duration::from_millis(10);
        }
        out.push(Effect::Timer(TimerKey::Quick, Some(duration)));
    }
    #[cfg(unix)]
    pub(super) fn quick_frame(&mut self, out: &mut Effects) {
        let Some(n) = &mut self.quick.native else {
            return;
        };
        let visible = self.quick.visible;
        #[cfg(target_os = "linux")]
        if let Some((start, duration)) = n.slide {
            let progress = (start.elapsed().as_secs_f32() / duration.as_secs_f32()).min(1.);
            n.panel.slide(if visible {
                (1. - progress).powi(3)
            } else {
                progress.powi(3)
            });
            if progress < 1. {
                out.push(Effect::Timer(
                    TimerKey::Quick,
                    Some(Duration::from_millis(10)),
                ));
                return;
            }
            n.slide = None;
        }
        if visible {
            #[cfg(target_os = "macos")]
            n.panel.sync_bounds(true);
            #[cfg(target_os = "linux")]
            n.panel.keep_above_on_every_desktop();
            out.push(Effect::RedrawShared);
        } else {
            n.panel.finish_hide(n.restore);
            n.window.hide();
        }
    }
}
pub(crate) fn action(name: &'static str) -> Msg {
    change(move |s, out| {
        if let Err(e) = s.quick_action(name, None, out) {
            s.fail(e, out);
        }
    })
}

#[cfg(unix)]
impl Native {
    fn prepare(&mut self) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            self.panel.set_pinned(self.settings.pinned);
            self.panel.prepare(&self.settings, &self.window)
        }
        #[cfg(target_os = "linux")]
        self.panel.prepare(&self.settings, &self.window, self.scale)
    }
    fn new(
        window: rune::WindowHandle,
        app: rune::AppHandle<Desktop>,
        settings: Settings,
    ) -> Result<Self, String> {
        let panel = PanelAdapter::configure(&window)?;
        #[cfg(target_os = "macos")]
        let (factory, canonical) = (
            macos::MacShortcutBackendFactory::new(),
            |k: &muxy_core::quick_terminal::QuickTerminalShortcut| {
                k.canonicalized(macos::resolve_key)
            },
        );
        #[cfg(target_os = "macos")]
        let system = {
            let (send, recv) = async_channel::unbounded();
            (
                macos::SystemObservers::start(send),
                Bridge::start(recv, app.clone(), |event| {
                    change(move |s, out| {
                        s.refresh_quick(
                            matches!(event, macos::SystemMutation::KeyboardLayout),
                            out,
                        );
                    })
                }),
            )
        };
        #[cfg(target_os = "linux")]
        let triggers = {
            let (send, recv) = async_channel::bounded(1);
            (
                shortcut::Triggers::new(send),
                Bridge::start(recv, app.clone(), |id| {
                    change(move |s, _| {
                        if let Some(n) = &s.quick.native {
                            n.triggers.0.fire(id);
                        }
                    })
                }),
            )
        };
        #[cfg(target_os = "linux")]
        let (factory, canonical) = (
            shortcut::LinuxShortcutBackendFactory::new(triggers.0.clone()),
            shortcut::IMPORTED,
        );
        let service = Service::new(
            settings.shortcut.clone(),
            settings.enabled,
            Box::new(factory),
            Box::new(|_| Ok(())),
            Box::new(canonical),
        );
        Ok(Self {
            window,
            panel,
            _keys: Bridge::start(service.trigger_receiver(), app, |()| action("toggle")),
            service: service.into(),
            settings,
            recording: false,
            restore: false,
            #[cfg(target_os = "macos")]
            _system: system,
            #[cfg(target_os = "linux")]
            triggers,
            #[cfg(target_os = "linux")]
            slide: None,
            #[cfg(target_os = "linux")]
            scale: 1.,
        })
    }
}
#[cfg(unix)]
impl S {
    fn refresh_quick(&mut self, layout: bool, out: &mut Effects) {
        let Some(n) = &mut self.quick.native else {
            return;
        };
        let settings = &self.settings.quick_terminal;
        let recording = self.preferences.recording_quick();
        let enabled = settings.enabled && !recording;
        if n.settings.shortcut != settings.shortcut || layout {
            match n.service.get_mut().prepare_shortcut_for_enabled(
                settings.shortcut.clone(),
                &[],
                enabled,
            ) {
                Ok(p) => {
                    n.service.get_mut().commit_prepared(p);
                    self.quick.error = None;
                }
                Err(e) => self.quick.error = Some(e.to_string()),
            }
        } else if n.settings.enabled != settings.enabled || n.recording != recording {
            self.quick.error = n
                .service
                .get_mut()
                .set_enabled(enabled)
                .err()
                .map(|e| e.to_string());
        }
        n.recording = recording;
        n.settings = settings.clone();
        #[cfg(target_os = "macos")]
        {
            let a = macos::accessibility_preferences();
            self.quick.opaque = a.reduce_transparency || a.increase_contrast;
        }
        if self.quick.visible
            && let Err(e) = n.prepare()
        {
            self.fail(e, out);
        }
        out.push(Effect::RedrawShared);
    }
}
#[cfg(unix)]
pub(crate) fn poll(d: &mut Desktop, tx: &mut rune::Tx) {
    if d.model.quick.native.as_ref().is_some_and(|n| {
        n.recording != d.model.preferences.recording_quick()
            || n.settings != d.model.settings.quick_terminal
    }) {
        dispatch(d, change(|s, out| s.refresh_quick(false, out)), tx);
    }
}
#[cfg(unix)]
pub(crate) fn spec(app: rune::AppHandle<Desktop>, q: &Settings) -> rune::SharedWindowSpec<Desktop> {
    rune::SharedWindowSpec::new(
        "quick",
        tr!("Quick Terminal"),
        (f32::from(q.width), f32::from(q.height)),
        crate::view::quick::view,
    )
    .options(
        rune::WindowOptions::default()
            .visible(false)
            .borderless(true)
            .transparent(true)
            .resizable(false)
            .always_on_top(true)
            .min_size((0., 0.)),
    )
    .macos_window(rune::MacWindowOptions::default().nonactivating_panel(true))
    .on_created(move |window| {
        let handle = app.clone();
        app.update(move |d, tx| {
            match Native::new(window, handle, d.model.settings.quick_terminal.clone()) {
                Ok(mut n) => {
                    d.model.quick.error = n.service.get_mut().start().err().map(|e| e.to_string());
                    #[cfg(target_os = "linux")]
                    {
                        n.scale = tx.scale();
                    }
                    d.model.quick.native = Some(n);
                    dispatch(
                        d,
                        change(|s, out| {
                            s.refresh_quick(false, out);
                            if s.quick.visible {
                                s.present_quick(false, out);
                            }
                        }),
                        tx,
                    );
                }
                Err(e) => dispatch(d, change(move |s, out| s.fail(e, out)), tx),
            }
        });
    })
    .on_focus(|d, active, tx| {
        crate::desktop::on_focus(d, active, tx);
        if active && let Some(id) = d.model.active(Win::Quick) {
            tx.set_keymap(crate::commands::keymap::active(&d.model));
            tx.focus(format!("pane-{id}"), false);
        }
    })
    .on_ime(super::input::ime)
    .on_close_request(|d, tx| {
        dispatch(d, action("close"), tx);
        rune::CloseResponse::Defer
    })
    .keep_running()
}
