use std::{env, error::Error, fs::File, io::Write, path::PathBuf};

use muxy_ui_next::{
    motion::{self, Token},
    theme::{ColorScheme, Metrics},
    tr,
};
use rune::{
    Cx, El, Env, Runtime, Transition, col, el,
    render::{Gpu, Offscreen, Renderer, write_png},
    row, text,
};
use rune_kit::{Button, Kit};

const SIZE: (u16, u16) = (780, 364);
const STEP_MS: u16 = 5;
const END_MS: u16 = 360;

struct Sample {
    kit: Kit,
    token: Token,
    reduced: bool,
    visible: bool,
}

fn sample(s: &Sample, cx: &mut Cx<Sample>) -> El {
    let root = motion::root(col(), cx, s.reduced).w_full().h_full();
    if !s.visible {
        return root;
    }
    let mut tile = Button::new(tr!("Projects")).build(&s.kit).key("tile");
    if s.token != Token::Quick {
        let slide = Transition::offset(s.kit.ext::<Metrics>().space_32(), 0.0);
        tile = tile.transition(slide.combined(Transition::opacity()));
    }
    root.child(s.token.apply(tile, cx))
}

struct Strip {
    name: &'static str,
    frames: Vec<f32>,
    settled: u16,
}

fn measure(
    name: &'static str,
    token: Token,
    reduced: bool,
    log: &mut File,
) -> Result<Strip, Box<dyn Error>> {
    let s = Sample {
        kit: ColorScheme::default().kit(Metrics::new(1.0)),
        token,
        reduced,
        visible: false,
    };
    let (w, h) = SIZE;
    let mut rt = Runtime::new(s, sample, (w.into(), h.into()), Env::default());
    rt.set_system_reduced_motion(false);
    rt.frame(0.0);
    rt.update(|s, tx| {
        s.visible = true;
        tx.animated();
    });
    let mut frames = Vec::new();
    let mut settled = None;
    for ms in (0..=END_MS).step_by(STEP_MS.into()) {
        let time = f32::from(ms) / 1000.0;
        rt.frame(f64::from(time) - rt.clock());
        let (rect, opacity) = rt.presented("tile").ok_or("Missing tile")?;
        writeln!(log, "{name},{ms},{},{opacity},{}", rect[0], rt.animating())?;
        frames.push(opacity);
        if !rt.animating() {
            settled.get_or_insert(ms);
        }
    }
    Ok(Strip {
        name,
        frames,
        settled: settled.ok_or("Still animating")?,
    })
}

fn plot((k, strips): &(Kit, Vec<Strip>), _: &mut Cx<(Kit, Vec<Strip>)>) -> El {
    let m = k.ext::<Metrics>();
    let c = k.c;
    let mut chart = col()
        .w_full()
        .h_full()
        .fill(c.bg_base)
        .padding(m.space_24())
        .gap(m.space_16())
        .child(
            text("Opacity per frame")
                .font(m.heading())
                .color(c.text_base),
        )
        .child(
            text(format!("{STEP_MS} ms per bar    ·    0 to {END_MS} ms    ·    Green marks the first idle frame"))
                .font(k.ty.body)
                .color(c.text_muted),
        );
    let height = m.space_32() + m.space_16();
    for strip in strips {
        let mut bars = row().gap(m.space_2()).h(height).items_end();
        for (&value, ms) in strip.frames.iter().zip((0..).step_by(STEP_MS.into())) {
            let ink = match ms.cmp(&strip.settled) {
                std::cmp::Ordering::Less => c.text_accent,
                std::cmp::Ordering::Equal => c.success.fg,
                std::cmp::Ordering::Greater => c.border_strong,
            };
            bars = bars.child(el().w(m.space_6()).h(height * value).fill(ink));
        }
        let label = col()
            .grow(1.0)
            .child(text(strip.name).font(m.title()).color(c.text_base))
            .child(
                text(format!("{} ms", strip.settled))
                    .font(k.ty.mono)
                    .color(c.text_muted),
            );
        chart = chart.child(row().w_full().center_y().child(label).child(bars));
    }
    chart
}

fn main() -> Result<(), Box<dyn Error>> {
    let dir = PathBuf::from(env::args_os().nth(1).ok_or("Pass an output directory")?);
    let mut log = File::create(dir.join("motion.csv"))?;
    writeln!(log, "token,ms,x,opacity,animating")?;
    let strips = vec![
        measure("Quick", Token::Quick, false, &mut log)?,
        measure("Standard", Token::Standard, false, &mut log)?,
        measure("Emphasized", Token::Emphasized, false, &mut log)?,
        measure("Reduced", Token::Standard, true, &mut log)?,
    ];
    let kit = ColorScheme::default().kit(Metrics::new(1.0));
    let (w, h) = SIZE;
    let mut rt = Runtime::new((kit, strips), plot, (w.into(), h.into()), Env::default());
    rt.frame(0.0);
    let gpu = Gpu::try_new(Gpu::instance(), None)?;
    let target = Offscreen::new(&gpu.device, w.into(), h.into());
    let mut renderer = Renderer::new(&gpu.device, target.format());
    renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut rt);
    write_png(
        &dir.join("motion.png"),
        target.width,
        target.height,
        &target.read(&gpu.device),
    )?;
    Ok(())
}
