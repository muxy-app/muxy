use rune::{Color, El, icon};
use rune_kit::Kit;

use crate::{Size, theme::Metrics};

macro_rules! asset {
    (TerminalWindow, $name:literal) => {
        include_str!("../assets/terminal-window.svg")
    };
    (Agents, $name:literal) => {
        include_str!("../assets/agents.svg")
    };
    (Extensions, $name:literal) => {
        include_str!("../assets/extensions.svg")
    };
    ($variant:ident, $name:literal) => {
        include_str!(concat!("../../muxy-ui/assets/icons/", $name, ".svg"))
    };
}

macro_rules! icons {
    ($($variant:ident => $name:literal $(; $symbol:literal $(| $alt:literal)*)?,)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Icon { $($variant,)* }

        impl Icon {
            pub const ALL: &[Self] = &[$(Self::$variant,)*];

            pub fn from_symbol(symbol: &str) -> Option<Self> {
                match symbol.strip_suffix(".fill").unwrap_or(symbol) {
                    $($($symbol $(| $alt)* => Some(Self::$variant),)?)*
                    _ => None,
                }
            }

            #[cfg(target_os = "macos")]
            fn symbol(self) -> Option<&'static str> {
                match self {
                    Self::TerminalStack => Some("square.stack"),
                    Self::LayoutSplit => Some("rectangle.split.2x2"),
                    Self::Code => Some("chevron.left.forwardslash.chevron.right"),
                    Self::Pin => Some("pin.fill"),
                    _ => match self {
                        $($(Self::$variant => Some($symbol),)?)*
                        _ => None,
                    },
                }
            }

            pub fn svg(self) -> &'static rune::Icon {
                match self {
                    $(Self::$variant => {
                        static SVG: rune::Icon = rune::Icon::svg(
                            concat!("muxy-", $name),
                            asset!($variant, $name),
                        );
                        &SVG
                    },)*
                }
            }
        }
    };
}

icons! {
    Agents => "agents",
    Extensions => "extensions",
    Activity => "activity"; "waveform.path.ecg",
    AppWindow => "app-window"; "macwindow.badge.plus",
    Archive => "archive"; "archivebox",
    ArrowDownCircle => "circle-arrow-down"; "arrow.down.circle",
    ArrowUp => "arrow-up"; "arrow.up",
    ArrowUpCircle => "circle-arrow-up"; "arrow.up.circle",
    ArrowUpDown => "arrow-up-down"; "arrow.up.arrow.down",
    Bell => "bell"; "bell",
    Book => "book-text"; "text.book.closed",
    Broadcast => "broadcast"; "dot.radiowaves.left.and.right",
    BroadcastOff => "broadcast-off"; "antenna.radiowaves.left.and.right.slash",
    Bug => "bug"; "ladybug",
    Check => "check"; "checkmark",
    Checklist => "list-checks"; "checklist",
    ChevronDown => "chevron-down"; "chevron.down",
    ChevronLeft => "chevron-left"; "chevron.left",
    ChevronRight => "chevron-right"; "chevron.right",
    ChevronUp => "chevron-up"; "chevron.up",
    ChevronsUpDown => "chevrons-up-down"; "chevron.up.chevron.down",
    Circle => "circle"; "circle",
    CircleAlert => "circle-alert"; "exclamationmark.circle",
    CircleCheck => "circle-check"; "checkmark.circle",
    CircleDashed => "circle-dashed"; "circle.dashed",
    CircleUser => "circle-user"; "person.crop.circle",
    CircleX => "circle-x"; "xmark.circle",
    Clock => "clock"; "clock",
    Code => "code",
    Columns => "columns-2"; "square.split.2x1",
    Cpu => "cpu"; "cpu",
    Dashboard => "layout-dashboard"; "rectangle.3.group",
    Database => "database"; "cylinder.split.1x2",
    Dollar => "circle-dollar-sign"; "dollarsign.circle",
    Ellipsis => "ellipsis"; "ellipsis",
    ExternalLink => "square-arrow-out-up-right"; "arrow.up.forward.app" | "arrow.up.right.square",
    Eye => "eye"; "eye",
    File => "file"; "doc" | "doc.text",
    Filter => "list-filter"; "line.3.horizontal.decrease",
    Folder => "folder"; "folder",
    FolderOpen => "folder-open",
    Gauge => "gauge"; "gauge.with.dots.needle.33percent",
    GitBranch => "git-branch"; "arrow.triangle.branch",
    GitMerge => "git-merge"; "arrow.triangle.merge",
    GitPullRequest => "git-pull-request"; "arrow.triangle.pull",
    Globe => "globe"; "globe",
    Grid => "grid-2x2"; "square.grid.2x2",
    History => "history"; "clock.arrow.circlepath",
    House => "house"; "house",
    Info => "info"; "info.circle",
    Keyboard => "keyboard"; "keyboard",
    Layers => "layers"; "square.3.layers.3d",
    LayoutSplit => "layout-split-2x2",
    Lightbulb => "lightbulb"; "lightbulb",
    LogOut => "log-out"; "rectangle.portrait.and.arrow.right",
    Maximize => "maximize"; "arrow.up.left.and.arrow.down.right",
    Mic => "mic"; "mic",
    WindowMaximize => "window-maximize",
    WindowRestore => "window-restore",
    WindowClose => "window-close",
    Minimize => "window-minimize"; "minus",
    Monitor => "monitor"; "display",
    Move => "move",
    Network => "network"; "network",
    OctagonX => "octagon-x"; "xmark.octagon",
    Overlap => "copy"; "rectangle.on.rectangle",
    Palette => "palette"; "paintpalette",
    PanelBottom => "panel-bottom"; "rectangle.bottomhalf.inset.filled",
    PanelLeft => "panel-left"; "sidebar.left",
    PanelRight => "panel-right"; "rectangle.righthalf.inset.filled",
    Pause => "pause"; "pause",
    Pencil => "pencil"; "pencil" | "pencil.circle",
    Pin => "pin"; "pin",
    PinOff => "pin-off"; "pin.slash",
    Play => "play"; "play",
    PlaySquare => "square-play"; "play.rectangle" | "play.rectangle.on.rectangle",
    Plus => "plus"; "plus",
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
    Puzzle => "puzzle"; "puzzlepiece.extension",
    Quote => "text-quote"; "text.quote",
    Refresh => "rotate-cw"; "arrow.clockwise",
    Restore => "restore"; "arrow.down.right.and.arrow.up.left",
    RotateCw => "rotate-cw",
    Rows => "rows-2"; "square.split.1x2",
    Search => "search"; "magnifyingglass",
    Server => "server"; "server.rack",
    Settings => "settings"; "gearshape",
    SidebarRight => "sidebar-right"; "sidebar.right",
    Sliders => "sliders-horizontal"; "slider.horizontal.3",
    Sparkles => "sparkles"; "sparkles",
    Stop => "square"; "stop",
    Terminal => "terminal"; "terminal",
    TerminalWindow => "terminal-window",
    TerminalStack => "terminal-stack",
    Timer => "timer"; "timer",
    Tower => "radio-tower"; "tower.broadcast" | "antenna.radiowaves.left.and.right",
    Trash => "trash"; "trash",
    TriangleAlert => "triangle-alert"; "exclamationmark.triangle",
    X => "x"; "xmark",
}

impl Icon {
    pub fn build(self, k: &Kit, size: Size, color: Color) -> El {
        self.sized(size.icon(*k.ext::<Metrics>()), color)
    }

    pub fn glyph(self, points: f32, color: Color) -> El {
        #[cfg(target_os = "macos")]
        if let Some(name) = self.symbol() {
            return self.symbol_glyph(name, points, color);
        }
        self.sized(points, color)
    }

    pub(crate) fn symbol_glyph(self, name: &'static str, points: f32, color: Color) -> El {
        #[cfg(not(target_os = "macos"))]
        let _ = name;
        #[cfg(target_os = "macos")]
        {
            type Cache = std::collections::HashMap<(&'static str, u32), Option<rune::Pixels>>;
            thread_local! { static CACHE: std::cell::RefCell<Cache> = std::cell::RefCell::default(); }
            let image = CACHE.with_borrow_mut(|cache| {
                cache
                    .entry((name, points.to_bits()))
                    .or_insert_with(|| {
                        crate::weighted_symbol(name, points, crate::theme::SYMBOL_WEIGHT)
                    })
                    .clone()
            });
            if let Some(image) = image {
                let (w, h) = image.size();
                let pt = |n| f32::from(u16::try_from(n).unwrap_or_default()) / 2.0;
                return rune::el()
                    .size(pt(w), pt(h))
                    .pixels_fit(&image, rune::SurfaceFit::Fit)
                    .pixels_tint(color)
                    .a11y_hidden();
            }
        }
        self.sized(points, color)
    }

    pub fn brand(self, fallback: Color) -> Color {
        if self == Icon::Claude {
            crate::theme::claude()
        } else {
            fallback
        }
    }
    pub fn sized(self, points: f32, color: Color) -> El {
        icon(self.svg(), points)
            .icon_stroke_scale(crate::theme::stroke_scale(self))
            .color(color)
            .a11y_hidden()
    }
}
