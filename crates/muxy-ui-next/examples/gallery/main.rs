mod capture;
mod forms;
mod lists;
mod overlays;

use std::{env, error::Error, path::Path};

use muxy_core::shortcuts::ShortcutId;
use muxy_ui_next::{
    Button, ButtonKind, ContentState, DEFAULT_WINDOW_SIZE, Divider, Icon, Size, State, Status,
    Text, TextInput, checkbox, help_look, keybinding, motion, segmented, spinner,
    theme::{ColorScheme, Colors, Metrics, THEMES},
    toggle,
};
use rune::{AppSpec, Color, Cx, El, TextEdit, col, el, row, text};
use rune_kit::{Kit, ScrollBar, Select, SelectState};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const SIZES: [(f32, u16); 2] = [(1.0, 1040), (1.25, 1300)];
const THEMES_TO_RENDER: [&str; 4] = [
    "Muxy",
    "Muxy Light",
    "Catppuccin Mocha",
    "GitHub Light Default",
];

const FIELDS: [(&str, State, &str); 9] = [
    ("Placeholder", State::Rest, ""),
    ("Value", State::Rest, "muxy-ui-next"),
    ("Selection", State::Rest, "Project settings"),
    ("Hover", State::Hover, "muxy"),
    ("Pressed", State::Pressed, "muxy"),
    ("Focus", State::Focus, "muxy"),
    ("Disabled", State::Disabled, "muxy"),
    ("Busy", State::Busy, "muxy"),
    ("Invalid", State::Rest, "~/missing"),
];

struct Gallery {
    theme: &'static str,
    kit: Kit,
    size: usize,
    samples: overlays::Samples,
    forms: forms::Samples,
    lists: lists::Samples,
    picker: SelectState,
    edits: [TextEdit; FIELDS.len()],
}

impl Gallery {
    fn new(name: &str, size: usize) -> Result<Self> {
        let (theme, kit) = palette(name, size).ok_or("Theme missing")?;
        let mut edits = FIELDS.map(|(_, _, value)| TextEdit::new(value));
        edits[2].set_selection(0, "Project".len());
        Ok(Self {
            theme,
            size,
            kit,
            samples: overlays::Samples::default(),
            forms: forms::Samples::new(),
            lists: lists::Samples::default(),
            picker: SelectState::default(),
            edits,
        })
    }

    fn set(&mut self, name: &str, size: usize) {
        if let Some((theme, kit)) = palette(name, size) {
            self.theme = theme;
            self.size = size;
            self.kit = kit;
        }
    }
}

fn palette(name: &str, size: usize) -> Option<(&'static str, Kit)> {
    let &(theme, source) = THEMES.iter().find(|t| t.0 == name)?;
    Some((
        theme,
        ColorScheme::parse(source).kit(Metrics::new(SIZES[size].0)),
    ))
}

fn header(s: &Gallery, layer: &mut Vec<El>) -> El {
    let k = &s.kit;
    let m = k.ext::<Metrics>();
    let names = THEMES.iter().map(|t| t.0).collect::<Vec<_>>();
    let theme = Select::new("theme", &names)
        .label("Theme")
        .current(Some(s.theme))
        .open_state(&s.picker, |s: &mut Gallery| &mut s.picker)
        .on_choose(|s: &mut Gallery, name, _| s.set(name, s.size))
        .build(k, layer);
    let scale = segmented(
        k,
        "UI size",
        &["1.0", "1.25"],
        Some(s.size),
        State::Rest,
        |s: &mut Gallery, i, _| s.set(s.theme, i),
    );
    row()
        .w_full()
        .max_w(SIZES[s.size].1.into())
        .px(m.space_32())
        .py(m.space_24())
        .flex_wrap()
        .center_y()
        .gap(m.space_16())
        .child(Icon::Terminal.build(k, Size::Large, k.c.text_accent))
        .child(Text::Display.truncated(k, "Muxy gallery").grow(1.0))
        .child(Text::Label.truncated(k, "Theme").color(k.c.text_muted))
        .child(theme)
        .child(Divider::vertical().build(k).h(m.control_compact()))
        .child(Text::Label.truncated(k, "UI size").color(k.c.text_muted))
        .child(scale)
}

fn swatch(k: &Kit, role: &'static str, color: Color) -> El {
    let c = k.c;
    let m = k.ext::<Metrics>();
    let mut chip = el()
        .size(m.space_32(), m.space_32())
        .radius(k.radius.md)
        .fill(color);
    if [c.bg_base, c.layer_01, c.layer_02, c.layer_03].contains(&color) {
        chip = chip.border(m.space_2(), c.border_base);
    }
    let mut value = color.hex();
    if color.a >= 1.0 {
        value.truncate(7);
    }
    let details = col()
        .child(text(role).font(k.ty.ui_medium).color(c.text_base))
        .child(text(value).font(k.ty.mono).color(c.text_muted));
    row().gap(m.space_12()).center_y().children([chip, details])
}

fn swatches(k: &Kit) -> El {
    use Text::{Body, Caption, Display, Heading, Label, Title};

    let c = k.c;
    let m = k.ext::<Metrics>();
    let group = |heading: &'static str| {
        col()
            .grow(1.0)
            .gap(m.space_12())
            .child(text(heading).font(m.title()).color(c.text_base))
    };
    let swatch_group = |heading, roles: [(&'static str, Color); 6]| {
        group(heading).children(roles.map(|(role, color)| swatch(k, role, color)))
    };
    let surfaces = swatch_group(
        "Surfaces",
        [
            ("Background", c.bg_base),
            ("Raised", c.layer_01),
            ("Sunken", c.layer_02),
            ("Sidebar", c.layer_03),
            ("Subtle border", c.border_muted),
            ("Strong border", c.border_strong),
        ],
    );
    let content = swatch_group(
        "Content",
        [
            ("Foreground", c.text_base),
            ("Muted", c.text_muted),
            ("Dim", c.text_faint),
            ("Accent", c.bg_accent),
            ("Soft accent", k.ext::<Colors>().accent_soft),
            ("Focus ring", c.border_focus),
        ],
    );
    let states = swatch_group(
        "States",
        [
            ("Success", c.success.fg),
            ("Warning", c.warning.fg),
            ("Danger", c.danger.fg),
            ("Info", c.info.fg),
            ("Selection", k.selection()),
            ("Backdrop", c.scrim),
        ],
    );
    let mut types = group("Type scale");
    for role in [Caption, Label, Body, Title, Heading, Display] {
        let style = role.style(k);
        let label = Text::Mono
            .truncated(k, format!("{} / {}", style.size, style.weight))
            .color(c.text_muted);
        types.push_child(
            row()
                .center_y()
                .justify_between()
                .h(k.ty.ui_medium.line_px() + k.ty.mono.line_px())
                .child(role.truncated(k, format!("{role:?}")))
                .child(label),
        );
    }
    row()
        .w_full()
        .gap(m.space_24())
        .children([surfaces, content, states, types])
}

fn controls(k: &Kit) -> El {
    let c = k.c;
    let m = k.ext::<Metrics>();
    let column = |title: &str| {
        col()
            .gap(m.space_8())
            .child(Text::Label.truncated(k, title).color(c.text_muted))
    };
    let mut columns = [
        "State",
        "Primary",
        "Secondary",
        "Ghost",
        "Danger",
        "Icon",
        "Toggle",
        "Check",
        "Segments",
    ]
    .map(column);
    for (name, state, selected) in [
        ("Rest", State::Rest, false),
        ("Hover", State::Hover, false),
        ("Pressed", State::Pressed, false),
        ("Focus", State::Focus, false),
        ("Selected", State::Rest, true),
        ("Disabled", State::Disabled, false),
        ("Busy", State::Busy, false),
    ] {
        let button = |b: Button| b.state(state).selected(selected).build(k);
        let cells = [
            Text::Body.truncated(k, name),
            button(Button::new(ButtonKind::Primary, "Create").icon(Icon::Plus)),
            button(Button::new(ButtonKind::Secondary, "Archive").icon(Icon::Archive)),
            button(Button::new(ButtonKind::Ghost, "Edit")),
            button(Button::new(ButtonKind::Danger, "Delete").icon(Icon::Trash)),
            button(Button::icon_only(
                ButtonKind::Ghost,
                Icon::Settings,
                "Settings",
            )),
            toggle(k, "Notifications", selected, state),
            checkbox(k, "Use defaults", selected, state),
            segmented(
                k,
                "Appearance",
                &["Auto", "Light", "Dark"],
                selected.then_some(0),
                state,
                |_: &mut Gallery, _, _| {},
            ),
        ];
        for (column, cell) in columns.iter_mut().zip(cells) {
            column.push_child(row().center_y().h(m.space_32()).child(cell));
        }
    }
    row().w_full().justify_between().children(columns)
}

fn sizes_and_icons(k: &Kit) -> El {
    let m = k.ext::<Metrics>();
    let c = k.c;
    let path = Text::Mono
        .truncated(
            k,
            "~/Projects/muxy/crates/muxy-ui-next/examples/gallery/capture.rs",
        )
        .grow(1.0)
        .flex_basis(0.0)
        .color(c.text_muted);
    let mut sizes = row().gap(m.space_16()).center_y();
    for size in [Size::Compact, Size::Default, Size::Large] {
        let button = Button::new(ButtonKind::Secondary, format!("{size:?}"))
            .size(size)
            .icon(Icon::Terminal);
        sizes = sizes
            .child(button.build(k))
            .child(Icon::Folder.build(k, size, c.text_accent))
            .child(spinner(k, size, c.text_muted));
    }
    let glyphs = Icon::ALL
        .iter()
        .map(|icon| icon.build(k, Size::Default, c.text_base));
    let icons = row()
        .w_full()
        .flex_wrap()
        .gap(m.space_16())
        .children(glyphs);
    col()
        .gap(m.space_16())
        .child(sizes.child(path))
        .child(icons)
}

fn inputs(s: &Gallery) -> El {
    let k = &s.kit;
    let m = k.ext::<Metrics>();
    let mut group = col().gap(m.space_16());
    let mut line = row().w_full().gap(m.space_24());
    for (i, (name, state, _)) in FIELDS.into_iter().enumerate() {
        let field = TextInput::new(name, &s.edits[i], move |s: &mut Gallery| &mut s.edits[i])
            .state(state)
            .label(name);
        let field = match name {
            "Value" => field,
            "Invalid" => field
                .invalid("Enter a folder that exists.")
                .icon(Icon::Folder),
            _ => field
                .placeholder("Find a project")
                .icon(Icon::Search)
                .clear_button("Clear search"),
        };
        line.push_child(
            col()
                .grow(1.0)
                .flex_basis(0.0)
                .gap(m.space_8())
                .child(Text::Label.truncated(k, name).color(k.c.text_muted))
                .child(field.build(k)),
        );
        if i % 3 == 2 {
            group.push_child(line);
            line = row().w_full().gap(m.space_24());
        }
    }
    group
}

fn indicators(k: &Kit, cx: &Cx<Gallery>) -> El {
    let m = k.ext::<Metrics>();
    let cluster = || row().center_y().gap(m.space_8());
    let mut badges = row().w_full().center_y().justify_between();
    for (role, name, count) in [
        (Status::Neutral, "Idle", 0),
        (Status::Accent, "New", 12),
        (Status::Success, "Ready", 3),
        (Status::Warning, "Pending", 8),
        (Status::Danger, "Failed", 1),
        (Status::Info, "Running", 42),
    ] {
        badges.push_child(
            cluster()
                .child(role.dot(k, cx))
                .child(role.badge(k, cx, name))
                .child(role.count(k, cx, count)),
        );
    }
    let binding = |name: &str, chord| {
        cluster()
            .child(Text::Body.truncated(k, name))
            .child(keybinding(k, chord))
    };
    let mut bindings = row().w_full().h(m.control()).center_y().justify_between();
    for (name, id) in [
        ("Commands", ShortcutId::ToggleCommandPalette),
        ("New tab", ShortcutId::NewTab),
        ("Focus left", ShortcutId::FocusPaneLeft),
        ("Zoom out", ShortcutId::DecreaseFontSize),
    ] {
        if let Some(chord) = id.definition().keys.first() {
            bindings.push_child(binding(name, chord));
            bindings.push_child(Divider::vertical().build(k));
        }
    }
    bindings.push_child(binding("All modifiers", "cmd-ctrl-alt-shift-fn-enter"));
    col().gap(m.space_16()).child(badges).child(bindings)
}

fn content(k: &Kit, actions: bool) -> El {
    let m = k.ext::<Metrics>();
    let panel = |kind: ContentState, title: &str, message: &str, label: &str| {
        let button = actions.then(|| Button::new(ButtonKind::Secondary, label).build(k));
        col()
            .grow(1.0)
            .flex_basis(0.0)
            .fill(k.c.layer_02)
            .radius(k.radius.lg)
            .child(kind.build(k, title, message, button))
    };
    let empty = ContentState::Empty(Icon::FolderOpen);
    let loading = ContentState::Loading;
    let error = ContentState::Error;
    row().w_full().gap(m.space_8()).children([
        panel(empty, "No projects", "Open a folder to start.", "Open"),
        panel(loading, "Loading projects", "Connecting…", "Cancel"),
        panel(error, "Connection failed", "Server offline.", "Retry"),
    ])
}

fn gallery(s: &Gallery, cx: &mut Cx<Gallery>) -> El {
    let k = &s.kit;
    let m = k.ext::<Metrics>();
    cx.help_look(help_look(k));
    let root = motion::root(col(), cx, false)
        .w_full()
        .h_full()
        .items_center()
        .fill(k.c.bg_base);
    let mut layer = Vec::new();
    let width = f32::from(SIZES[s.size].1);
    let mut sheet = col()
        .key("sheet")
        .w(width)
        .padding(m.space_32())
        .pt(0.0)
        .gap(m.space_24())
        .child(swatches(k));
    let mut stack = muxy_ui_next::OverlayStack::new(k, cx);
    for (title, section) in [
        ("Overlays", overlays::samples(s, &mut stack)),
        ("Picker", overlays::picker(s, &mut stack)),
        ("Forms", forms::samples(s, &mut stack)),
        ("Containers and lists", lists::samples(s, &mut stack)),
        ("Controls", controls(k)),
        ("Sizes and icons", sizes_and_icons(k)),
        ("Text input", inputs(s)),
        ("Status and shortcuts", indicators(k, cx)),
        (
            "Content states",
            col()
                .gap(m.space_8())
                .child(content(k, false))
                .child(content(k, true)),
        ),
    ] {
        sheet.push_child(
            col()
                .w_full()
                .gap(m.space_16())
                .child(Divider::horizontal().build(k))
                .child(muxy_ui_next::section(k, title, section)),
        );
    }
    let viewport = col()
        .key("samples")
        .w_full()
        .max_w(width)
        .grow(1.0)
        .flex_basis(0.0)
        .scroll_xy()
        .child(sheet)
        .scroll_bars_xy(k);
    stack.mount(
        root.child(header(s, &mut layer))
            .child(viewport)
            .children(layer),
    )
}

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    match (args.next(), args.next(), args.next()) {
        (None, None, None) => {
            let (w, h) = DEFAULT_WINDOW_SIZE;
            let mut spec = AppSpec::without_init("Muxy gallery", (w.into(), h.into()), gallery);
            spec.poll = Some(|s, now, tx| s.samples.notices.poll(now, tx));
            let app = spec.with_state(Gallery::new(THEMES_TO_RENDER[0], 0)?).modifier_keys();
            let handle = app.handle();
            let app = app.on_window(move |window| {
                let parent = (window.clone(), handle.clone());
                handle.update(move |s, _| s.samples.parent = Some(parent));
            });
            muxy_ui_next::in_window_popup_menus(app, |s, req, _| s.samples.popup = Some(req))
                .try_run()?;
            Ok(())
        }
        (Some(flag), Some(dir), None) if flag == "--render" => capture::render(Path::new(&dir)),
        (Some(flag), Some(dir), None) if flag == "--overlays" => {
            capture::overlays::<false>(Path::new(&dir))
        }
        (Some(flag), Some(dir), None) if flag == "--picker" => {
            capture::overlays::<true>(Path::new(&dir))
        }
        (Some(flag), Some(dir), None) if flag == "--forms" => capture::forms(Path::new(&dir)),
        (Some(flag), Some(dir), None) if flag == "--lists" => capture::lists(Path::new(&dir)),
        _ => Err(
            "Usage: gallery [--render DIRECTORY | --overlays DIRECTORY | --picker DIRECTORY | --forms DIRECTORY | --lists DIRECTORY]"
                .into(),
        ),
    }
}
