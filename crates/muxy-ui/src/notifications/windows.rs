#![allow(
    clippy::inline_always,
    clippy::ref_as_ptr,
    reason = "The COM implement macro generates such code"
)]

use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use async_channel::{Receiver, Sender};
use muxy_core::capability::Capability;
use muxy_core::sync::lock;
use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{
    NotificationSetting, ToastNotification, ToastNotificationManager, ToastNotifier,
};
use windows::Win32::Foundation::CLASS_E_NOAGGREGATION;
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, CoRegisterClassObject, IClassFactory, IClassFactory_Impl,
    REGCLS_MULTIPLEUSE,
};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::Win32::UI::Notifications::{
    INotificationActivationCallback, INotificationActivationCallback_Impl,
    NOTIFICATION_USER_INPUT_DATA,
};
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::core::{BOOL, GUID, HSTRING, IUnknown, Interface, PCWSTR, Ref, implement};

use super::Event;
use crate::{AppIdentity, tr};

pub const CAPABILITY: Capability = Capability::Supported;

pub fn identify_process() {
    if let Some(identity) = crate::identity::installed() {
        let _ = unsafe {
            SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(identity.app_id.as_str()))
        };
    }
}

pub const ACTIVATION_ARGUMENT: &str = "-Embedding";

pub fn registration(identity: &AppIdentity) -> Result<Vec<crate::registry::Value>, String> {
    let executable = identity.executable.clone()?;
    let activator = format!("{{{:?}}}", GUID::from_u128(identity.notification_activator));
    let application = format!(r"Software\Classes\AppUserModelId\{}", identity.app_id);
    Ok(vec![
        (
            application.clone(),
            "DisplayName",
            identity.display_name.clone(),
        ),
        (application, "CustomActivator", activator.clone()),
        (
            format!(r"Software\Classes\CLSID\{activator}\LocalServer32"),
            "",
            format!("\"{}\"", executable.to_string_lossy()),
        ),
    ])
}

fn tag(id: &str) -> String {
    let hash = id.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

enum Command {
    Deliver {
        id: String,
        title: String,
        body: String,
        opens: bool,
    },
    Clear(Vec<String>),
    Refresh,
}

#[derive(Debug)]
pub(super) struct Service {
    commands: mpsc::Sender<Command>,
    availability: Arc<Mutex<Capability>>,
}

struct Worker {
    notifier: ToastNotifier,
    app_id: String,
    group: String,
    display_name: String,
    availability: Arc<Mutex<Capability>>,
    events: Sender<Event>,
}

fn unavailable(error: &dyn std::fmt::Display) -> Capability {
    Capability::Unavailable(
        tr!(
            "Windows refused to set up notifications: %@",
            error.to_string()
        )
        .to_string(),
    )
}

impl Service {
    pub(super) fn start() -> Result<(Self, Receiver<Event>), Capability> {
        let identity = crate::identity::installed()
            .ok_or_else(|| unavailable(&"the application identity is not set"))?;
        crate::registry::set_user_values(
            registration(identity).map_err(|error| unavailable(&error))?,
        )
        .map_err(|error| unavailable(&error))?;
        let activator = GUID::from_u128(identity.notification_activator);
        let app_id = identity.app_id.clone();
        let group = identity.toast_group.clone();
        let display_name = identity.display_name.clone();
        let (events, reported) = async_channel::bounded(32);
        let (commands, queue) = mpsc::channel();
        let (ready, started) = mpsc::channel();
        let availability = Arc::new(Mutex::new(Capability::Supported));
        let shared = availability.clone();
        thread::Builder::new()
            .name("notifications".into())
            .spawn(move || {
                let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
                let factory: IClassFactory = Factory(events.clone()).into();
                if let Err(error) = unsafe {
                    CoRegisterClassObject(
                        &raw const activator,
                        &factory,
                        CLSCTX_LOCAL_SERVER,
                        REGCLS_MULTIPLEUSE,
                    )
                } {
                    let _ = ready.send(Err(unavailable(&error.message())));
                    return;
                }
                let notifier = match ToastNotificationManager::CreateToastNotifierWithId(
                    &HSTRING::from(app_id.as_str()),
                ) {
                    Ok(notifier) => notifier,
                    Err(error) => {
                        let _ = ready.send(Err(unavailable(&error.message())));
                        return;
                    }
                };
                let worker = Worker {
                    notifier,
                    app_id,
                    group,
                    display_name,
                    availability: shared,
                    events,
                };
                worker.report(worker.setting());
                let _ = ready.send(Ok(()));
                worker.serve(&queue);
            })
            .map_err(|error| unavailable(&error))?;
        started.recv().map_err(|error| unavailable(&error))??;
        Ok((
            Self {
                commands,
                availability,
            },
            reported,
        ))
    }

    pub(super) fn capability(&self) -> Capability {
        lock(&self.availability).clone()
    }

    pub(super) fn refresh(&self) {
        let _ = self.commands.send(Command::Refresh);
    }

    pub(super) fn deliver(&self, id: &str, title: &str, body: &str) {
        self.show(id, title, body, true);
    }

    pub(super) fn inform(&self, id: &str, title: &str, body: &str) {
        self.show(id, title, body, false);
    }

    fn show(&self, id: &str, title: &str, body: &str, opens: bool) {
        let _ = self.commands.send(Command::Deliver {
            id: id.to_owned(),
            title: title.to_owned(),
            body: body.to_owned(),
            opens,
        });
    }

    pub(super) fn clear(&self, ids: &[String]) {
        let _ = self.commands.send(Command::Clear(ids.to_vec()));
    }
}

impl Worker {
    fn serve(self, queue: &mpsc::Receiver<Command>) {
        for command in queue {
            match command {
                Command::Deliver {
                    id,
                    title,
                    body,
                    opens,
                } => {
                    if let Err(error) = self.deliver(&id, &title, &body, opens) {
                        self.report(Capability::Unavailable(
                            tr!("Windows refused a notification: %@", error.message()).to_string(),
                        ));
                    }
                }
                Command::Clear(ids) => {
                    if let Ok(history) = ToastNotificationManager::History() {
                        for id in &ids {
                            let _ = history.RemoveGroupedTagWithId(
                                &HSTRING::from(tag(id)),
                                &HSTRING::from(self.group.as_str()),
                                &HSTRING::from(self.app_id.as_str()),
                            );
                        }
                    }
                }
                Command::Refresh => self.report(self.setting()),
            }
        }
    }

    fn deliver(&self, id: &str, title: &str, body: &str, opens: bool) -> windows::core::Result<()> {
        let content = XmlDocument::new()?;
        content.LoadXml(&HSTRING::from(toast(opens.then_some(id), title, body)))?;
        let toast = ToastNotification::CreateToastNotification(&content)?;
        toast.SetTag(&HSTRING::from(tag(id)))?;
        toast.SetGroup(&HSTRING::from(self.group.as_str()))?;
        self.notifier.Show(&toast)
    }

    fn setting(&self) -> Capability {
        match self.notifier.Setting() {
            Ok(NotificationSetting::Enabled) | Err(_) => Capability::Supported,
            Ok(_) => Capability::Unavailable(
                tr!(
                    "Notifications are turned off for %@ in Windows Settings.",
                    self.display_name.as_str()
                )
                .to_string(),
            ),
        }
    }

    fn report(&self, capability: Capability) {
        let mut current = lock(&self.availability);
        if *current != capability {
            current.clone_from(&capability);
            let _ = self.events.try_send(Event::Capability(capability));
        }
    }
}

fn toast(opens: Option<&str>, title: &str, body: &str) -> String {
    let launch = opens.map_or_else(String::new, |id| format!(r#" launch="{}""#, escaped(id)));
    format!(
        r#"<toast{launch}><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text></binding></visual></toast>"#,
        escaped(title),
        escaped(body)
    )
}

#[implement(IClassFactory)]
struct Factory(Sender<Event>);

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        interface: *const GUID,
        object: *mut *mut core::ffi::c_void,
    ) -> windows::core::Result<()> {
        if !outer.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let activator: IUnknown = Activator(self.0.clone()).into();
        unsafe { activator.query(interface, object) }.ok()
    }

    fn LockServer(&self, _lock: BOOL) -> windows::core::Result<()> {
        Ok(())
    }
}

#[implement(INotificationActivationCallback)]
struct Activator(Sender<Event>);

impl INotificationActivationCallback_Impl for Activator_Impl {
    fn Activate(
        &self,
        _app: &PCWSTR,
        arguments: &PCWSTR,
        _data: *const NOTIFICATION_USER_INPUT_DATA,
        _count: u32,
    ) -> windows::core::Result<()> {
        let id = unsafe { arguments.to_string() }.unwrap_or_default();
        if !id.is_empty() {
            let _ = self.0.try_send(Event::Opened(id));
        }
        Ok(())
    }
}

fn escaped(text: &str) -> String {
    text.chars()
        .filter(|character| !character.is_control() || matches!(character, '\t' | '\n' | '\r'))
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toast_text_is_shown_as_written() {
        assert_eq!(
            toast(None, "<b>1 & 2</b>\u{1b}", r#"say "hi""#),
            r#"<toast><visual><binding template="ToastGeneric"><text>&lt;b&gt;1 &amp; 2&lt;/b&gt;</text><text>say &quot;hi&quot;</text></binding></visual></toast>"#
        );
    }

    #[test]
    #[ignore = "shows a toast and waits for a click on it"]
    #[allow(clippy::expect_used, clippy::panic, reason = "Manual desktop check")]
    fn a_clicked_toast_reaches_the_app() {
        crate::identity::install(AppIdentity {
            display_name: "Notification check".to_owned(),
            app_id: "ui.notification-check".to_owned(),
            executable: std::env::current_exe().map_err(|error| error.to_string()),
            notification_activator: 0x6d0f_2b1a_7c4e_4a58_9e31_5b8d_a2c4_f607,
            ..AppIdentity::generic()
        });
        let (service, events) = Service::start().expect("notifications");
        service.deliver("check", "Notification check", "Click this notification");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while std::time::Instant::now() < deadline {
            match events.try_recv() {
                Ok(Event::Opened(id)) => return assert_eq!(id, "check"),
                Ok(Event::Capability(capability)) => panic!("{capability:?}"),
                Err(_) => thread::sleep(std::time::Duration::from_millis(50)),
            }
        }
        panic!("the toast was not clicked");
    }

    #[test]
    fn only_a_toast_that_opens_something_hands_its_identifier_to_a_click() {
        assert!(
            toast(Some(r#"remote:"7""#), "t", "b")
                .starts_with(r#"<toast launch="remote:&quot;7&quot;">"#)
        );
        assert!(toast(None, "t", "b").starts_with("<toast><visual>"));
    }

    #[test]
    fn an_alert_keeps_its_tag_across_runs_so_it_replaces_and_clears_its_toast() {
        assert_eq!(tag("7"), tag("7"));
        assert_ne!(tag("7"), tag("remote:7"));
        assert_eq!(tag(""), "cbf29ce484222325", "fixed, not seeded per run");
        assert!(tag(&"x".repeat(500)).len() <= 64, "within Windows' limit");
    }
}
