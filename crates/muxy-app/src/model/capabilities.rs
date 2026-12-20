use muxy_core::capability::{Capabilities, Capability, Feature};
use muxy_ui::drop_down_panel::platform::PanelFailure;
use muxy_ui::notifications::Failure as NotificationFailure;
use muxy_ui::runtime::Context;
use muxy_ui::webview::Failure as WebviewFailure;
use muxy_ui::{ServiceError, Support};

use super::AppModel;
use crate::l10n::tr;

pub(crate) trait UnavailableReason {
    fn reason(self) -> String;
}

impl UnavailableReason for String {
    fn reason(self) -> String {
        self
    }
}

impl UnavailableReason for WebviewFailure {
    fn reason(self) -> String {
        match self {
            Self::MissingWebKit(error) => tr!(
                "Extension pages need WebKitGTK 4.1, which could not be loaded: %@",
                error
            )
            .to_string(),
            Self::Native(error) => error,
        }
    }
}

impl UnavailableReason for PanelFailure {
    fn reason(self) -> String {
        match self {
            Self::Wayland => tr!("Quick Terminal requires an X11 desktop session. Wayland dropdown placement, hiding and activation are not supported by the window backend yet.").to_string(),
            Self::NoX11Display => tr!("Quick Terminal requires an X11 display.").to_string(),
            Self::NoX11Window => "Quick Terminal needs an X11 window".to_owned(),
            Self::Native(error) => error,
        }
    }
}

impl UnavailableReason for NotificationFailure {
    fn reason(self) -> String {
        let name = muxy_ui::identity::current().display_name.as_str();
        match self {
            Self::MissingAppBundle => tr!(
                "Desktop notifications need %@ to run from its app bundle.",
                name
            ),
            Self::DisabledInSystemSettings => tr!(
                "Notifications are turned off for %@ in System Settings.",
                name
            ),
            Self::SessionBus(error) => {
                tr!("Desktop notifications need the session's D-Bus: %@", error)
            }
            Self::NoService => tr!("No notification service is running on this desktop."),
            Self::DesktopRefused(error) => tr!("The desktop refused a notification: %@", error),
            Self::WindowsSetup(error) => tr!("Windows refused to set up notifications: %@", error),
            Self::DisabledInWindowsSettings => tr!(
                "Notifications are turned off for %@ in Windows Settings.",
                name
            ),
            Self::WindowsRefused(error) => tr!("Windows refused a notification: %@", error),
        }
        .to_string()
    }
}

pub(super) fn from_ui(support: Support<impl UnavailableReason>) -> Capability {
    match support {
        Ok(()) => Capability::Supported,
        Err(ServiceError::Unsupported) => Capability::Unsupported,
        Err(ServiceError::Unavailable(error)) => Capability::Unavailable(error.reason()),
    }
}

pub(crate) fn service_error(
    feature: Feature,
    error: ServiceError<impl UnavailableReason>,
) -> String {
    match error {
        ServiceError::Unsupported => feature.unsupported_reason().into_owned(),
        ServiceError::Unavailable(error) => error.reason(),
    }
}

fn backend(feature: Feature) -> Capability {
    match feature {
        Feature::ExtensionScripts => muxy_desktop_core::javascript::CAPABILITY,
        Feature::ExtensionWebviews => from_ui(muxy_ui::webview::CAPABILITY),
        Feature::QuickTerminal => from_ui(muxy_ui::drop_down_panel::platform::CAPABILITY),
        Feature::Notifications => from_ui(muxy_ui::notifications::CAPABILITY),
        Feature::ClipboardImages => from_ui(muxy_ui::pasteboard::IMAGE_SUBMISSION),
        Feature::CommandLineTool => crate::cli_install::CAPABILITY,
        Feature::Updates => crate::updater::CAPABILITY,
        Feature::AppHiding => Capability::of(cfg!(target_os = "macos")),
        Feature::BrowserPanes => from_ui(muxy_ui::browser::CAPABILITY),
        Feature::SshRemotes => Capability::of(!cfg!(windows)),
    }
}

pub(crate) fn backends() -> Capabilities {
    let mut capabilities = Capabilities::default();
    for feature in Feature::ALL {
        capabilities.set(feature, backend(feature));
    }
    capabilities
}

impl AppModel {
    pub(crate) fn supports(&self, feature: Feature) -> bool {
        self.capabilities.supports(feature)
    }

    pub(crate) fn require(&mut self, feature: Feature, cx: &mut Context<Self>) -> bool {
        let Some(reason) = self.capabilities.reason(feature) else {
            return true;
        };
        self.fail(reason.into_owned(), cx);
        false
    }

    pub(crate) fn forward(&mut self, feature: Feature, cx: &mut Context<Self>) {
        if self.require(feature, cx) {
            cx.propagate();
        }
    }
}
