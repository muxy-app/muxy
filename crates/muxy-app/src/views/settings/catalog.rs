use muxy_core::tr_key;

use super::Category;

pub(super) struct Setting {
    pub(super) id: &'static str,
    pub(super) label: &'static str,
    pub(super) description: &'static str,
    pub(super) category: Category,
    pub(super) section: &'static str,
}

pub(super) const SETTINGS: &[Setting] = &[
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
        id: "close-behavior",
        label: tr_key!("When closing tabs or panes"),
        description: tr_key!(
            "Close sessions unused by other panes, or detach to keep them running and reopen them from Existing Terminals."
        ),
        category: Category::General,
        section: tr_key!("Closing terminals"),
    },
    Setting {
        id: "confirm-process",
        label: tr_key!("Confirm before closing a running process"),
        description: tr_key!(
            "Ask before ending a running command. Detaching never requires confirmation."
        ),
        category: Category::General,
        section: tr_key!("Closing terminals"),
    },
    Setting {
        id: "remove-on-last-tab",
        label: tr_key!("Remove projects with no open tabs"),
        description: tr_key!(
            "Ask to remove already-empty projects when turned on, then remove projects when their last tab closes or moves away. Applies to every app and discards saved terminal output, not files."
        ),
        category: Category::General,
        section: tr_key!("Closing terminals"),
    },
    Setting {
        id: "confirm-empty-project-removal",
        label: tr_key!("Confirm before removing empty projects"),
        description: tr_key!(
            "Ask before each automatic project removal, instead of removing empty projects immediately."
        ),
        category: Category::General,
        section: tr_key!("Closing terminals"),
    },
    Setting {
        id: "always-ask-files",
        label: tr_key!("Always show the file opener"),
        description: tr_key!(
            "Show a chooser for supported files, even with one matching extension or a saved default."
        ),
        category: Category::General,
        section: tr_key!("Files"),
    },
    Setting {
        id: "file-rules",
        label: tr_key!("File type rules"),
        description: tr_key!(
            "The first matching available rule wins. Choose a default, Always ask, or the file manager. Assign custom types to an extension here. Remove a rule to restore automatic matching."
        ),
        category: Category::General,
        section: tr_key!("Files"),
    },
    Setting {
        id: "file-registrations",
        label: tr_key!("Registered file types"),
        description: tr_key!(
            "Patterns declared by enabled extensions. The project app in the topbar only opens the project when clicked."
        ),
        category: Category::General,
        section: tr_key!("Files"),
    },
    Setting {
        id: "width",
        label: tr_key!("Default window width"),
        description: tr_key!(
            "Width in pixels for a new workspace window when no saved bounds exist."
        ),
        category: Category::General,
        section: tr_key!("Window size"),
    },
    Setting {
        id: "height",
        label: tr_key!("Default window height"),
        description: tr_key!(
            "Height in pixels for a new workspace window when no saved bounds exist."
        ),
        category: Category::General,
        section: tr_key!("Window size"),
    },
    Setting {
        id: "worktree-template",
        label: tr_key!("Default worktree path template"),
        description: tr_key!(
            "For example ../{base-dir}.{branch}. Must include {branch}; also supports {project-name}. Relative paths start in the project folder. Overrides the default folder."
        ),
        category: Category::General,
        section: tr_key!("Worktrees"),
    },
    Setting {
        id: "worktree-folder",
        label: tr_key!("Default worktree folder"),
        description: tr_key!(
            "Worktrees go in <folder>/<project>/<name>. Leave both location settings empty to use ~/.muxy/worktrees."
        ),
        category: Category::General,
        section: tr_key!("Worktrees"),
    },
    Setting {
        id: "app-language",
        label: tr_key!("App language"),
        description: tr_key!(
            "English is built in. Additional languages can be provided by enabled extensions."
        ),
        category: Category::Appearance,
        section: tr_key!("Language"),
    },
    Setting {
        id: "more-languages",
        label: tr_key!("More languages"),
        description: tr_key!("Find and install language packs in Extensions."),
        category: Category::Appearance,
        section: tr_key!("Language"),
    },
    Setting {
        id: "light-theme",
        label: tr_key!("Light theme"),
        description: tr_key!(
            "Colors for the interface and terminals when macOS uses light appearance."
        ),
        category: Category::Appearance,
        section: tr_key!("Themes"),
    },
    Setting {
        id: "dark-theme",
        label: tr_key!("Dark theme"),
        description: tr_key!(
            "Colors for the interface and terminals when macOS uses dark appearance."
        ),
        category: Category::Appearance,
        section: tr_key!("Themes"),
    },
    Setting {
        id: "interface-size",
        label: tr_key!("Size"),
        description: tr_key!("Controls the scale of the app interface."),
        category: Category::Appearance,
        section: tr_key!("Interface"),
    },
    Setting {
        id: "sidebar",
        label: tr_key!("Expand sidebar"),
        description: tr_key!("Show project names alongside their icons in the workspace sidebar."),
        category: Category::Appearance,
        section: tr_key!("Interface"),
    },
    Setting {
        id: "status-bar",
        label: tr_key!("Show status bar"),
        description: tr_key!(
            "Show connection and terminal information at the bottom of the workspace."
        ),
        category: Category::Appearance,
        section: tr_key!("Interface"),
    },
    Setting {
        id: "rail",
        label: tr_key!("Show rail"),
        description: tr_key!(
            "Keep extension icons that ask for the rail in a column on the right, opened from the top bar. Off puts them in the top bar."
        ),
        category: Category::Appearance,
        section: tr_key!("Interface"),
    },
    Setting {
        id: "pane-headers",
        label: tr_key!("Show pane headers"),
        description: tr_key!(
            "Show each pane's icon, title and actions above it, in the color of what it shows."
        ),
        category: Category::Appearance,
        section: tr_key!("Interface"),
    },
    Setting {
        id: "open-in-app-button",
        label: tr_key!("Show Open in App button"),
        description: tr_key!(
            "Show the top bar button that opens the project in a file manager or an editor. Its shortcut works either way."
        ),
        category: Category::Appearance,
        section: tr_key!("Interface"),
    },
    Setting {
        id: "top-bar-buttons",
        label: tr_key!("Show top bar buttons"),
        description: tr_key!(
            "Show the back and forward arrows and the built-in buttons at the top of the window. Their shortcuts and the command palette work either way."
        ),
        category: Category::Appearance,
        section: tr_key!("Interface"),
    },
    Setting {
        id: "sidebar-layout",
        label: tr_key!("Sidebar layout"),
        description: tr_key!(
            "List projects with their worktrees (Project Focused), or projects with their tabs (Tab Focused)."
        ),
        category: Category::Appearance,
        section: tr_key!("Interface"),
    },
    Setting {
        id: "sidebar-collapsed-style",
        label: tr_key!("Collapsed sidebar style"),
        description: tr_key!(
            "Show project icons or hide the sidebar in Project Focused. Tab Focused always hides it when collapsed."
        ),
        category: Category::Appearance,
        section: tr_key!("Interface"),
    },
    Setting {
        id: "extension-sidebar",
        label: tr_key!("Active sidebar"),
        description: tr_key!("Show an enabled extension's sidebar in place of the built-in one."),
        category: Category::Appearance,
        section: tr_key!("Interface"),
    },
    Setting {
        id: "sidebar-auto-hide",
        label: tr_key!("Auto-hide sidebar"),
        description: tr_key!(
            "Hide the sidebar until the pointer nears the window's left edge, then slide it in as a floating panel over your tabs. It keeps its expanded or icon look. Toggle Sidebar shows or hides it without turning this off."
        ),
        category: Category::Appearance,
        section: tr_key!("Interface"),
    },
    Setting {
        id: "tips",
        label: tr_key!("Show tips"),
        description: tr_key!(
            "Show a Muxy tip from time to time in the bottom-right corner of the window."
        ),
        category: Category::Appearance,
        section: tr_key!("Interface"),
    },
    Setting {
        id: "remember-projects-without-tabs",
        label: tr_key!("Remember shown projects without tabs"),
        description: tr_key!("Keep projects without tabs shown after a restart in Tab Focused."),
        category: Category::Appearance,
        section: tr_key!("Interface"),
    },
    Setting {
        id: "sidebar-servers",
        label: tr_key!("Show other servers in the sidebar"),
        description: tr_key!(
            "List other computers' servers and their projects under this computer's. When off, the sidebar shows only this computer's projects; the Servers button still manages the others."
        ),
        category: Category::Appearance,
        section: tr_key!("Interface"),
    },
    Setting {
        id: "sidebar-header",
        label: tr_key!("Show sidebar header"),
        description: tr_key!(
            "Show the workspace filter, project sort and layout menus at the top of the expanded sidebar. When off, switch workspaces from the command palette."
        ),
        category: Category::Appearance,
        section: tr_key!("Interface"),
    },
    Setting {
        id: "sidebar-footer",
        label: tr_key!("Show sidebar footer"),
        description: tr_key!(
            "Show the Extensions, Remote Servers and Settings buttons at the bottom of the sidebar. When off, open Settings with its shortcut and extensions from the command palette."
        ),
        category: Category::Appearance,
        section: tr_key!("Interface"),
    },
    Setting {
        id: "auto-expand-worktrees",
        label: tr_key!("Expand worktrees when switching projects"),
        description: tr_key!("Reveal worktrees when selecting a project in Project Focused."),
        category: Category::Appearance,
        section: tr_key!("Interface"),
    },
    Setting {
        id: "worktree-unread",
        label: tr_key!("Show unread worktree indicators"),
        description: tr_key!("Show unread completion counts beside worktrees."),
        category: Category::Appearance,
        section: tr_key!("Interface"),
    },
    Setting {
        id: "worktree-recent-order",
        label: tr_key!("Order the worktree switcher by recent use"),
        description: tr_key!(
            "List the current worktree first, then the most recently used. Off, the project comes first, then its worktrees."
        ),
        category: Category::Appearance,
        section: tr_key!("Interface"),
    },
    Setting {
        id: "agents-panel",
        label: tr_key!("Show agents panel"),
        description: tr_key!("Show the agents panel, or its button when the sidebar is collapsed."),
        category: Category::Appearance,
        section: tr_key!("Agents Panel"),
    },
    Setting {
        id: "agents-panel-grouping",
        label: tr_key!("Agents panel rows"),
        description: tr_key!(
            "List each agent and open its pane, or each project and worktree running agents and open it."
        ),
        category: Category::Appearance,
        section: tr_key!("Agents Panel"),
    },
    Setting {
        id: "agents-panel-icon",
        label: tr_key!("Agents panel icon"),
        description: tr_key!("Show each agent's icon, or the icon of the project it runs in."),
        category: Category::Appearance,
        section: tr_key!("Agents Panel"),
    },
    Setting {
        id: "agents-panel-density",
        label: tr_key!("Agents panel density"),
        description: tr_key!(
            "Show each agent on two lines with its agent and status, or fit more on one line each."
        ),
        category: Category::Appearance,
        section: tr_key!("Agents Panel"),
    },
    Setting {
        id: "agents-panel-grouped",
        label: tr_key!("Group by project"),
        description: tr_key!("List agents under a heading naming their project."),
        category: Category::Appearance,
        section: tr_key!("Agents Panel"),
    },
    Setting {
        id: "agents-panel-project-colors",
        label: tr_key!("Show project colors"),
        description: tr_key!("Mark each agent with the color of the project it runs in."),
        category: Category::Appearance,
        section: tr_key!("Agents Panel"),
    },
    Setting {
        id: "agents-panel-idle-time",
        label: tr_key!("Show idle time"),
        description: tr_key!("Show how long ago each completed or idle agent finished working."),
        category: Category::Appearance,
        section: tr_key!("Agents Panel"),
    },
    Setting {
        id: "font-family",
        label: tr_key!("Font family"),
        description: tr_key!("The typeface used to render text in every terminal pane."),
        category: Category::Terminal,
        section: tr_key!("Font"),
    },
    Setting {
        id: "font-fallbacks",
        label: tr_key!("Fallback fonts"),
        description: tr_key!("Fonts used, in order, for characters the main font lacks."),
        category: Category::Terminal,
        section: tr_key!("Font"),
    },
    Setting {
        id: "font-size",
        label: tr_key!("Font size (points)"),
        description: tr_key!(
            "Default terminal text size. Individual panes can still be zoomed independently."
        ),
        category: Category::Terminal,
        section: tr_key!("Font"),
    },
    Setting {
        id: "adjust-cell-height",
        label: tr_key!("Line spacing"),
        description: tr_key!(
            "Add space between terminal lines using pixels or a percentage, such as 10%%."
        ),
        category: Category::Terminal,
        section: tr_key!("Font"),
    },
    Setting {
        id: "adjust-cell-width",
        label: tr_key!("Character spacing"),
        description: tr_key!("Adjust character spacing by pixels or a percentage, such as 10%%."),
        category: Category::Terminal,
        section: tr_key!("Font"),
    },
    Setting {
        id: "font-family-bold",
        label: tr_key!("Bold font"),
        description: tr_key!("Font for bold text. Default uses the main font's bold style."),
        category: Category::Terminal,
        section: tr_key!("Font"),
    },
    Setting {
        id: "font-family-italic",
        label: tr_key!("Italic font"),
        description: tr_key!("Font for italic text. Default uses the main font's italic style."),
        category: Category::Terminal,
        section: tr_key!("Font"),
    },
    Setting {
        id: "font-family-bold-italic",
        label: tr_key!("Bold italic font"),
        description: tr_key!(
            "Font for bold italic text. Default uses the main font's bold italic style."
        ),
        category: Category::Terminal,
        section: tr_key!("Font"),
    },
    Setting {
        id: "font-feature",
        label: tr_key!("Font features"),
        description: tr_key!(
            "OpenType features separated by commas, such as ss01 or zero. Put a minus before one to turn it off, such as -calt."
        ),
        category: Category::Terminal,
        section: tr_key!("Font"),
    },
    Setting {
        id: "font-ligatures",
        label: tr_key!("Font ligatures"),
        description: tr_key!(
            "Combine programming symbols when the selected font supports ligatures."
        ),
        category: Category::Terminal,
        section: tr_key!("Font"),
    },
    Setting {
        id: "font-codepoint-map",
        label: tr_key!("Codepoint fonts"),
        description: tr_key!(
            "Use a specific font for a Unicode range, such as U+E000-U+F8FF for icons."
        ),
        category: Category::Terminal,
        section: tr_key!("Font"),
    },
    Setting {
        id: "font-thicken",
        label: tr_key!("Thicken font"),
        description: tr_key!("Draw terminal text with a heavier stroke."),
        category: Category::Terminal,
        section: tr_key!("Font"),
    },
    Setting {
        id: "font-thicken-strength",
        label: tr_key!("Thicken strength"),
        description: tr_key!("How much heavier text is drawn when Thicken font is on."),
        category: Category::Terminal,
        section: tr_key!("Font"),
    },
    Setting {
        id: "bold-is-bright",
        label: tr_key!("Bright colors for bold text"),
        description: tr_key!(
            "Use bright ANSI colors for bold text in the first eight palette colors."
        ),
        category: Category::Terminal,
        section: tr_key!("Font"),
    },
    Setting {
        id: "background-transparency",
        label: tr_key!("Terminal transparency"),
        description: tr_key!("Let the desktop show through the terminal background."),
        category: Category::Terminal,
        section: tr_key!("Background"),
    },
    Setting {
        id: "background-vibrancy",
        label: tr_key!("Background vibrancy"),
        description: tr_key!(
            "Reveal the native macOS material by reducing the solid background tint."
        ),
        category: Category::Terminal,
        section: tr_key!("Background"),
    },
    Setting {
        id: "background-opacity-cells",
        label: tr_key!("Apply opacity to colored cells"),
        description: tr_key!("Also make backgrounds drawn by terminal programs translucent."),
        category: Category::Terminal,
        section: tr_key!("Background"),
    },
    Setting {
        id: "window-padding-x",
        label: tr_key!("Horizontal padding (points)"),
        description: tr_key!("Adjust the space to the left and right of terminal text."),
        category: Category::Terminal,
        section: tr_key!("Background"),
    },
    Setting {
        id: "window-padding-y",
        label: tr_key!("Vertical padding (points)"),
        description: tr_key!("Adjust the space above and below terminal text."),
        category: Category::Terminal,
        section: tr_key!("Background"),
    },
    Setting {
        id: "window-padding-balance",
        label: tr_key!("Balance padding"),
        description: tr_key!("Distribute unused cell space equally around the terminal grid."),
        category: Category::Terminal,
        section: tr_key!("Background"),
    },
    Setting {
        id: "window-padding-color",
        label: tr_key!("Padding color"),
        description: tr_key!(
            "Fill padding with the background color, or extend the color of the nearest cells."
        ),
        category: Category::Terminal,
        section: tr_key!("Background"),
    },
    Setting {
        id: "background",
        label: tr_key!("Background color"),
        description: tr_key!(
            "Replaces the theme's terminal background, such as #1e1e2e. Leave empty to use the theme."
        ),
        category: Category::Terminal,
        section: tr_key!("Colors"),
    },
    Setting {
        id: "foreground",
        label: tr_key!("Text color"),
        description: tr_key!(
            "Replaces the theme's terminal text color. Leave empty to use the theme."
        ),
        category: Category::Terminal,
        section: tr_key!("Colors"),
    },
    Setting {
        id: "cursor-color",
        label: tr_key!("Cursor color"),
        description: tr_key!(
            "A color, cell-foreground, or cell-background. Leave empty to use the theme."
        ),
        category: Category::Terminal,
        section: tr_key!("Colors"),
    },
    Setting {
        id: "cursor-text",
        label: tr_key!("Cursor text color"),
        description: tr_key!(
            "Color of the character under a block cursor. Leave empty to use the theme."
        ),
        category: Category::Terminal,
        section: tr_key!("Colors"),
    },
    Setting {
        id: "selection-foreground",
        label: tr_key!("Selection text color"),
        description: tr_key!(
            "A color, cell-foreground, or cell-background. Leave empty to use the theme."
        ),
        category: Category::Terminal,
        section: tr_key!("Colors"),
    },
    Setting {
        id: "selection-background",
        label: tr_key!("Selection color"),
        description: tr_key!(
            "A color, cell-foreground, or cell-background. Leave empty to use the theme."
        ),
        category: Category::Terminal,
        section: tr_key!("Colors"),
    },
    Setting {
        id: "palette",
        label: tr_key!("ANSI colors"),
        description: tr_key!("Replaces the 16 ANSI colors. Leave a color empty to use the theme."),
        category: Category::Terminal,
        section: tr_key!("Colors"),
    },
    Setting {
        id: "minimum-contrast",
        label: tr_key!("Minimum contrast"),
        description: tr_key!(
            "Brighten or darken text that is too close to its background, keeping its hue. 1 turns it off; 4.5 suits body text."
        ),
        category: Category::Terminal,
        section: tr_key!("Colors"),
    },
    Setting {
        id: "cursor-style",
        label: tr_key!("Cursor shape"),
        description: tr_key!("Choose the initial cursor shape. Terminal programs can change it."),
        category: Category::Terminal,
        section: tr_key!("Cursor"),
    },
    Setting {
        id: "cursor-style-blink",
        label: tr_key!("Cursor blinking"),
        description: tr_key!("Choose the initial blink behavior. Terminal programs can change it."),
        category: Category::Terminal,
        section: tr_key!("Cursor"),
    },
    Setting {
        id: "adjust-cursor-thickness",
        label: tr_key!("Cursor thickness"),
        description: tr_key!(
            "Thicken bar, underline, and outlined cursors. Use 1 for one extra physical pixel, or 100%% to double thickness."
        ),
        category: Category::Terminal,
        section: tr_key!("Cursor"),
    },
    Setting {
        id: "cursor-opacity",
        label: tr_key!("Cursor opacity"),
        description: tr_key!("How opaque the cursor is."),
        category: Category::Terminal,
        section: tr_key!("Cursor"),
    },
    Setting {
        id: "copy-on-select",
        label: tr_key!("Copy on select"),
        description: tr_key!(
            "Copy selected terminal text to the clipboard as soon as you finish selecting."
        ),
        category: Category::Terminal,
        section: tr_key!("Selection"),
    },
    Setting {
        id: "selection-word-chars",
        label: tr_key!("Word selection characters"),
        description: tr_key!(
            "Extra characters kept with letters and numbers when double-clicking terminal text. Leave empty to select only letters and numbers. Whitespace always separates words."
        ),
        category: Category::Terminal,
        section: tr_key!("Selection"),
    },
    Setting {
        id: "selection-clear-on-typing",
        label: tr_key!("Clear selection when typing"),
        description: tr_key!("Remove the selected range when sending text to the terminal."),
        category: Category::Terminal,
        section: tr_key!("Selection"),
    },
    Setting {
        id: "selection-clear-on-copy",
        label: tr_key!("Clear selection after copying"),
        description: tr_key!("Remove the selected range after copying its text."),
        category: Category::Terminal,
        section: tr_key!("Selection"),
    },
    Setting {
        id: "scroll-precision",
        label: tr_key!("Trackpad scroll speed"),
        description: tr_key!("Adjust smooth scrolling speed."),
        category: Category::Terminal,
        section: tr_key!("Scrolling"),
    },
    Setting {
        id: "scroll-discrete",
        label: tr_key!("Mouse wheel scroll speed"),
        description: tr_key!("Adjust mouse wheel scrolling speed."),
        category: Category::Terminal,
        section: tr_key!("Scrolling"),
    },
    Setting {
        id: "scroll-on-keystroke",
        label: tr_key!("Scroll to bottom when typing"),
        description: tr_key!("Return to live output when sending a keystroke."),
        category: Category::Terminal,
        section: tr_key!("Scrolling"),
    },
    Setting {
        id: "scroll-on-output",
        label: tr_key!("Scroll to bottom on output"),
        description: tr_key!("Return to live output whenever the terminal receives new text."),
        category: Category::Terminal,
        section: tr_key!("Scrolling"),
    },
    Setting {
        id: "output-scroll-animation",
        label: tr_key!("Smooth output scrolling"),
        description: tr_key!("Slide new output into view instead of jumping."),
        category: Category::Terminal,
        section: tr_key!("Scrolling"),
    },
    Setting {
        id: "swipe-switch-tabs",
        label: tr_key!("Swipe to go back and forward"),
        description: tr_key!(
            "Swipe right or left with two fingers over the terminal to go back or forward."
        ),
        category: Category::Terminal,
        section: tr_key!("Input"),
    },
    Setting {
        id: "mouse-reporting",
        label: tr_key!("Allow programs to use the mouse"),
        description: tr_key!(
            "Send mouse events to terminal programs that request them. Hold Shift to select text instead."
        ),
        category: Category::Terminal,
        section: tr_key!("Input"),
    },
    Setting {
        id: "macos-option-as-alt",
        label: tr_key!("Option as Alt"),
        description: tr_key!(
            "Use both Option keys, neither, or just one as the terminal Alt modifier."
        ),
        category: Category::Terminal,
        section: tr_key!("Input"),
    },
    Setting {
        id: "directory",
        label: tr_key!("Keep working directory"),
        description: tr_key!(
            "Start new tabs and splits in the focused pane's working directory instead of the project folder."
        ),
        category: Category::Terminal,
        section: tr_key!("Input"),
    },
    Setting {
        id: "insert-path-recents",
        label: tr_key!("Show recently used paths"),
        description: tr_key!(
            "Insert Path lists the paths you chose most recently first, shared by every terminal on a server."
        ),
        category: Category::Terminal,
        section: tr_key!("Insert Path"),
    },
    Setting {
        id: "terminal-keybindings",
        label: tr_key!("Key bindings"),
        description: tr_key!(
            "Keys the terminal handles while it is focused. They take precedence over app shortcuts."
        ),
        category: Category::Terminal,
        section: tr_key!("Key bindings"),
    },
    Setting {
        id: "keybind-clear-defaults",
        label: tr_key!("Disable built-in bindings"),
        description: tr_key!(
            "Turn off Muxy's built-in terminal keys, such as Command-K to clear the screen, and keep only yours."
        ),
        category: Category::Terminal,
        section: tr_key!("Key bindings"),
    },
    Setting {
        id: "terminal-import-notes",
        label: tr_key!("Imported settings"),
        description: tr_key!(
            "Notes about imported terminal settings. Your original configuration is preserved."
        ),
        category: Category::Terminal,
        section: tr_key!("Migration"),
    },
    Setting {
        id: "terminal-reset",
        label: tr_key!("Reset terminal settings"),
        description: tr_key!(
            "Return every setting on this page, including key bindings, to its default."
        ),
        category: Category::Terminal,
        section: tr_key!("Reset"),
    },
    Setting {
        id: "server",
        label: tr_key!("This computer's server"),
        description: tr_key!(
            "The server that keeps this computer's terminals running. Restarting or stopping it ends all of them."
        ),
        category: Category::Servers,
        section: tr_key!("Connection"),
    },
    Setting {
        id: "background-activity",
        label: tr_key!("Keep terminals running after quitting"),
        description: tr_key!(
            "macOS ends terminals when Muxy quits unless Muxy may run in the background. Allow it in Login Items settings."
        ),
        category: Category::Servers,
        section: tr_key!("Connection"),
    },
    Setting {
        id: "default-shell",
        label: tr_key!("Default shell (executable path)"),
        description: tr_key!(
            "Shell for new sessions. Leave empty to use $SHELL, falling back to /bin/zsh."
        ),
        category: Category::Servers,
        section: tr_key!("Sessions"),
    },
    Setting {
        id: "history-budget",
        label: tr_key!("History budget per session (MiB)"),
        description: tr_key!(
            "Retained terminal history, from 0 to 65536 MiB. Saved-history changes take effect at the next server start."
        ),
        category: Category::Servers,
        section: tr_key!("Sessions"),
    },
    Setting {
        id: "shell-integration",
        label: tr_key!("Shell integration"),
        description: tr_key!(
            "Enable working-directory tracking and prompt navigation in new sessions."
        ),
        category: Category::Servers,
        section: tr_key!("Sessions"),
    },
    Setting {
        id: "resume-programs",
        label: tr_key!("Resume programs after a restart"),
        description: tr_key!(
            "Start Claude Code and programs that report how to resume again after the server restarts. Needs shell integration in zsh or Bash."
        ),
        category: Category::Servers,
        section: tr_key!("Sessions"),
    },
    Setting {
        id: "resume-allowlist",
        label: tr_key!("Programs to resume"),
        description: tr_key!(
            "Program names that may resume, separated by commas. Others start a plain shell."
        ),
        category: Category::Servers,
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

pub(super) fn setting(id: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|setting| setting.id == id)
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
