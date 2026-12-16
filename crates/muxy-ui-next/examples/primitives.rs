use std::{env, path::PathBuf};

use muxy_ui_next::{
    Button, ButtonKind, Icon, Size, State, Text, checkbox, motion, segmented,
    theme::{ColorScheme, Metrics, THEMES},
    toggle,
};
use rune::{
    Cx, El, Env, Runtime, col,
    render::{Gpu, Offscreen, Renderer, write_png},
    row,
};
use rune_kit::Kit;

const CAPTURE_SIZE: (u16, u16) = (1040, 612);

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
                |_: &mut Kit, _, _| {},
            ),
        ];
        for (column, cell) in columns.iter_mut().zip(cells) {
            column.push_child(row().center_y().h(m.space_32()).child(cell));
        }
    }
    row().gap(m.space_24()).children(columns)
}

fn primitives(k: &Kit, cx: &mut Cx<Kit>) -> El {
    cx.help_look(muxy_ui_next::help_look(k));
    let c = k.c;
    let m = k.ext::<Metrics>();
    let root = motion::root(col(), cx, false)
        .w_full()
        .h_full()
        .fill(c.bg_base)
        .padding(m.space_32())
        .gap(m.space_32());
    let mut type_scale = row().center_y().gap(m.space_24());
    for style in [
        Text::Display,
        Text::Heading,
        Text::Title,
        Text::Body,
        Text::Label,
        Text::Caption,
    ] {
        type_scale = type_scale.child(style.truncated(k, format!("{style:?}")));
    }
    let path = Text::Mono
        .truncated(k, "~/Projects/muxy/crates/muxy-ui-next/src/controls.rs")
        .w(m.space_32() * 7.0)
        .color(c.text_muted)
        .key("path");
    let mut sizes = row().gap(m.space_16()).center_y();
    for size in [Size::Compact, Size::Default, Size::Large] {
        let button = Button::new(ButtonKind::Secondary, format!("{size:?}"))
            .size(size)
            .icon(Icon::Terminal);
        sizes = sizes
            .child(button.build(k))
            .child(Icon::Folder.build(k, size, c.text_accent));
    }
    let settings = Button::icon_only(ButtonKind::Primary, Icon::Settings, "Settings")
        .build(k)
        .key("settings");
    let mut icons = col().gap(m.space_16());
    for group in Icon::ALL.chunks(31) {
        icons = icons.child(
            row().gap(m.space_16()).children(
                group
                    .iter()
                    .map(|icon| icon.build(k, Size::Default, c.text_base)),
            ),
        );
    }
    root.child(type_scale.child(path))
        .child(controls(k))
        .child(sizes.child(settings))
        .child(icons)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = PathBuf::from(env::args_os().nth(1).ok_or("Pass a PNG output directory")?);
    let gpu = Gpu::try_new(Gpu::instance(), None)?;
    let (w, h) = CAPTURE_SIZE;
    let target = Offscreen::new(&gpu.device, w.into(), h.into());
    let mut renderer = Renderer::new(&gpu.device, target.format());
    for (name, file) in [("Muxy", "dark.png"), ("Muxy Light", "light.png")] {
        let (_, source) = THEMES
            .iter()
            .find(|(theme, _)| *theme == name)
            .ok_or(name)?;
        let kit = ColorScheme::parse(source).kit(Metrics::new(1.0));
        let env = Env::new(kit.dark, 1.0);
        let mut rt = Runtime::new(kit, primitives, (w.into(), h.into()), env);
        rt.frame(0.0);
        let target_key = if rt.state.dark { "path" } else { "settings" };
        let (x, y) = rt.find(target_key).ok_or(target_key)?;
        rt.pointer_move(x, y);
        rt.frame(1.0);
        rt.frame(0.25);
        renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut rt);
        write_png(
            &dir.join(file),
            target.width,
            target.height,
            &target.read(&gpu.device),
        )?;
    }
    Ok(())
}
