use rune::{Color, El, icon};
use rune_kit::Kit;

use crate::{Size, theme::Metrics};

macro_rules! icons {
    ($($variant:ident => $name:literal,)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Icon { $($variant,)* }

        impl Icon {
            pub const ALL: &[Self] = &[$(Self::$variant,)*];

            pub fn svg(self) -> &'static rune::Icon {
                match self {
                    $(Self::$variant => {
                        static SVG: rune::Icon = rune::Icon::svg(
                            concat!("muxy-", $name),
                            include_str!(concat!("../../muxy-ui/assets/icons/", $name, ".svg")),
                        );
                        &SVG
                    },)*
                }
            }
        }
    };
}

icons! {
    Activity => "activity",
    AppWindow => "app-window",
    Archive => "archive",
    ArrowDownCircle => "circle-arrow-down",
    ArrowUp => "arrow-up",
    ArrowUpCircle => "circle-arrow-up",
    ArrowUpDown => "arrow-up-down",
    Bell => "bell",
    Book => "book-text",
    Broadcast => "broadcast",
    BroadcastOff => "broadcast-off",
    Bug => "bug",
    Check => "check",
    Checklist => "list-checks",
    ChevronDown => "chevron-down",
    ChevronLeft => "chevron-left",
    ChevronRight => "chevron-right",
    ChevronUp => "chevron-up",
    ChevronsUpDown => "chevrons-up-down",
    Circle => "circle",
    CircleAlert => "circle-alert",
    CircleCheck => "circle-check",
    CircleDashed => "circle-dashed",
    CircleUser => "circle-user",
    CircleX => "circle-x",
    Clock => "clock",
    Code => "code",
    Columns => "columns-2",
    Cpu => "cpu",
    Dashboard => "layout-dashboard",
    Database => "database",
    Dollar => "circle-dollar-sign",
    Ellipsis => "ellipsis",
    ExternalLink => "square-arrow-out-up-right",
    Eye => "eye",
    File => "file",
    Filter => "list-filter",
    Folder => "folder",
    FolderOpen => "folder-open",
    Gauge => "gauge",
    GitBranch => "git-branch",
    GitMerge => "git-merge",
    GitPullRequest => "git-pull-request",
    Globe => "globe",
    Grid => "grid-2x2",
    History => "history",
    House => "house",
    Info => "info",
    Keyboard => "keyboard",
    Layers => "layers",
    LayoutSplit => "layout-split-2x2",
    Lightbulb => "lightbulb",
    LogOut => "log-out",
    Maximize => "maximize",
    Mic => "mic",
    Minimize => "window-minimize",
    Monitor => "monitor",
    Move => "move",
    Network => "network",
    OctagonX => "octagon-x",
    Overlap => "copy",
    Palette => "palette",
    PanelBottom => "panel-bottom",
    PanelLeft => "panel-left",
    PanelRight => "panel-right",
    Pause => "pause",
    Pencil => "pencil",
    Pin => "pin",
    PinOff => "pin-off",
    Play => "play",
    PlaySquare => "square-play",
    Plus => "plus",
    Antigravity => "provider-antigravity",
    Claude => "provider-claude",
    Codex => "provider-codex",
    Copilot => "provider-copilot",
    Cursor => "provider-cursor",
    Factory => "provider-factory",
    Grok => "provider-grok",
    Hermes => "provider-hermes",
    Kiro => "provider-kiro",
    Omp => "provider-omp",
    OpenCode => "provider-opencode",
    Pi => "provider-pi",
    Xal => "provider-xal",
    Puzzle => "puzzle",
    Quote => "text-quote",
    Refresh => "rotate-cw",
    Restore => "restore",
    RotateCw => "rotate-cw",
    Rows => "rows-2",
    Search => "search",
    Server => "server",
    Settings => "settings",
    SidebarRight => "sidebar-right",
    Sliders => "sliders-horizontal",
    Sparkles => "sparkles",
    Stop => "square",
    Terminal => "terminal",
    TerminalStack => "terminal-stack",
    Timer => "timer",
    Tower => "radio-tower",
    Trash => "trash",
    TriangleAlert => "triangle-alert",
    X => "x",
}

impl Icon {
    pub fn build(self, k: &Kit, size: Size, color: Color) -> El {
        icon(self.svg(), size.icon(*k.ext::<Metrics>()))
            .icon_stroke_scale(crate::theme::stroke_scale(self))
            .color(color)
            .a11y_hidden()
    }
}
