use super::{Key, catalog};
use muxy_app_core::settings::{
    CellHeight, NewPaneDirectory, PaddingColor, Settings, TerminalColor, TerminalSettings,
};
use muxy_core::{
    quick_terminal::limits::{HEIGHT, WIDTH},
    tr, tr_key,
};
use muxy_protocol::CursorShape;
use muxy_ui_next::NumberRange;

pub(super) type Choices = &'static [(Key, Key)];

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Toggle,
    Select(Choices),
    Slider(NumberRange, Key),
    Text,
    Font,
    Color,
    Picker,
    List,
    Custom,
}

use Kind::{Color, Custom, Font, List, Select, Slider, Text, Toggle};

pub(super) struct Control(pub Kind, pub String, pub Key);

pub(super) fn scale(min: f64, max: f64, step: f64, unit: Key) -> Kind {
    Slider(NumberRange { min, max, step }, unit)
}

fn adjustment(value: CellHeight) -> Control {
    match value {
        CellHeight::Percent(n) => Control(scale(-50., 200., 1., "%"), n.to_string(), ""),
        _ => Control(scale(-5., 20., 1., ""), value.to_string(), ""),
    }
}

pub(super) fn instructions(id: &str) -> Key {
    use muxy_desktop_core::repository_actions::Action;
    match id {
        "ai-commit-prompt" => Action::Commit.default_prompt(),
        "ai-create-pr-prompt" => Action::CreatePullRequest.default_prompt(),
        "prompt-instructions" => muxy_desktop_core::ai::DEFAULT_INSTRUCTIONS,
        _ => "",
    }
}

fn color(c: Option<TerminalColor>) -> Control {
    let v = c.map_or_else(String::new, |v| match v {
        TerminalColor::Rgb(rgb) => format!("#{rgb:06x}"),
        other => other.into(),
    });
    Control(Color, v, "")
}

macro_rules! options {
    ($($id:literal => $name:literal),+) => {Select(&[$(($id,tr_key!($name))),+])}
}

#[allow(
    clippy::too_many_lines,
    reason = "Catalog IDs and their typed settings bindings"
)]
pub(super) fn binding(id: Key, a: &Settings, t: &TerminalSettings) -> Control {
    macro_rules! app {
        ($kind:expr,$group:ident.$key:ident) => {{
            let v = serde_json::json!(a.$group.$key);
            Control(
                $kind,
                v.as_str().map_or_else(|| v.to_string(), str::to_owned),
                concat!(stringify!($group), ".", stringify!($key)),
            )
        }};
    }
    macro_rules! value {
        ($kind:expr,$v:expr) => {
            Control($kind, $v.to_string(), "")
        };
    }
    let o = &t.options;
    let location = &a.worktrees.default_location;
    let font = |names: &[String]| Control(Font, names.first().cloned().unwrap_or_default(), "");
    let size = |range: std::ops::RangeInclusive<u16>| {
        scale((*range.start()).into(), (*range.end()).into(), 10., "")
    };
    let percent = scale(0., 100., 1., "%");
    let speed = scale(0.01, 10., 0.01, "");
    let prompt = |key| {
        let v =
            a.ai.prompts
                .get(key)
                .map_or_else(|| instructions(id), String::as_str);
        Control(Text, v.to_owned(), key)
    };
    let provider = |key| {
        let v = a.ai.providers.get(key).cloned().unwrap_or_default();
        Control(Kind::Picker, v, key)
    };
    match id {
        "ai-commit-provider" => provider("commit"),
        "ai-create-pr-provider" => provider("create_pr"),
        "settings-agent" => provider("extensions"),
        "prompt-provider" => provider("prompt"),
        "close-behavior" => app!(
            options!("close_session"=>"Close sessions","detach"=>"Detach"),
            window.close_behavior
        ),
        "confirm-process" => app!(Toggle, window.confirm_running_process),
        "always-ask-files" => app!(Toggle, openers.always_ask),
        "width" => value!(scale(640., 16384., 10., ""), a.window.default_size[0]),
        "height" => value!(scale(400., 16384., 10., ""), a.window.default_size[1]),
        "worktree-template" => value!(Text, location.path_template),
        "worktree-folder" => value!(Text, location.parent_path),
        "browser-enabled" => app!(Toggle, browser.enabled),
        "browser-terminal-links" => app!(Toggle, browser.open_terminal_links),
        "browser-home-page" => app!(Text, browser.home_page),
        "browser-search-engine" => app!(
            options!("google"=>"Google","duckduckgo"=>"DuckDuckGo","bing"=>"Bing","brave"=>"Brave","startpage"=>"Startpage"),
            browser.search_engine
        ),
        "composer-clear-after" => app!(Toggle, composer.clear_after_sending),
        "composer-clear-close" => app!(Toggle, composer.clear_on_close),
        "composer-images" => app!(
            options!("clipboard"=>"Clipboard paste","inline_path"=>"Inline file path"),
            composer.image_strategy
        ),
        "composer-font" => app!(Text, composer.font_family),
        "composer-line-height" => Control(
            scale(1.1, 2., 0.05, ""),
            a.composer.line_height.to_string(),
            "composer.line_height",
        ),
        "quick-width" => app!(size(WIDTH), quick_terminal.width),
        "quick-height" => app!(size(HEIGHT), quick_terminal.height),
        "quick-light-theme" => app!(Kind::Picker, quick_terminal.light_theme),
        "quick-dark-theme" => app!(Kind::Picker, quick_terminal.dark_theme),
        "light-theme" => app!(Kind::Picker, appearance.light_theme),
        "dark-theme" => app!(Kind::Picker, appearance.dark_theme),
        "extension-sidebar" => app!(Kind::Picker, appearance.extension_sidebar),
        "app-language" => app!(Kind::Picker, appearance.language),
        "quick-enabled" => app!(Toggle, quick_terminal.enabled),
        "quick-pinned" => app!(Toggle, quick_terminal.pinned),
        "quick-transparency" => app!(scale(0., 55., 1., "%"), quick_terminal.transparency),
        "quick-blur" => app!(percent, quick_terminal.blur),
        "interface-size" => app!(
            options!("regular"=>"Default","large"=>"Large","extra_large"=>"Extra Large","huge"=>"Huge"),
            appearance.interface_size
        ),
        "sidebar" => app!(Toggle, appearance.sidebar_expanded),
        "status-bar" => app!(Toggle, appearance.status_bar_visible),
        "rail" => app!(Toggle, appearance.rail_enabled),
        "pane-headers" => app!(Toggle, appearance.pane_headers),
        "open-in-app-button" => app!(Toggle, appearance.open_in_app_button),
        "top-bar-buttons" => app!(Toggle, appearance.top_bar_buttons_visible),
        "sidebar-collapsed-style" => app!(
            options!("icons"=>"Icons","hidden"=>"Hidden"),
            appearance.sidebar_collapsed_style
        ),
        "sidebar-auto-hide" => app!(Toggle, appearance.sidebar_auto_hide),
        "tips" => app!(Toggle, appearance.tips_visible),
        "sidebar-header" => app!(Toggle, appearance.sidebar_header_visible),
        "sidebar-footer" => app!(Toggle, appearance.sidebar_footer_visible),
        "auto-expand-worktrees" => app!(Toggle, appearance.auto_expand_worktrees),
        "worktree-unread" => app!(Toggle, appearance.worktree_show_unread),
        "worktree-recent-order" => app!(Toggle, appearance.worktree_recent_order),
        "agents-panel" => app!(Toggle, appearance.agents_panel_visible),
        "agents-panel-grouping" => app!(
            options!("agents"=>"Agents","worktrees"=>"Worktrees"),
            appearance.agents_panel_grouping
        ),
        "agents-panel-icon" => app!(
            options!("agent"=>"Agent","project"=>"Project"),
            appearance.agents_panel_icon
        ),
        "agents-panel-density" => app!(
            options!("normal"=>"Normal","compact"=>"Compact"),
            appearance.agents_panel_density
        ),
        "agents-panel-grouped" => app!(Toggle, appearance.agents_panel_grouped),
        "agents-panel-project-colors" => app!(Toggle, appearance.agents_panel_project_colors),
        "agents-panel-idle-time" => app!(Toggle, appearance.agents_panel_idle_time),
        "ai-commit-prompt" => prompt("commit"),
        "ai-create-pr-prompt" => prompt("create_pr"),
        "prompt-instructions" | "prompt-model" => prompt(id),
        "font-family" => font(&t.font_families),
        "font-family-bold" => font(&t.font.bold),
        "font-family-italic" => font(&t.font.italic),
        "font-family-bold-italic" => font(&t.font.bold_italic),
        "font-size" => value!(scale(6., 48., 0.5, ""), t.font_size),
        "font-feature" => value!(Text, t.font.feature_list()),
        "font-ligatures" => value!(Toggle, t.ligatures_enabled()),
        "font-thicken" => value!(Toggle, t.font.thicken),
        "font-thicken-strength" => value!(scale(0., 255., 1., ""), t.font.thicken_strength),
        "bold-is-bright" => value!(Toggle, o.bold_is_bright),
        "adjust-cell-height" => adjustment(t.cell_height),
        "adjust-cell-width" => adjustment(t.font.cell_width),
        "adjust-cursor-thickness" => adjustment(o.cursor_thickness),
        "background-transparency" => value!(
            percent,
            ((1. - o.background_opacity.unwrap_or(1.)) * 100.).round()
        ),
        "background-vibrancy" => value!(percent, o.background_vibrancy),
        "background-opacity-cells" => value!(Toggle, o.background_opacity_cells),
        "padding-left" => value!(scale(0., 64., 1., ""), o.padding_x[0]),
        "padding-right" => value!(scale(0., 64., 1., ""), o.padding_x[1]),
        "padding-top" => value!(scale(0., 64., 1., ""), o.padding_y[0]),
        "padding-bottom" => value!(scale(0., 64., 1., ""), o.padding_y[1]),
        "window-padding-balance" => value!(Toggle, o.padding_balance),
        "window-padding-color" => value!(
            options!("background"=>"Background","extend"=>"Extend","extend-always"=>"Extend always"),
            match o.padding_color {
                PaddingColor::Background => "background",
                PaddingColor::Extend => "extend",
                PaddingColor::ExtendAlways => "extend-always",
            }
        ),
        "foreground" => color(o.foreground.map(TerminalColor::Rgb)),
        "background" => color(o.background.map(TerminalColor::Rgb)),
        "cursor-color" => color(o.cursor_color),
        "cursor-text" => color(o.cursor_text),
        "selection-background" => color(o.selection_background),
        "selection-foreground" => color(o.selection_foreground),
        "minimum-contrast" => value!(scale(1., 21., 0.5, ":1"), o.minimum_contrast),
        "cursor-style" => value!(
            options!(""=>"Default","block"=>"Block","bar"=>"Bar","underline"=>"Underline","block_hollow"=>"Outline"),
            match o.cursor_style {
                Some(CursorShape::Bar) => "bar",
                Some(CursorShape::Underline) => "underline",
                Some(CursorShape::Hollow) => "block_hollow",
                Some(_) => "block",
                None => "",
            }
        ),
        "cursor-style-blink" => value!(
            options!(""=>"Default","true"=>"On","false"=>"Off"),
            o.cursor_blink.map_or_else(String::new, |v| v.to_string())
        ),
        "cursor-opacity" => value!(percent, (o.cursor_opacity * 100.).round()),
        "copy-on-select" => value!(
            Toggle,
            o.copy_on_select.unwrap_or(a.clipboard.copy_on_select)
        ),
        "selection-word-chars" => value!(Text, o.selection_word_chars),
        "selection-clear-on-typing" => value!(Toggle, o.selection_clear_on_typing),
        "selection-clear-on-copy" => value!(Toggle, o.selection_clear_on_copy),
        "scroll-precision" => value!(speed, o.scroll_precision),
        "scroll-discrete" => value!(speed, o.scroll_discrete),
        "scroll-on-keystroke" => value!(Toggle, o.scroll_on_keystroke),
        "scroll-on-output" => value!(Toggle, o.scroll_on_output),
        "output-scroll-animation" => value!(Toggle, o.output_scroll_animation),
        "swipe-switch-tabs" => value!(Toggle, o.swipe_switches_tabs),
        "mouse-reporting" => value!(Toggle, o.mouse_reporting),
        "macos-option-as-alt" => value!(
            options!("true"=>"Both","false"=>"Neither","left"=>"Left","right"=>"Right"),
            t.macos_option_as_alt
        ),
        "directory" => value!(
            Toggle,
            a.panes.new_pane_directory == NewPaneDirectory::Current
        ),
        "insert-path-recents" => app!(Toggle, panes.insert_path_recents),
        "keybind-clear-defaults" => value!(Toggle, t.keybindings.clear_defaults),
        "font-fallbacks"
        | "font-codepoint-map"
        | "terminal-keybindings"
        | "file-rules"
        | "file-registrations" => value!(List, ""),
        _ => value!(Custom, ""),
    }
}

pub(super) fn terminal(id: Key) -> bool {
    catalog::setting(id).is_some_and(|s| s.category == super::Category::Terminal)
        || id.starts_with("padding-")
        || id.starts_with("palette-")
}
pub(super) fn write(
    model: &super::S,
    path: &std::path::Path,
    id: Key,
    v: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    use muxy_app_core::settings::{CloseBehavior, keys::Profile};
    let app = path.with_file_name("settings.toml");
    let mut a = Settings::load(&app)?;
    match id {
        "width" | "height" | "close-behavior" | "confirm-process" => {
            match id {
                "confirm-process" => a.window.confirm_running_process = v.parse()?,
                "close-behavior" => {
                    a.window.close_behavior = if v == "detach" {
                        CloseBehavior::Detach
                    } else {
                        CloseBehavior::CloseSession
                    }
                }
                _ => a.window.default_size[usize::from(id == "height")] = v.parse()?,
            }
            a.save_window(&app)?;
        }
        "browser-default" => {
            v.clone_into(&mut a.browser.default_profile);
            a.save_browser(&app)?;
        }
        "quick-enabled" => {
            a.quick_terminal.enabled = v.parse()?;
            super::super::socket::validate_quick(&a)?;
            model.save_quick_shortcut(&a.quick_terminal, &app)?;
        }
        "quick-size" | "quick-appearance" => {
            use muxy_core::quick_terminal::limits;
            let q = &mut a.quick_terminal;
            if id == "quick-size" {
                (q.width, q.height) = (limits::DEFAULT_WIDTH, limits::DEFAULT_HEIGHT);
            } else {
                (q.transparency, q.blur) = (limits::DEFAULT_TRANSPARENCY, limits::DEFAULT_BLUR);
            }
            q.save(&app)?;
        }
        "always-ask-files" => {
            a.openers.always_ask = v.parse()?;
            a.save_openers(&app)?;
        }
        "worktree-template" | "worktree-folder" => {
            let loc = &mut a.worktrees.default_location;
            if id == "worktree-template" {
                v.clone_into(&mut loc.path_template);
            } else {
                v.clone_into(&mut loc.parent_path);
            }
            a.save_worktrees(&app)?;
        }
        "directory" | "insert-path-recents" => {
            if id == "directory" {
                a.panes.new_pane_directory = if v.parse()? {
                    NewPaneDirectory::Current
                } else {
                    NewPaneDirectory::Project
                };
            } else {
                a.panes.insert_path_recents = v.parse()?;
            }
            a.save_panes(&app)?;
        }
        _ if terminal(id) => {
            TerminalSettings::edit_native(&path.with_file_name("terminal.toml"), |t| {
                match id {
                    "terminal-reset" => *t = TerminalSettings::default(),
                    "terminal-import-notes" => t.set_preference("dismiss-import-notes", "")?,
                    _ => t.set_preference(id, v)?,
                }
                a.validate_command_shortcuts(t)
            })?;
            if id == "terminal-reset" {
                a.panes = muxy_app_core::settings::PaneSettings::default();
                a.save_panes(&app)?;
            }
        }
        _ => {
            let Control(kind, _, key) = binding(id, &a, &TerminalSettings::default());
            if id == "settings-agent"
                || catalog::setting(id).is_some_and(|s| s.category == super::Category::Ai)
            {
                let table = if matches!(kind, Kind::Picker) {
                    "providers"
                } else {
                    "prompts"
                };
                let value = Some(v.trim()).filter(|s| !s.is_empty() && *s != instructions(id));
                Settings::save_ai_entry(&app, table, key, value)?;
            } else {
                let profile = Profile::new(app.parent().ok_or_else(|| tr!("Missing profile"))?);
                let raw = if matches!(kind, Text | Kind::Picker) {
                    serde_json::to_string(v)?
                } else {
                    v.to_owned()
                };
                profile.set(key, &raw)?;
            }
        }
    }
    Ok(())
}
