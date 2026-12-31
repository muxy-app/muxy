use super::catalog::Setting;
use super::pickers::FontSlot;
use super::slider::{Commit, Slider};
use super::{
    Category, PickerKind, SettingsEvent, SettingsView, Snapshot, ai, appearance, backup, browser,
    composer, files, quick_terminal, server, terminal, terminal_lists,
};
use crate::l10n::{tr_key, translate};
use crate::model::preferences::{
    AgentsPanelToggle, BrowserChange, Change, ComposerToggle, WorktreeToggle,
};
use muxy_app_core::settings::{
    AgentsPanelDensity, AgentsPanelGrouping, AgentsPanelIcon, CellHeight, CloseBehavior,
    InterfaceSize, NewPaneDirectory, PaddingColor, SidebarCollapsedStyle, SidebarView,
    TerminalColor, TerminalSettings,
};
use muxy_desktop_core::repository_actions::Action;
use muxy_protocol::CursorShape;
use muxy_ui::controls::{self, Choice};
use muxy_ui::form::Form;
use muxy_ui::runtime::{AnyElement, Context, IntoElement, SharedString};
use muxy_ui::{Length, Stack};

type Key = &'static str;
pub(super) type Choices = &'static [(Key, Key)];
type ListRenderer =
    fn(&SettingsView, &str, &mut Context<SettingsView>) -> (AnyElement, Option<AnyElement>);

type CustomRenderer = fn(&SettingsView, Key, &str, &mut Context<SettingsView>) -> AnyElement;

enum Control {
    Toggle(fn(&Snapshot) -> bool, fn(bool) -> Change),
    TerminalToggle(fn(&Snapshot) -> bool),
    Segments {
        name: Option<Key>,
        selected: fn(&Snapshot) -> Key,
        choices: Choices,
        write: fn(&str) -> Option<Change>,
    },
    Picker(PickerKind, fn(&Snapshot) -> &str),
    Prompt(Option<Action>),
    Text(fn(&Snapshot) -> String),
    Number(fn(&Snapshot) -> f32, (f32, f32), f32),
    Scale(fn(&Snapshot) -> f32, (f32, f32), f32, Key, Commit),
    TerminalChoice(fn(&TerminalSettings) -> String, Choices),
    Adjustment(fn(&TerminalSettings) -> CellHeight),
    Color(fn(&TerminalSettings) -> Option<TerminalColor>),
    StyleFont(FontSlot),
    List(ListRenderer),
    Stacked(fn(&SettingsView, &mut Context<SettingsView>) -> AnyElement),
    Custom(CustomRenderer),
    ActionGroup(CustomRenderer),
    FileRules,
    Registrations,
    DescribedPicker(
        PickerKind,
        fn(&Snapshot) -> (SharedString, Option<SharedString>),
    ),
}

use Control::{
    ActionGroup, Adjustment, Color, Custom, DescribedPicker, FileRules, List, Number, Picker,
    Prompt, Registrations, Scale, Segments, Stacked, StyleFont, TerminalChoice, TerminalToggle,
    Text, Toggle,
};

pub(super) struct Field {
    pub(super) setting: Setting,
    control: Control,
    visible: fn(&Snapshot) -> bool,
    enabled: fn(&Snapshot) -> bool,
}

macro_rules! segments {
    (|$s:ident| $read:expr, $kind:ident, $($variant:ident => ($value:literal, $label:expr)),+ ; $name:expr) => {
        Segments {
            name: $name,
            selected: |$s| match $read {
                $($kind::$variant => $value),+
            },
            choices: &[$(($value, $label)),+],
            write: |value| match value {
                $($value => Some(Change::$kind($kind::$variant)),)+
                _ => None,
            },
        }
    };
}

macro_rules! fields {
    (@visible) => { |_| true };
    (@visible $test:expr) => { $test };
    ($($category:ident { $($section:expr => {
        $($id:expr, $label:expr, $description:expr => $control:expr
            $(, if $visible:expr)? $(, enabled $enabled:expr)?;)+
    })+ })+) => {
        pub(super) fn sections(category: Category) -> &'static [Key] {
            match category {
                $(Category::$category => &[$($section),+],)+
                _ => &[],
            }
        }

        pub(super) static FIELDS: &[Field] = &[$($($(
            Field {
                setting: Setting {
                    id: $id, label: $label, description: $description,
                    category: Category::$category, section: $section,
                },
                control: $control,
                visible: fields!(@visible $($visible)?),
                enabled: fields!(@visible $($enabled)?),
            },
        )+)+)+];
    };
}

fields! {
    Browser {
        tr_key!("General") => {
            "browser-enabled", tr_key!("Enable built-in browser"),
                tr_key!("Open web pages in browser tabs and let muxy browser commands drive them.")
                => Toggle(|s| s.settings.browser.enabled,
                    |v| Change::Browser(BrowserChange::Enabled(v)));
            "browser-terminal-links", tr_key!("Open terminal links in the browser"),
                tr_key!("Command-click a web link in a terminal to open it in a browser tab instead of your system browser.")
                => Toggle(|s| s.settings.browser.open_terminal_links,
                    |v| Change::Browser(BrowserChange::TerminalLinks(v))), if browser::supported;
        }
        tr_key!("Browsing") => {
            "browser-search-engine", tr_key!("Search engine"),
                tr_key!("Searches typed in the address bar use this engine.")
                => Stacked(browser::engine), if browser::supported;
            "browser-home-page", tr_key!("Home page"),
                tr_key!("The page new browser tabs open to. Leave it empty for the start page.")
                => Text(|s| s.settings.browser.home_page.clone()), if browser::supported;
        }
        tr_key!("Profiles") => {
            "browser-profiles", tr_key!("Profiles"),
                tr_key!("Profiles keep cookies and logins apart. New tabs use the default profile.")
                => Stacked(browser::profiles), if browser::supported;
            "browser-import", tr_key!("Import from another browser"),
                tr_key!("Bring history, bookmarks, or sign-ins from a browser on this computer.")
                => Stacked(browser::sources), if browser::supported;
        }
    }
    Backup {
        tr_key!("Backup & Restore") => {
            "backup-export", tr_key!("Export backup"),
                tr_key!("Save settings, themes, extension preferences, projects, workspaces, and terminal layouts to a .muxy file.")
                => Custom(backup::actions);
            "backup-restore", tr_key!("Restore backup"),
                tr_key!("Choose a .muxy backup or a 1.x settings.json file. Review the import before applying it on the next launch.")
                => ActionGroup(backup::actions);
        }
        tr_key!("Migration") => {
            "backup-legacy", tr_key!("Import from Muxy 1.x"),
                tr_key!("Import supported settings and local projects from the installed 1.x app, only its projects and workspaces, or a backup file. Unsupported options are skipped.")
                => ActionGroup(backup::actions);
        }
        tr_key!("Configuration") => {
            "backup-files", tr_key!("Configuration files"),
                tr_key!("Open configuration files in the system editor. After editing app settings, run muxy config reload or restart Muxy. Terminal settings reload when Muxy or Settings becomes active.")
                => ActionGroup(backup::files);
        }
    }
    Ai {
        tr_key!("Commit") => {
            "ai-commit-provider", tr_key!("Commit provider"),
                tr_key!("AI CLI that drafts commit messages. Auto uses the first installed provider.")
                => DescribedPicker(PickerKind::AiProvider(Action::Commit),
                    |s| ai::provider_label(s, Action::Commit.key()));
            "ai-commit-prompt", tr_key!("Commit prompt"),
                tr_key!("AI drafts only the commit message. Muxy commits, and pushes when you choose to. An empty prompt uses the default. Do not include secrets.")
                => Prompt(Some(Action::Commit));
        }
        tr_key!("Create Pull Request") => {
            "ai-create-pr-provider", tr_key!("Pull request provider"),
                tr_key!("AI CLI that drafts pull requests. Auto uses the first installed provider.")
                => DescribedPicker(PickerKind::AiProvider(Action::CreatePullRequest),
                    |s| ai::provider_label(s, Action::CreatePullRequest.key()));
            "ai-create-pr-prompt", tr_key!("Pull request prompt"),
                tr_key!("AI drafts the title, summary, branch name, and target branch. You review them before Muxy commits, pushes, and opens the pull request. An empty prompt uses the default.")
                => Prompt(Some(Action::CreatePullRequest));
        }
        tr_key!("Prompt Enhancer") => {
            "prompt-provider", tr_key!("Prompt provider"),
                tr_key!("AI CLI that rewrites the Composer draft. Auto uses the first installed CLI.")
                => DescribedPicker(PickerKind::PromptProvider,
                    |s| ai::provider_label(s, crate::prompt::PROMPT_PROVIDER));
            crate::prompt::PROMPT_MODEL, tr_key!("Prompt model"),
                tr_key!("Model id for that CLI. Leave empty to use its default. Xal has no confirmed model flag: clear this to use its default.")
                => Text(|s| s.settings.ai.prompts.get(crate::prompt::PROMPT_MODEL).cloned().unwrap_or_default());
            crate::prompt::PROMPT_INSTRUCTIONS, tr_key!("Prompt instructions"),
                tr_key!("Instructions for rewriting the Composer draft. An empty prompt uses the default. Do not include secrets.")
                => Prompt(None);
        }
    }
    Composer {
        tr_key!("Behavior") => {
            ComposerToggle::ClearAfter.id(), tr_key!("Clear after sending"),
                tr_key!("Clear the draft only after every terminal confirms delivery.")
                => Toggle(|s| s.settings.composer.clear_after_sending,
                    |v| Change::Composer(ComposerToggle::ClearAfter, v));
            ComposerToggle::ClearClose.id(), tr_key!("Clear on close"),
                tr_key!("Discard the draft when closing Composer or switching projects.")
                => Toggle(|s| s.settings.composer.clear_on_close,
                    |v| Change::Composer(ComposerToggle::ClearClose, v));
            ComposerToggle::Images.id(), tr_key!("Image submission"),
                tr_key!("Paste image contents into compatible terminal apps or insert the saved image path.")
                => Custom(composer::images);
        }
        tr_key!("Text") => {
            "composer-font", tr_key!("Composer font"),
                tr_key!("Font family used for composing text.")
                => StyleFont(FontSlot::Composer);
            "composer-line-height", tr_key!("Composer line height"),
                tr_key!("Line spacing from 1.1 to 2.0.")
                => Scale(|s| s.settings.composer.line_height, (1.1, 2.0), 0.05, "", Commit::Field);
        }
    }
    QuickTerminal {
        tr_key!("General") => {
            "quick-enabled", tr_key!("Enable Quick Terminal"),
                tr_key!("Show a persistent home-directory shell with a shortcut.")
                => Custom(quick_terminal::toggle);
            "quick-pinned", tr_key!("Pin Quick Terminal"),
                tr_key!("Keep Quick Terminal open and above other windows when it loses focus. Same as its pin button.")
                => Custom(quick_terminal::toggle);
        }
        tr_key!("Shortcut") => {
            "quick-shortcut", tr_key!("Open Quick Terminal"),
                tr_key!("Record a system-wide shortcut to open Quick Terminal.")
                => Custom(quick_terminal::shortcut);
        }
        tr_key!("Size") => {
            "quick-size", tr_key!("Terminal size"),
                tr_key!("Width 480–1200; height 280–800 pixels.")
                => Custom(quick_terminal::size);
        }
        tr_key!("Appearance") => {
            "quick-light-theme", tr_key!("Light theme"),
                tr_key!("Colors for Quick Terminal when macOS uses light appearance. Same as App follows the app's light theme.")
                => DescribedPicker(PickerKind::QuickTheme(false),
                    |s| (quick_terminal::theme_label(&s.settings.quick_terminal, false), None));
            "quick-dark-theme", tr_key!("Dark theme"),
                tr_key!("Colors for Quick Terminal when macOS uses dark appearance. Same as App follows the app's dark theme.")
                => DescribedPicker(PickerKind::QuickTheme(true),
                    |s| (quick_terminal::theme_label(&s.settings.quick_terminal, true), None));
            "quick-transparency", tr_key!("Terminal transparency"),
                tr_key!("Transparency of the terminal background.")
                => Scale(|s| f32::from(s.settings.quick_terminal.transparency),
                    (0.0, 55.0), 1.0, "%", Commit::Quick);
            "quick-blur", tr_key!("Background vibrancy"),
                tr_key!("Vibrancy of the glass background.")
                => Scale(|s| f32::from(s.settings.quick_terminal.blur),
                    (0.0, 100.0), 1.0, "%", Commit::Quick);
        }
    }
    LocalServer {
        tr_key!("Connection") => {
            "server", tr_key!("Local server"),
                tr_key!("The server that keeps this computer's terminals running. Restarting or stopping it ends all of them.")
                => Custom(server::server_controls);
            "background-activity", tr_key!("Keep terminals running after quitting"),
                tr_key!("macOS ends terminals when Muxy quits unless Muxy may run in the background. Allow it in Login Items settings.")
                => Custom(server::background_activity), if |_| cfg!(target_os = "macos");
        }
        tr_key!("Sessions") => {
            "default-shell", tr_key!("Default shell (executable path)"),
                tr_key!("Shell for new sessions. Leave empty to use your login shell.")
                => Text(|s| s.server.as_ref().and_then(|doc| doc.default_shell.as_ref())
                    .map_or_else(String::new, |path| String::from_utf8_lossy(&path.0).into_owned())),
                    if server::loaded, enabled server::connected;
            "history-budget", tr_key!("History budget per session (MiB)"),
                tr_key!("Retained terminal history, from 0 to 65536 MiB. Saved-history changes take effect at the next server start.")
                => Number(server::history_budget, (0.0, 65536.0), 1.0),
                    if server::loaded, enabled server::connected;
            "shell-integration", tr_key!("Shell integration"),
                tr_key!("Enable working-directory tracking and prompt navigation in new sessions.")
                => Toggle(|s| s.server.as_ref().is_some_and(|doc| doc.shell_integration),
                    Change::ShellIntegration), if server::loaded, enabled server::connected;
            "resume-programs", tr_key!("Resume programs after a restart"),
                tr_key!("Start Claude Code and programs that report how to resume again after the server restarts. Needs shell integration in zsh or Bash.")
                => Toggle(|s| s.server.as_ref().and_then(|doc| doc.resume_programs).unwrap_or_default(),
                    Change::ResumePrograms), if server::supports_resume,
                    enabled server::connected;
            "resume-allowlist", tr_key!("Programs to resume"),
                tr_key!("Program names that may resume, separated by commas. Others start a plain shell.")
                => Stacked(server::resume_allowlist),
                    if |s| server::supports_resume(s) && s.server.as_ref().is_some_and(|doc| doc.resume_allowlist.is_some()),
                    enabled server::connected;
        }
    }
    General {
        tr_key!("Closing terminals") => {
            "close-behavior", tr_key!("When closing tabs or panes"),
                tr_key!("Close sessions unused by other panes, or detach to keep them running and reopen them from Existing Terminals.")
                => segments!(|s| s.settings.window.close_behavior, CloseBehavior,
                    CloseSession => ("close", tr_key!("Close sessions")),
                    Detach => ("detach", tr_key!("Detach")); None);
            "confirm-process", tr_key!("Confirm before closing a running process"),
                tr_key!("Ask before ending a running command. Detaching never requires confirmation.")
                => Toggle(|s| s.settings.window.confirm_running_process, Change::ConfirmProcess);
        }
        tr_key!("Files") => {
            "always-ask-files", tr_key!("Always show the file opener"),
                tr_key!("Show a chooser for supported files, even with one matching extension or a saved default.")
                => Toggle(|s| s.settings.openers.always_ask, Change::AlwaysAskFiles);
            "file-rules", tr_key!("File type rules"),
                tr_key!("The first matching available rule wins. Choose a default, Always ask, or the file manager. Assign custom types to an extension here. Remove a rule to restore automatic matching.")
                => FileRules;
            "file-registrations", tr_key!("Registered file types"),
                tr_key!("Patterns declared by enabled extensions. The project app in the topbar only opens the project when clicked.")
                => Registrations;
        }
        tr_key!("Window size") => {
            "width", tr_key!("Default window width"),
                tr_key!("Width in pixels for a new workspace window when no saved bounds exist.")
                => Number(|s| s.settings.window.default_size[0], (640.0, 16384.0), 10.0);
            "height", tr_key!("Default window height"),
                tr_key!("Height in pixels for a new workspace window when no saved bounds exist.")
                => Number(|s| s.settings.window.default_size[1], (400.0, 16384.0), 10.0);
        }
        tr_key!("Worktrees") => {
            "worktree-template", tr_key!("Default worktree path template"),
                tr_key!("For example ../{base-dir}.{branch}. Must include {branch}; also supports {project-name}. Relative paths start in the project folder. Overrides the default folder.")
                => Text(|s| s.settings.worktrees.default_location.path_template.clone());
            "worktree-folder", tr_key!("Default worktree folder"),
                tr_key!("Worktrees go in <folder>/<project>/<name>. Leave both location settings empty to use ~/.muxy/worktrees.")
                => Text(|s| s.settings.worktrees.default_location.parent_path.clone());
        }
    }
    Appearance {
        tr_key!("Language") => {
            "app-language", tr_key!("App language"),
                tr_key!("English is built in. Additional languages can be provided by enabled extensions.")
                => DescribedPicker(PickerKind::AppLanguage, appearance::language);
            "more-languages", tr_key!("More languages"),
                tr_key!("Find and install language packs in Extensions.")
                => Custom(|pane, _, _, cx| appearance::browse_languages(pane, cx));
        }
        tr_key!("Themes") => {
            "light-theme", tr_key!("Light theme"),
                tr_key!("Colors for the interface and terminals when macOS uses light appearance.")
                => Picker(PickerKind::Theme(false), |s| &s.settings.appearance.light_theme);
            "dark-theme", tr_key!("Dark theme"),
                tr_key!("Colors for the interface and terminals when macOS uses dark appearance.")
                => Picker(PickerKind::Theme(true), |s| &s.settings.appearance.dark_theme);
        }
        tr_key!("Interface") => {
            "interface-size", tr_key!("Size"),
                tr_key!("Controls the scale of the app interface.")
                => segments!(|s| s.settings.appearance.interface_size, InterfaceSize,
                    Regular => ("regular", tr_key!("Default")),
                    Large => ("large", tr_key!("Large")),
                    ExtraLarge => ("extra_large", tr_key!("Extra Large")),
                    Huge => ("huge", tr_key!("Huge")); Some(tr_key!("Interface size")));
            "sidebar-view", tr_key!("Sidebar view"),
                tr_key!("List your projects, or your open tabs grouped by project.")
                => segments!(|s| s.settings.appearance.sidebar_view, SidebarView,
                    Projects => ("projects", tr_key!("Projects")),
                    Tabs => ("tabs", tr_key!("Tabs")); None);
            "sidebar", tr_key!("Expand sidebar"),
                tr_key!("Show project names alongside their icons in the workspace sidebar.")
                => Toggle(|s| s.settings.appearance.sidebar_expanded, Change::Sidebar);
            "status-bar", tr_key!("Show status bar"),
                tr_key!("Show connection and terminal information at the bottom of the workspace.")
                => Toggle(|s| s.settings.appearance.status_bar_visible, Change::StatusBar);
            "rail", tr_key!("Show rail"),
                tr_key!("Keep extension icons that ask for the rail in a column on the right, opened from the top bar. Off puts them in the top bar.")
                => Toggle(|s| s.settings.appearance.rail_enabled, Change::Rail);
            "pane-headers", tr_key!("Show pane headers"),
                tr_key!("Show each pane's icon, title and actions above it, in the color of what it shows.")
                => Toggle(|s| s.settings.appearance.pane_headers, Change::PaneHeaders);
            "open-in-app-button", tr_key!("Show Open in App button"),
                tr_key!("Show the top bar button that opens the project in a file manager or an editor. Its shortcut works either way.")
                => Toggle(|s| s.settings.appearance.open_in_app_button, Change::OpenInAppButton);
            "tab-view-top-bar", tr_key!("Show top bar"),
                tr_key!("Show the project's name and the top bar's buttons above your tabs when the sidebar lists tabs. Projects with tab groups always show it.")
                => Toggle(|s| s.settings.appearance.tab_view_top_bar, Change::TabViewTopBar), if |s| cfg!(target_os = "macos") && s.tab_view;
            "top-bar-buttons", tr_key!("Show top bar buttons"),
                tr_key!("Show the back and forward arrows and the built-in buttons at the top of the window. Their shortcuts and the command palette work either way.")
                => Toggle(|s| s.settings.appearance.top_bar_buttons_visible, Change::TopBarButtons);
            "menu-bar", tr_key!("Show menu bar item"),
                tr_key!("Show Muxy in the macOS menu bar with local server status, controls, and versions.")
                => Toggle(|s| s.settings.appearance.menu_bar_visible, Change::MenuBar), if |_| cfg!(target_os = "macos");
            "sidebar-collapsed-style", tr_key!("Collapsed sidebar style"),
                tr_key!("Show project icons or hide the sidebar when it is collapsed.")
                => segments!(|s| s.settings.appearance.sidebar_collapsed_style, SidebarCollapsedStyle,
                    Icons => ("icons", tr_key!("Icons")),
                    Hidden => ("hidden", tr_key!("Hidden")); None), if |s| !s.tab_view;
            "extension-sidebar", tr_key!("Active sidebar"),
                tr_key!("Show an enabled extension's sidebar in place of the built-in one.")
                => DescribedPicker(PickerKind::ExtensionSidebar, appearance::sidebar);
            "sidebar-auto-hide", tr_key!("Auto-hide sidebar"),
                tr_key!("Hide the sidebar until the pointer nears the window's left edge, then slide it in as a floating panel over your tabs. It keeps its expanded or icon look. Toggle Sidebar shows or hides it without turning this off.")
                => Toggle(|s| s.settings.appearance.sidebar_auto_hide, Change::SidebarAutoHide);
            "tips", tr_key!("Show tips"),
                tr_key!("Show a Muxy tip from time to time in the bottom-right corner of the window.")
                => Toggle(|s| s.settings.appearance.tips_visible, Change::Tips);
            "sidebar-footer", tr_key!("Show sidebar footer"),
                tr_key!("Show the view menu, the filter and the Extensions, Remote Servers and Settings buttons at the bottom of the sidebar. When off, use their shortcuts and the command palette.")
                => Toggle(|s| s.settings.appearance.sidebar_footer_visible, Change::SidebarFooter);
            WorktreeToggle::AutoExpand.id(), tr_key!("Expand worktrees when switching projects"),
                tr_key!("Reveal worktrees when selecting a project.")
                => Toggle(|s| s.settings.appearance.auto_expand_worktrees,
                    |v| Change::Worktrees(WorktreeToggle::AutoExpand, v));
            WorktreeToggle::Unread.id(), tr_key!("Show unread worktree indicators"),
                tr_key!("Show unread completion counts beside worktrees.")
                => Toggle(|s| s.settings.appearance.worktree_show_unread,
                    |v| Change::Worktrees(WorktreeToggle::Unread, v));
            WorktreeToggle::RecentOrder.id(), tr_key!("Order the worktree switcher by recent use"),
                tr_key!("List the current worktree first, then the most recently used. Off, the project comes first, then its worktrees.")
                => Toggle(|s| s.settings.appearance.worktree_recent_order,
                    |v| Change::Worktrees(WorktreeToggle::RecentOrder, v));
        }
        tr_key!("Agents Panel") => {
            "agents-panel", tr_key!("Show agents panel"),
                tr_key!("Show the agents panel, or its button when the sidebar is collapsed.")
                => Toggle(|s| s.agents_panel, Change::AgentsPanel);
            "agents-panel-grouping", tr_key!("Agents panel rows"),
                tr_key!("List each agent and open its pane, or each project and worktree running agents and open it.")
                => segments!(|s| s.settings.appearance.agents_panel_grouping, AgentsPanelGrouping,
                    Agents => ("agents", tr_key!("Agents")),
                    Worktrees => ("worktrees", tr_key!("Worktrees")); None);
            "agents-panel-icon", tr_key!("Agents panel icon"),
                tr_key!("Show each agent's icon, or the icon of the project it runs in.")
                => segments!(|s| s.settings.appearance.agents_panel_icon, AgentsPanelIcon,
                    Agent => ("agent", tr_key!("Agent")),
                    Project => ("project", tr_key!("Project")); None);
            "agents-panel-density", tr_key!("Agents panel density"),
                tr_key!("Show each agent on two lines with its agent and status, or fit more on one line each.")
                => segments!(|s| s.settings.appearance.agents_panel_density, AgentsPanelDensity,
                    Normal => ("normal", tr_key!("Normal")),
                    Compact => ("compact", tr_key!("Compact")); None);
            AgentsPanelToggle::Grouped.id(), tr_key!("Group by project"),
                tr_key!("List agents under a heading naming their project.")
                => Toggle(|s| s.settings.appearance.agents_panel_grouped,
                    |v| Change::AgentsPanelOption(AgentsPanelToggle::Grouped, v)),
                if |s| s.settings.appearance.agents_panel_grouping == AgentsPanelGrouping::Agents;
            AgentsPanelToggle::ProjectColors.id(), tr_key!("Show project colors"),
                tr_key!("Mark each agent with the color of the project it runs in.")
                => Toggle(|s| s.settings.appearance.agents_panel_project_colors,
                    |v| Change::AgentsPanelOption(AgentsPanelToggle::ProjectColors, v)),
                if |s| s.settings.appearance.agents_panel_colors_apply();
            AgentsPanelToggle::IdleTime.id(), tr_key!("Show idle time"),
                tr_key!("Show how long ago each completed or idle agent finished working.")
                => Toggle(|s| s.settings.appearance.agents_panel_idle_time,
                    |v| Change::AgentsPanelOption(AgentsPanelToggle::IdleTime, v));
        }
    }
    Terminal {
        tr_key!("Font") => {
            "font-family", tr_key!("Font family"),
                tr_key!("The typeface used to render text in every terminal pane.")
                => Picker(PickerKind::Font(FontSlot::Regular), |s|
                    s.terminal.font_families.first().map_or("Menlo", String::as_str));
            "font-fallbacks", tr_key!("Fallback fonts"),
                tr_key!("Fonts used, in order, for characters the main font lacks.")
                => List(terminal_lists::fallbacks);
            "font-size", tr_key!("Font size (points)"),
                tr_key!("Default terminal text size. Individual panes can still be zoomed independently.")
                => Scale(|s| s.terminal.font_size, (6.0, 48.0), 0.5, "", Commit::Terminal);
            "adjust-cell-height", tr_key!("Line spacing"),
                tr_key!("Add space between terminal lines using pixels or a percentage, such as 10%%.")
                => Adjustment(|t| t.cell_height);
            "adjust-cell-width", tr_key!("Character spacing"),
                tr_key!("Adjust character spacing by pixels or a percentage, such as 10%%.")
                => Adjustment(|t| t.font.cell_width);
            "font-family-bold", tr_key!("Bold font"),
                tr_key!("Font for bold text. Default uses the main font's bold style.")
                => StyleFont(FontSlot::Bold);
            "font-family-italic", tr_key!("Italic font"),
                tr_key!("Font for italic text. Default uses the main font's italic style.")
                => StyleFont(FontSlot::Italic);
            "font-family-bold-italic", tr_key!("Bold italic font"),
                tr_key!("Font for bold italic text. Default uses the main font's bold italic style.")
                => StyleFont(FontSlot::BoldItalic);
            "font-feature", tr_key!("Font features"),
                tr_key!("OpenType features separated by commas, such as ss01 or zero. Put a minus before one to turn it off, such as -calt.")
                => Text(|s| s.terminal.font.feature_list());
            "font-ligatures", tr_key!("Font ligatures"),
                tr_key!("Combine programming symbols when the selected font supports ligatures.")
                => TerminalToggle(|s| s.terminal.ligatures_enabled());
            "font-codepoint-map", tr_key!("Codepoint fonts"),
                tr_key!("Use a specific font for a Unicode range, such as U+E000-U+F8FF for icons.")
                => List(terminal_lists::codepoint_maps);
            "font-thicken", tr_key!("Thicken font"),
                tr_key!("Draw terminal text with a heavier stroke.")
                => TerminalToggle(|s| s.terminal.font.thicken);
            "font-thicken-strength", tr_key!("Thicken strength"),
                tr_key!("How much heavier text is drawn when Thicken font is on.")
                => Scale(|s| f32::from(s.terminal.font.thicken_strength), (0.0, 255.0), 1.0, "", Commit::Terminal);
            "bold-is-bright", tr_key!("Bright colors for bold text"),
                tr_key!("Use bright ANSI colors for bold text in the first eight palette colors.")
                => TerminalToggle(|s| s.terminal.options.bold_is_bright);
        }
        tr_key!("Background") => {
            "background-transparency", tr_key!("Terminal transparency"),
                tr_key!("Let the desktop show through the terminal background.")
                => Scale(|s| (1.0 - s.terminal.options.background_opacity.unwrap_or(1.0)) * 100.0,
                    (0.0, 100.0), 1.0, "%", Commit::Terminal);
            "background-vibrancy", tr_key!("Background vibrancy"),
                tr_key!("Reveal the native macOS material by reducing the solid background tint.")
                => Scale(|s| f32::from(s.terminal.options.background_vibrancy), (0.0, 100.0), 1.0, "%", Commit::Terminal);
            "background-opacity-cells", tr_key!("Apply opacity to colored cells"),
                tr_key!("Also make backgrounds drawn by terminal programs translucent.")
                => TerminalToggle(|s| s.terminal.options.background_opacity_cells);
            "window-padding-x", tr_key!("Horizontal padding (points)"),
                tr_key!("Adjust the space to the left and right of terminal text.")
                => Custom(|pane, _, _, cx| terminal::padding(pane, true, cx));
            "window-padding-y", tr_key!("Vertical padding (points)"),
                tr_key!("Adjust the space above and below terminal text.")
                => Custom(|pane, _, _, cx| terminal::padding(pane, false, cx));
            "window-padding-balance", tr_key!("Balance padding"),
                tr_key!("Distribute unused cell space equally around the terminal grid.")
                => TerminalToggle(|s| s.terminal.options.padding_balance);
            "window-padding-color", tr_key!("Padding color"),
                tr_key!("Fill padding with the background color, or extend the color of the nearest cells.")
                => TerminalChoice(|t| match t.options.padding_color {
                    PaddingColor::Background => "background",
                    PaddingColor::Extend => "extend",
                    PaddingColor::ExtendAlways => "extend-always",
                }.into(), &[
                    ("background", tr_key!("Background")),
                    ("extend", tr_key!("Extend")),
                    ("extend-always", tr_key!("Extend always")),
                ]);
        }
        tr_key!("Colors") => {
            "background", tr_key!("Background color"),
                tr_key!("Replaces the theme's terminal background, such as #1e1e2e. Leave empty to use the theme.")
                => Color(|t| t.options.background.map(TerminalColor::Rgb));
            "foreground", tr_key!("Text color"),
                tr_key!("Replaces the theme's terminal text color. Leave empty to use the theme.")
                => Color(|t| t.options.foreground.map(TerminalColor::Rgb));
            "cursor-color", tr_key!("Cursor color"),
                tr_key!("A color, cell-foreground, or cell-background. Leave empty to use the theme.")
                => Color(|t| t.options.cursor_color);
            "cursor-text", tr_key!("Cursor text color"),
                tr_key!("Color of the character under a block cursor. Leave empty to use the theme.")
                => Color(|t| t.options.cursor_text);
            "selection-foreground", tr_key!("Selection text color"),
                tr_key!("A color, cell-foreground, or cell-background. Leave empty to use the theme.")
                => Color(|t| t.options.selection_foreground);
            "selection-background", tr_key!("Selection color"),
                tr_key!("A color, cell-foreground, or cell-background. Leave empty to use the theme.")
                => Color(|t| t.options.selection_background);
            "palette", tr_key!("ANSI colors"),
                tr_key!("Replaces the 16 ANSI colors. Leave a color empty to use the theme.")
                => Stacked(terminal::palette_control);
            "minimum-contrast", tr_key!("Minimum contrast"),
                tr_key!("Brighten or darken text that is too close to its background, keeping its hue. 1 turns it off; 4.5 suits body text.")
                => Scale(|s| s.terminal.options.minimum_contrast, (1.0, 21.0), 0.5, ":1", Commit::Terminal);
        }
        tr_key!("Cursor") => {
            "cursor-style", tr_key!("Cursor shape"),
                tr_key!("Choose the initial cursor shape. Terminal programs can change it.")
                => TerminalChoice(|t| match t.options.cursor_style {
                    None => "",
                    Some(CursorShape::Bar) => "bar",
                    Some(CursorShape::Underline) => "underline",
                    Some(CursorShape::Hollow) => "block_hollow",
                    Some(_) => "block",
                }.into(), &[
                    ("", tr_key!("Default")), ("block", tr_key!("Block")),
                    ("bar", tr_key!("Bar")), ("underline", tr_key!("Underline")),
                    ("block_hollow", tr_key!("Outline")),
                ]);
            "cursor-style-blink", tr_key!("Cursor blinking"),
                tr_key!("Choose the initial blink behavior. Terminal programs can change it.")
                => TerminalChoice(|t| t.options.cursor_blink.map_or_default(|v| v.to_string()),
                    &[("", tr_key!("Default")), ("true", tr_key!("On")), ("false", tr_key!("Off"))]);
            "adjust-cursor-thickness", tr_key!("Cursor thickness"),
                tr_key!("Thicken bar, underline, and outlined cursors. Use 1 for one extra physical pixel, or 100%% to double thickness.")
                => Adjustment(|t| t.options.cursor_thickness);
            "cursor-opacity", tr_key!("Cursor opacity"),
                tr_key!("How opaque the cursor is.")
                => Scale(|s| s.terminal.options.cursor_opacity * 100.0, (0.0, 100.0), 1.0, "%", Commit::Terminal);
        }
        tr_key!("Selection") => {
            "copy-on-select", tr_key!("Copy on select"),
                tr_key!("Copy selected terminal text to the clipboard as soon as you finish selecting.")
                => TerminalToggle(|s| s.terminal.options.copy_on_select.unwrap_or(s.settings.clipboard.copy_on_select));
            "selection-word-chars", tr_key!("Word selection characters"),
                tr_key!("Extra characters kept with letters and numbers when double-clicking terminal text. Leave empty to select only letters and numbers. Whitespace always separates words.")
                => Text(|s| s.terminal.options.selection_word_chars.clone());
            "selection-clear-on-typing", tr_key!("Clear selection when typing"),
                tr_key!("Remove the selected range when sending text to the terminal.")
                => TerminalToggle(|s| s.terminal.options.selection_clear_on_typing);
            "selection-clear-on-copy", tr_key!("Clear selection after copying"),
                tr_key!("Remove the selected range after copying its text.")
                => TerminalToggle(|s| s.terminal.options.selection_clear_on_copy);
        }
        tr_key!("Scrolling") => {
            "scroll-precision", tr_key!("Trackpad scroll speed"),
                tr_key!("Adjust smooth scrolling speed.")
                => Scale(|s| s.terminal.options.scroll_precision, (0.01, 10.0), 0.01, "", Commit::Terminal);
            "scroll-discrete", tr_key!("Mouse wheel scroll speed"),
                tr_key!("Adjust mouse wheel scrolling speed.")
                => Scale(|s| s.terminal.options.scroll_discrete, (0.01, 10.0), 0.01, "", Commit::Terminal);
            "scroll-on-keystroke", tr_key!("Scroll to bottom when typing"),
                tr_key!("Return to live output when sending a keystroke.")
                => TerminalToggle(|s| s.terminal.options.scroll_on_keystroke);
            "scroll-on-output", tr_key!("Scroll to bottom on output"),
                tr_key!("Return to live output whenever the terminal receives new text.")
                => TerminalToggle(|s| s.terminal.options.scroll_on_output);
            "output-scroll-animation", tr_key!("Smooth output scrolling"),
                tr_key!("Slide new output into view instead of jumping.")
                => TerminalToggle(|s| s.terminal.options.output_scroll_animation);
        }
        tr_key!("Input") => {
            "swipe-switch-tabs", tr_key!("Swipe to go back and forward"),
                tr_key!("Swipe right or left with two fingers over the terminal to go back or forward.")
                => TerminalToggle(|s| s.terminal.options.swipe_switches_tabs);
            "mouse-reporting", tr_key!("Allow programs to use the mouse"),
                tr_key!("Send mouse events to terminal programs that request them. Hold Shift to select text instead.")
                => TerminalToggle(|s| s.terminal.options.mouse_reporting);
            "macos-option-as-alt", tr_key!("Option as Alt"),
                tr_key!("Use both Option keys, neither, or just one as the terminal Alt modifier.")
                => TerminalChoice(|t| t.macos_option_as_alt.to_string(), &[
                    ("true", tr_key!("Both")), ("false", tr_key!("Neither")),
                    ("left", tr_key!("Left")), ("right", tr_key!("Right")),
                ]);
            "directory", tr_key!("Keep working directory"),
                tr_key!("Start new tabs and splits in the focused pane's working directory instead of the project folder.")
                => Toggle(|s| s.settings.panes.new_pane_directory == NewPaneDirectory::Current,
                    |current| Change::Directory(if current { NewPaneDirectory::Current } else { NewPaneDirectory::Project }));
        }
        tr_key!("Insert Path") => {
            "insert-path-recents", tr_key!("Show recently used paths"),
                tr_key!("Insert Path lists the paths you chose most recently first, shared by every terminal on a server.")
                => Toggle(|s| s.settings.panes.insert_path_recents, Change::InsertPathRecents);
        }
        tr_key!("Key bindings") => {
            "terminal-keybindings", tr_key!("Key bindings"),
                tr_key!("Keys the terminal handles while it is focused. They take precedence over app shortcuts.")
                => List(terminal_lists::bindings);
            "keybind-clear-defaults", tr_key!("Disable built-in bindings"),
                tr_key!("Turn off Muxy's built-in terminal keys, such as Command-K to clear the screen, and keep only yours.")
                => TerminalToggle(|s| s.terminal.keybindings.clear_defaults);
        }
        tr_key!("Migration") => {
            "terminal-import-notes", tr_key!("Imported settings"),
                tr_key!("Notes about imported terminal settings. Your original configuration is preserved.")
                => Stacked(terminal::import_notes), if |s| !s.terminal.diagnostics.is_empty();
        }
        tr_key!("Reset") => {
            "terminal-reset", tr_key!("Reset terminal settings"),
                tr_key!("Return every setting on this page, including key bindings, to its default.")
                => Custom(|pane, _, _, cx| terminal::reset(pane, cx));
        }
    }
}

pub(crate) fn terminal_field(id: &str) -> bool {
    id.starts_with("palette-")
        || inputs().any(|(field, _)| {
            field.setting.category == Category::Terminal && field.setting.id == id
        })
}

pub(super) fn inputs() -> impl Iterator<Item = (&'static Field, bool)> {
    FIELDS.iter().filter_map(|field| match field.control {
        Prompt(_) => Some((field, true)),
        Text(_) | Number(..) | Color(_) => Some((field, false)),
        _ => None,
    })
}

pub(crate) fn prompt_setting(change: &Change) -> Option<(Key, Key)> {
    let Change::Field(id, _) = *change else {
        return None;
    };
    match *control(id)? {
        Prompt(action) => Some((action.map_or(id, Action::key), default_prompt(action))),
        Text(_) if id == crate::prompt::PROMPT_MODEL => Some((id, "")),
        _ => None,
    }
}

fn default_prompt(action: Option<Action>) -> &'static str {
    action.map_or(crate::prompt::DEFAULT_INSTRUCTIONS, Action::default_prompt)
}

pub(super) fn terminal_pickers() -> impl Iterator<Item = PickerKind> {
    FIELDS
        .iter()
        .filter_map(|field| match field.control {
            TerminalChoice(..) | Adjustment(_) => Some(PickerKind::Terminal(field.setting.id)),
            _ => None,
        })
        .chain([PickerKind::Terminal(terminal_lists::BINDING_ACTION)])
}

pub(super) fn adjustment(terminal: &TerminalSettings, id: &str) -> Option<CellHeight> {
    match control(id)? {
        Adjustment(read) => Some(read(terminal)),
        _ => None,
    }
}

fn control(id: &str) -> Option<&'static Control> {
    FIELDS
        .iter()
        .find(|field| field.setting.id == id)
        .map(|field| &field.control)
}

fn scale(
    pane: &SettingsView,
    slider: Slider,
    label: &str,
    value: f32,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let control = pane.slider(slider, label, value, cx);
    if slider.commit == Commit::Quick {
        quick_terminal::resettable(pane, slider.id, label, control, cx)
    } else {
        control
    }
}

pub(super) fn choice_label(choices: Choices, selected: &str) -> Option<SharedString> {
    choices
        .iter()
        .find(|(key, _)| *key == selected)
        .map(|(_, label)| translate(label))
}

pub(super) fn choices(pane: &SettingsView, id: &str) -> (String, Choices) {
    let terminal = &pane.snapshot.terminal;
    match control(id) {
        Some(TerminalChoice(read, items)) => (read(terminal), *items),
        Some(Adjustment(read)) => (terminal::unit(read(terminal)).0.into(), terminal::UNITS),
        _ => terminal_lists::action_choices(pane),
    }
}

pub(super) struct MatchedField {
    pub(super) setting: &'static Setting,
    control: &'static Control,
    enabled: fn(&Snapshot) -> bool,
    starts_section: bool,
}

pub(super) fn matching(
    pane: &SettingsView,
    category: Category,
) -> impl Iterator<Item = MatchedField> {
    let mut previous = None;
    FIELDS.iter().filter_map(move |field| {
        let setting = &field.setting;
        if setting.category != category
            || !(field.visible)(&pane.snapshot)
            || !pane.matches_setting(category, setting.label, Some(setting))
        {
            return None;
        }
        Some(MatchedField {
            setting,
            control: &field.control,
            enabled: field.enabled,
            starts_section: previous.replace(setting.section) != Some(setting.section),
        })
    })
}

impl Field {
    pub(super) fn value(&self, snapshot: &Snapshot) -> String {
        match self.control {
            Prompt(action) => {
                let key = action.map_or(self.setting.id, Action::key);
                snapshot
                    .settings
                    .ai
                    .prompts
                    .get(key)
                    .filter(|prompt| !prompt.trim().is_empty())
                    .cloned()
                    .unwrap_or_else(|| default_prompt(action).into())
            }
            Text(read) => read(snapshot),
            Number(read, ..) if (self.visible)(snapshot) => read(snapshot).to_string(),
            Color(read) => read(&snapshot.terminal).map_or_else(String::new, terminal::color_text),
            _ => String::new(),
        }
    }
}

impl MatchedField {
    #[cfg(test)]
    pub(super) fn control_ids(self) -> impl Iterator<Item = String> {
        let id = self.setting.id;
        let slider = matches!(self.control, Number(..) | Scale(..) | Adjustment(_))
            .then(|| format!("settings-slider-{id}"));
        let picker = match *self.control {
            Picker(kind, _) | DescribedPicker(kind, _) => Some(kind.id()),
            TerminalChoice(..) | Adjustment(_) => Some(id),
            StyleFont(slot) => Some(slot.id()),
            _ => None,
        };
        slider
            .into_iter()
            .chain(picker.map(|id| format!("settings-picker-{id}")))
    }

    fn frame(&self, pane: &SettingsView, body: Stack) -> AnyElement {
        pane.framed_row(
            self.setting.id,
            self.starts_section.then_some(self.setting),
            body,
        )
    }

    pub(super) fn control_row(
        &self,
        pane: &SettingsView,
        label: &str,
        description: Option<SharedString>,
        control: AnyElement,
        stacked: bool,
    ) -> AnyElement {
        let description = description.unwrap_or_else(|| translate(self.setting.description));
        let enabled = (self.enabled)(&pane.snapshot);
        let control = disabled_unless(enabled, pane, self.setting.id, control);
        self.frame(
            pane,
            Form::new(&pane.layout_style()).row(label, Some(&description), control, stacked),
        )
    }

    pub(super) fn row(&self, pane: &SettingsView, cx: &mut Context<SettingsView>) -> AnyElement {
        let id = self.setting.id;
        let label = &translate(self.setting.label);
        let snapshot = &pane.snapshot;
        let mut description = None;
        let stacked =
            pane.compact || matches!(self.control, Prompt(_) | Stacked(_) | ActionGroup(_));
        let control = match *self.control {
            Toggle(read, write) => {
                let (value, enabled) = (read(snapshot), (self.enabled)(snapshot));
                pane.toggle(id, label, value, write(!value), enabled, cx)
            }
            TerminalToggle(read) => {
                let value = read(snapshot);
                let change = Change::Terminal(id, (!value).to_string());
                pane.toggle(id, label, value, change, true, cx)
            }
            Segments {
                name,
                selected,
                choices,
                write,
            } => {
                let choices: Vec<_> = choices
                    .iter()
                    .map(|&(key, label)| Choice::new(key, translate(label)))
                    .collect();
                controls::segmented(
                    &pane.layout_style(),
                    controls::ControlSize::Medium,
                    id,
                    name.map(translate).as_deref().unwrap_or(label),
                    &choices,
                    selected(snapshot),
                    cx.listener(move |_, value: &SharedString, _, cx| {
                        if let Some(change) = write(value) {
                            cx.emit(SettingsEvent::Change(change));
                        }
                    }),
                )
                .max_height(pane.metrics.control_medium())
                .into_any_element()
            }
            Picker(kind, read) => pane.picker(kind, label, read(snapshot), cx),
            Prompt(action) => ai::prompt(pane, id, label, default_prompt(action), cx),
            Text(_) => pane.field(id),
            Number(read, range, step) => pane.slider_field(
                Slider::new(id, range, step, "", Commit::Field),
                label,
                read(snapshot),
                cx,
            ),
            Scale(read, range, step, suffix, commit) => {
                let slider = Slider::new(id, range, step, suffix, commit);
                scale(pane, slider, label, read(snapshot), cx)
            }
            TerminalChoice(read, choices) => {
                let value = choice_label(choices, &read(&snapshot.terminal)).unwrap_or_default();
                pane.picker(PickerKind::Terminal(id), label, &value, cx)
            }
            Adjustment(read) => {
                terminal::adjustment_slider(pane, id, label, read(&snapshot.terminal), cx)
            }
            Color(read) => terminal::color_control(pane, id, label, read(&snapshot.terminal), cx),
            StyleFont(slot) => terminal::style_font(pane, slot, label, cx),
            List(list) => {
                let (action, items) = list(pane, label, cx);
                return self.frame(
                    pane,
                    Form::new(&pane.layout_style()).list_row(
                        label,
                        Some(&translate(self.setting.description)),
                        action,
                        items,
                        pane.compact,
                    ),
                );
            }
            Stacked(render) => render(pane, cx),
            Custom(render) | ActionGroup(render) => render(pane, id, label, cx),
            FileRules | Registrations => {
                return self.frame(
                    pane,
                    files::body(
                        pane,
                        label,
                        Some(&translate(self.setting.description)),
                        matches!(self.control, FileRules),
                        cx,
                    ),
                );
            }
            DescribedPicker(kind, read) => {
                let (value, note) = read(snapshot);
                description = note;
                pane.picker(kind, label, &value, cx)
            }
        };
        self.control_row(pane, label, description, control, stacked)
    }
}

fn disabled_unless(
    enabled: bool,
    pane: &SettingsView,
    id: &str,
    control: AnyElement,
) -> AnyElement {
    if enabled {
        return control;
    }
    let style = pane.layout_style();
    Stack::block(&style)
        .id(SharedString::from(format!("settings-inactive-{id}")))
        .relative()
        .disabled(true)
        .opacity(controls::DISABLED)
        .child(control)
        .child(
            Stack::block(&style)
                .absolute()
                .left(Length::ZERO)
                .top(Length::ZERO)
                .right(Length::ZERO)
                .bottom(Length::ZERO)
                .block_mouse_except_scroll(),
        )
        .into_any_element()
}
