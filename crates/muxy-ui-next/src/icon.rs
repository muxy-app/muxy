use rune::{Color, El, icon};
use rune_kit::Kit;

use crate::{Size, orbit, theme::Metrics};

macro_rules! icons {
    (
        orbit { $($variant:ident => $orbit:ident,)* }
        assets { $($asset:ident => $name:literal in $path:literal,)* }
    ) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Icon {
            $($variant,)*
            $($asset,)*
            Orbit(orbit::Icon),
        }

        impl Icon {
            pub const ALL: &[Self] = &[$(Self::$variant,)* $(Self::$asset,)*];

            pub fn svg(self) -> &'static rune::Icon {
                let orbit = match self {
                    $(Self::$variant => orbit::Icon::$orbit,)*
                    Self::Orbit(orbit) => orbit,
                    $(Self::$asset => {
                        static SVG: rune::Icon =
                            rune::Icon::svg(concat!("muxy-", $name), include_str!($path));
                        return &SVG;
                    })*
                };
                &orbit::SVGS[orbit as usize]
            }
        }
    };
}

icons! {
    orbit {
        Activity => Activity,
        AppWindow => Window,
        Archive => Archive,
        ArrowDownCircle => CircleArrowDown,
        ArrowUp => ArrowUp,
        ArrowUpCircle => CircleArrowUp,
        ArrowUpDown => ArrowUpDown,
        Bell => Bell,
        Book => BookText,
        Broadcast => Radio,
        BroadcastOff => BroadcastOff,
        Bug => Bug,
        Check => Check,
        Checklist => ListChecks,
        ChevronDown => ChevronDown,
        ChevronLeft => ChevronLeft,
        ChevronRight => ChevronRight,
        ChevronUp => ChevronUp,
        ChevronsUpDown => ChevronsUpDown,
        Circle => Circle,
        CircleAlert => AlertCircle,
        CircleCheck => CheckCircle,
        CircleDashed => CircleDashed,
        CircleUser => CircleUser,
        CircleX => XCircle,
        Clock => Clock,
        Code => Code,
        Columns => Columns,
        Commit => Commit,
        Cpu => Cpu,
        Dashboard => Layout,
        Database => Disk,
        Dollar => CircleDollarSign,
        Ellipsis => More,
        ExternalLink => External,
        Eye => Eye,
        File => File,
        Filter => ListFilter,
        Folder => Folder,
        FolderOpen => FolderOpen,
        Gauge => Gauge,
        GitBranch => Branch,
        GitMerge => Merge,
        GitPullRequest => PullRequest,
        Globe => Globe,
        Grid => Grid,
        History => History,
        House => Home,
        Image => Image,
        Info => Info,
        Keyboard => Keyboard,
        Layers => Layers,
        LayoutSplit => LayoutSplit2x2,
        Lightbulb => Lightbulb,
        List => List,
        LogOut => LogOut,
        Maximize => Maximize,
        Mic => Microphone,
        Minus => Minus,
        Monitor => Monitor,
        Move => Move,
        Network => Network,
        OctagonX => OctagonX,
        Overlap => Copy,
        Palette => Palette,
        PanelBottom => PanelBottom,
        PanelLeft => Sidebar,
        PanelRight => PanelRight,
        Pause => Pause,
        Pencil => Pencil,
        Pin => Pin,
        PinOff => PinOff,
        Play => Play,
        PlaySquare => SquarePlay,
        Plus => Plus,
        Puzzle => Puzzle,
        Quote => Quote,
        Refresh => Refresh,
        Restore => Minimize,
        Rows => Rows,
        Search => Search,
        Server => Servers,
        Settings => Settings,
        Sliders => Sliders,
        Sparkles => Sparkles,
        Stop => Stop,
        Terminal => Terminal,
        TerminalStack => TerminalStack,
        Timer => Timer,
        Tower => RadioTower,
        Trash => Trash,
        TriangleAlert => Alert,
        WindowMaximize => Square,
        WindowRestore => WindowRestore,
        X => X,
    }
    assets {
        Antigravity => "provider-antigravity" in "../../muxy-ui/assets/icons/provider-antigravity.svg",
        Claude => "provider-claude" in "../../muxy-ui/assets/icons/provider-claude.svg",
        Codex => "provider-codex" in "../../muxy-ui/assets/icons/provider-codex.svg",
        Copilot => "provider-copilot" in "../../muxy-ui/assets/icons/provider-copilot.svg",
        Cursor => "provider-cursor" in "../../muxy-ui/assets/icons/provider-cursor.svg",
        Factory => "provider-factory" in "../../muxy-ui/assets/icons/provider-factory.svg",
        Grok => "provider-grok" in "../../muxy-ui/assets/icons/provider-grok.svg",
        Hermes => "provider-hermes" in "../../muxy-ui/assets/icons/provider-hermes.svg",
        Kiro => "provider-kiro" in "../../muxy-ui/assets/icons/provider-kiro.svg",
        Omp => "provider-omp" in "../../muxy-ui/assets/icons/provider-omp.svg",
        OpenCode => "provider-opencode" in "../../muxy-ui/assets/icons/provider-opencode.svg",
        Pi => "provider-pi" in "../../muxy-ui/assets/icons/provider-pi.svg",
        Xal => "provider-xal" in "../../muxy-ui/assets/icons/provider-xal.svg",
    }
}

impl Icon {
    pub fn from_symbol(symbol: &str) -> Option<Self> {
        orbit::Icon::from_symbol(symbol).map(Self::Orbit)
    }

    pub fn from_project(icon: &str) -> Option<Self> {
        orbit::Icon::from_project(icon).map(Self::Orbit)
    }

    pub fn build(self, k: &Kit, size: Size, color: Color) -> El {
        self.sized(size.icon(*k.ext::<Metrics>()), color)
    }

    pub fn brand(self, fallback: Color) -> Color {
        if self == Icon::Claude {
            crate::theme::claude()
        } else {
            fallback
        }
    }

    pub fn sized(self, points: f32, color: Color) -> El {
        icon(self.svg(), points).color(color).a11y_hidden()
    }
}
