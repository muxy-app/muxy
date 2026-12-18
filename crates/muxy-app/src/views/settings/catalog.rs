use muxy_core::tr_key;

use super::Category;

pub(super) struct Setting {
    pub(super) id: &'static str,
    pub(super) label: &'static str,
    pub(super) description: &'static str,
    pub(super) category: Category,
    pub(super) section: &'static str,
}

const SETTINGS: &[Setting] = &[
    Setting {
        id: "browser-enabled",
        label: tr_key!("Enable built-in browser"),
        description: tr_key!(
            "Open web pages in browser tabs and let muxy browser commands drive them."
        ),
        category: Category::Browser,
        section: tr_key!("General"),
    },
    Setting {
        id: "browser-terminal-links",
        label: tr_key!("Open terminal links in the browser"),
        description: tr_key!(
            "Command-click a web link in a terminal to open it in a browser tab instead of your system browser."
        ),
        category: Category::Browser,
        section: tr_key!("General"),
    },
    Setting {
        id: "browser-search-engine",
        label: tr_key!("Search engine"),
        description: tr_key!("Searches typed in the address bar use this engine."),
        category: Category::Browser,
        section: tr_key!("Browsing"),
    },
    Setting {
        id: "browser-home-page",
        label: tr_key!("Home page"),
        description: tr_key!(
            "The page new browser tabs open to. Leave it empty for the start page."
        ),
        category: Category::Browser,
        section: tr_key!("Browsing"),
    },
    Setting {
        id: "browser-profiles",
        label: tr_key!("Profiles"),
        description: tr_key!(
            "Profiles keep cookies and logins apart. New tabs use the default profile."
        ),
        category: Category::Browser,
        section: tr_key!("Profiles"),
    },
    Setting {
        id: "browser-import",
        label: tr_key!("Import from another browser"),
        description: tr_key!(
            "Bring history, bookmarks, or sign-ins from a browser on this computer."
        ),
        category: Category::Browser,
        section: tr_key!("Profiles"),
    },
    Setting {
        id: "backup-export",
        label: tr_key!("Export backup"),
        description: tr_key!(
            "Save settings, themes, extension preferences, projects, workspaces, and terminal layouts to a .muxy file."
        ),
        category: Category::Backup,
        section: tr_key!("Backup & Restore"),
    },
    Setting {
        id: "backup-restore",
        label: tr_key!("Restore backup"),
        description: tr_key!(
            "Choose a .muxy backup or a 1.x settings.json file. Review the import before applying it on the next launch."
        ),
        category: Category::Backup,
        section: tr_key!("Backup & Restore"),
    },
    Setting {
        id: "backup-legacy",
        label: tr_key!("Import from Muxy 1.x"),
        description: tr_key!(
            "Import supported settings and local projects from the installed 1.x app, only its projects and workspaces, or a backup file. Unsupported options are skipped."
        ),
        category: Category::Backup,
        section: tr_key!("Migration"),
    },
    Setting {
        id: "backup-files",
        label: tr_key!("Configuration files"),
        description: tr_key!(
            "Open configuration files in the system editor. After editing app settings, run muxy config reload or restart Muxy. Terminal settings reload when Muxy or Settings becomes active."
        ),
        category: Category::Backup,
        section: tr_key!("Configuration"),
    },
    Setting {
        id: "ai-commit-provider",
        label: tr_key!("Commit provider"),
        description: tr_key!(
            "AI CLI that drafts commit messages. Auto uses the first installed provider."
        ),
        category: Category::Ai,
        section: tr_key!("Commit"),
    },
    Setting {
        id: "ai-commit-prompt",
        label: tr_key!("Commit prompt"),
        description: tr_key!(
            "AI drafts only the commit message. Muxy commits, and pushes when you choose to. An empty prompt uses the default. Do not include secrets."
        ),
        category: Category::Ai,
        section: tr_key!("Commit"),
    },
    Setting {
        id: "ai-create-pr-provider",
        label: tr_key!("Pull request provider"),
        description: tr_key!(
            "AI CLI that drafts pull requests. Auto uses the first installed provider."
        ),
        category: Category::Ai,
        section: tr_key!("Create Pull Request"),
    },
    Setting {
        id: "ai-create-pr-prompt",
        label: tr_key!("Pull request prompt"),
        description: tr_key!(
            "AI drafts the title, summary, branch name, and target branch. You review them before Muxy commits, pushes, and opens the pull request. An empty prompt uses the default."
        ),
        category: Category::Ai,
        section: tr_key!("Create Pull Request"),
    },
    Setting {
        id: "prompt-provider",
        label: tr_key!("Prompt provider"),
        description: tr_key!(
            "AI CLI that rewrites the Rich Input draft. Auto uses the first installed CLI."
        ),
        category: Category::Ai,
        section: tr_key!("Prompt Enhancer"),
    },
    Setting {
        id: "prompt-model",
        label: tr_key!("Prompt model"),
        description: tr_key!(
            "Model id for that CLI. Leave empty to use its default. Xal has no confirmed model flag: clear this to use its default."
        ),
        category: Category::Ai,
        section: tr_key!("Prompt Enhancer"),
    },
    Setting {
        id: "prompt-instructions",
        label: tr_key!("Prompt instructions"),
        description: tr_key!(
            "Instructions for rewriting the Rich Input draft. An empty prompt uses the default. Do not include secrets."
        ),
        category: Category::Ai,
        section: tr_key!("Prompt Enhancer"),
    },
    Setting {
        id: "composer-clear-after",
        label: tr_key!("Clear after sending"),
        description: tr_key!("Clear the draft only after every terminal confirms delivery."),
        category: Category::Composer,
        section: tr_key!("Behavior"),
    },
    Setting {
        id: "composer-clear-close",
        label: tr_key!("Clear on close"),
        description: tr_key!("Discard the draft when closing Composer or switching projects."),
        category: Category::Composer,
        section: tr_key!("Behavior"),
    },
    Setting {
        id: "composer-images",
        label: tr_key!("Image submission"),
        description: tr_key!(
            "Paste image contents into compatible terminal apps or insert the saved image path."
        ),
        category: Category::Composer,
        section: tr_key!("Behavior"),
    },
    Setting {
        id: "composer-font",
        label: tr_key!("Composer font"),
        description: tr_key!("Font family used for composing text."),
        category: Category::Composer,
        section: tr_key!("Text"),
    },
    Setting {
        id: "composer-line-height",
        label: tr_key!("Composer line height"),
        description: tr_key!("Line spacing from 1.1 to 2.0."),
        category: Category::Composer,
        section: tr_key!("Text"),
    },
    Setting {
        id: "quick-enabled",
        label: tr_key!("Enable Quick Terminal"),
        description: tr_key!("Show a persistent home-directory shell with a shortcut."),
        category: Category::QuickTerminal,
        section: tr_key!("General"),
    },
    Setting {
        id: "quick-pinned",
        label: tr_key!("Pin Quick Terminal"),
        description: tr_key!(
            "Keep Quick Terminal open and above other windows when it loses focus. Same as its pin button."
        ),
        category: Category::QuickTerminal,
        section: tr_key!("General"),
    },
    Setting {
        id: "quick-shortcut",
        label: tr_key!("Open Quick Terminal"),
        description: tr_key!("Record a system-wide shortcut to open Quick Terminal."),
        category: Category::QuickTerminal,
        section: tr_key!("Shortcut"),
    },
    Setting {
        id: "quick-size",
        label: tr_key!("Terminal size"),
        description: tr_key!("Width 480–1200; height 280–800 pixels."),
        category: Category::QuickTerminal,
        section: tr_key!("Size"),
    },
    Setting {
        id: "quick-light-theme",
        label: tr_key!("Light theme"),
        description: tr_key!(
            "Colors for Quick Terminal when macOS uses light appearance. Same as App follows the app's light theme."
        ),
        category: Category::QuickTerminal,
        section: tr_key!("Appearance"),
    },
    Setting {
        id: "quick-dark-theme",
        label: tr_key!("Dark theme"),
        description: tr_key!(
            "Colors for Quick Terminal when macOS uses dark appearance. Same as App follows the app's dark theme."
        ),
        category: Category::QuickTerminal,
        section: tr_key!("Appearance"),
    },
    Setting {
        id: "quick-transparency",
        label: tr_key!("Terminal transparency"),
        description: tr_key!("Transparency of the terminal background."),
        category: Category::QuickTerminal,
        section: tr_key!("Appearance"),
    },
    Setting {
        id: "quick-blur",
        label: tr_key!("Background vibrancy"),
        description: tr_key!("Vibrancy of the glass background."),
        category: Category::QuickTerminal,
        section: tr_key!("Appearance"),
    },
    Setting {
        id: "server",
        label: tr_key!("Local server"),
        description: tr_key!(
            "The server that keeps this computer's terminals running. Restarting or stopping it ends all of them."
        ),
        category: Category::LocalServer,
        section: tr_key!("Connection"),
    },
    Setting {
        id: "background-activity",
        label: tr_key!("Keep terminals running after quitting"),
        description: tr_key!(
            "macOS ends terminals when Muxy quits unless Muxy may run in the background. Allow it in Login Items settings."
        ),
        category: Category::LocalServer,
        section: tr_key!("Connection"),
    },
    Setting {
        id: "default-shell",
        label: tr_key!("Default shell (executable path)"),
        description: tr_key!(
            "Shell for new sessions. Leave empty to use $SHELL, falling back to /bin/zsh."
        ),
        category: Category::LocalServer,
        section: tr_key!("Sessions"),
    },
    Setting {
        id: "history-budget",
        label: tr_key!("History budget per session (MiB)"),
        description: tr_key!(
            "Retained terminal history, from 0 to 65536 MiB. Saved-history changes take effect at the next server start."
        ),
        category: Category::LocalServer,
        section: tr_key!("Sessions"),
    },
    Setting {
        id: "shell-integration",
        label: tr_key!("Shell integration"),
        description: tr_key!(
            "Enable working-directory tracking and prompt navigation in new sessions."
        ),
        category: Category::LocalServer,
        section: tr_key!("Sessions"),
    },
    Setting {
        id: "resume-programs",
        label: tr_key!("Resume programs after a restart"),
        description: tr_key!(
            "Start Claude Code and programs that report how to resume again after the server restarts. Needs shell integration in zsh or Bash."
        ),
        category: Category::LocalServer,
        section: tr_key!("Sessions"),
    },
    Setting {
        id: "resume-allowlist",
        label: tr_key!("Programs to resume"),
        description: tr_key!(
            "Program names that may resume, separated by commas. Others start a plain shell."
        ),
        category: Category::LocalServer,
        section: tr_key!("Sessions"),
    },
];

pub(super) fn control_label(id: &str) -> Option<&'static str> {
    setting(id).map(|setting| setting.label).or(match id {
        "file-pattern" => Some(tr_key!("File pattern")),
        "file-opener" => Some(tr_key!("Open with")),
        "command-name" => Some(tr_key!("Name")),
        "command-text" => Some(tr_key!("Command")),
        "quick-width" => Some(tr_key!("Width")),
        "quick-height" => Some(tr_key!("Height")),
        "browser-profile-name" => Some(tr_key!("Profile name")),
        "codepoint-range" => Some(tr_key!("Range")),
        "keybind-parameter" => Some(tr_key!("Value")),
        "keybind-action" => Some(tr_key!("Action")),
        "padding-left" => Some(tr_key!("Left padding")),
        "padding-right" => Some(tr_key!("Right padding")),
        "padding-top" => Some(tr_key!("Top padding")),
        "padding-bottom" => Some(tr_key!("Bottom padding")),
        _ => None,
    })
}

pub(super) fn settings() -> impl Iterator<Item = &'static Setting> {
    SETTINGS
        .iter()
        .chain(super::fields::FIELDS.iter().map(|field| &field.setting))
}

pub(super) fn setting(id: &str) -> Option<&'static Setting> {
    settings().find(|setting| setting.id == id)
}

pub(super) fn search_aliases(id: &str) -> &'static str {
    match id {
        "interface-size" => "zoom density",
        "file-rules" | "file-registrations" | "always-ask-files" => {
            "open files with opener default custom extension associations patterns chooser"
        }
        "extension-sidebar" => "custom replace",
        "server" => "stop restart connect local mac computer",
        _ => "",
    }
}
