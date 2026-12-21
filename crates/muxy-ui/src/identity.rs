use std::path::PathBuf;
use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppIdentity {
    pub display_name: String,
    pub app_id: String,
    pub executable: Result<PathBuf, String>,
    pub url_scheme: String,
    pub notification_activator: u128,
    pub toast_group: String,
    pub program_name: String,
    pub drop_down_panel_name: String,
    pub drop_down_panel_id: String,
    pub drop_down_shortcut_id: String,
    pub browser_world: String,
    pub portal_token_prefix: String,
    pub webview_scheme: String,
    pub webview_handler: String,
    pub log_prefix: String,
}

impl AppIdentity {
    pub fn generic() -> Self {
        Self {
            display_name: "App".to_owned(),
            app_id: "app".to_owned(),
            executable: Err("the application identity is not set".to_owned()),
            url_scheme: "app".to_owned(),
            notification_activator: 0,
            toast_group: "app".to_owned(),
            program_name: "app".to_owned(),
            drop_down_panel_name: "Drop-down".to_owned(),
            drop_down_panel_id: "app-panel".to_owned(),
            drop_down_shortcut_id: "app-shortcut".to_owned(),
            browser_world: "app-browser".to_owned(),
            portal_token_prefix: "app".to_owned(),
            webview_scheme: "app-ext".to_owned(),
            webview_handler: "app".to_owned(),
            log_prefix: "app".to_owned(),
        }
    }
}

static INSTALLED: OnceLock<AppIdentity> = OnceLock::new();
static GENERIC: OnceLock<AppIdentity> = OnceLock::new();

pub fn install(identity: AppIdentity) -> bool {
    INSTALLED.set(identity).is_ok()
}

pub fn installed() -> Option<&'static AppIdentity> {
    INSTALLED.get()
}

pub fn current() -> &'static AppIdentity {
    INSTALLED
        .get()
        .unwrap_or_else(|| GENERIC.get_or_init(AppIdentity::generic))
}
