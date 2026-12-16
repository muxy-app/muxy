use std::{env, path::PathBuf};

use muxy_ui_next::theme::{ColorScheme, Colors, Metrics, THEMES};
use rune::{
    Color, Cx, El, Env, Runtime, col, el,
    render::{Gpu, Offscreen, Renderer, write_png},
    row, text,
};
use rune_kit::Kit;

const CAPTURE_SIZE: (u16, u16) = (864, 440);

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

fn swatches((name, k): &(&'static str, Kit), _: &mut Cx<(&'static str, Kit)>) -> El {
    let c = k.c;
    let m = k.ext::<Metrics>();
    let group = |heading: &'static str| {
        col()
            .grow(1.0)
            .gap(m.space_12())
            .child(text(heading).font(m.title()).color(c.text_base))
    };
    let palette = |heading, roles: [(&'static str, Color); 6]| {
        group(heading).children(roles.map(|(role, color)| swatch(k, role, color)))
    };
    let surfaces = palette(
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
    let content = palette(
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
    let states = palette(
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
    for (role, style) in [
        ("Caption", k.ty.small),
        ("Label", k.ty.text_xsmall_medium),
        ("Body", k.ty.body),
        ("Title", m.title()),
        ("Heading", m.heading()),
        ("Display", m.display()),
    ] {
        let label = text(format!("{} / {}", style.size, style.weight))
            .font(k.ty.mono)
            .color(c.text_muted);
        types = types.child(
            row()
                .center_y()
                .gap(m.space_16())
                .h(k.ty.ui_medium.line_px() + k.ty.mono.line_px())
                .child(label)
                .child(text(role).font(style).color(c.text_base)),
        );
    }
    col()
        .instant_changes()
        .w_full()
        .h_full()
        .fill(c.bg_base)
        .padding(m.space_32())
        .gap(m.space_24())
        .child(text(*name).font(m.display()).color(c.text_base))
        .child(
            row()
                .w_full()
                .gap(m.space_24())
                .children([surfaces, content, states, types]),
        )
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
        let mut rt = Runtime::new((name, kit), swatches, (w.into(), h.into()), env);
        rt.frame(0.0);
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
