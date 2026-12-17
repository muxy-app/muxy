use super::{Cx, Desktop, El, Icon, Kit, Metrics, S, Step, Tour, Tx, col, theme, tr};
use muxy_ui_next::{
    motion::Token,
    theme::art::{
        DIM, EDGE, H, LINE, MUTED, W, WHITE, amber, band, bold, card, chip, cyan, dot, drawing,
        face, fg, green, indigo, ink, label, lights, link, mono, orchid, paper, pink, raised, rect,
        rule, shadow, shell, stack, strip, tile, tint, violet,
    },
};
use rune::{Color, Family, Path, RetainedRegion, Shape, ShapeGradient, Transition};
use std::{cell::Cell, f32::consts::TAU, time::Duration};

macro_rules! compose {
    ($container:expr; $($layer:expr),+ $(,)?) => { $container.children([$($layer),+]) };
}

mod keyboard;
mod workspaces;
#[derive(Default)]
pub(super) struct Art {
    region: RetainedRegion,
    running: Cell<bool>,
    pub(super) start: Option<f64>,
    elapsed: f32,
}
impl S {
    pub(crate) fn poll_art(&mut self, now: f64, tx: &mut Tx) {
        if let Some(tour) = &mut self.tour {
            let art = &mut tour.art;
            if art.running.get() && art.region.is_mounted() {
                art.elapsed =
                    Duration::from_secs_f64((now - *art.start.get_or_insert(now)).max(0.))
                        .as_secs_f32();
                art.region.invalidate();
                tx.wake_after(Duration::ZERO);
            }
        }
    }

    pub(super) fn scene(k: &Kit, cx: &Cx<Desktop>, tour: &Tour, width: f32, height: f32) -> El {
        let m = *k.ext::<Metrics>();
        let step = tour.step;
        let still = cx.is_reduced_motion();
        tour.art.running.set(!still && cx.window_focused());
        tour.art.region.invalidate();
        let host = tour
            .art
            .region
            .view("tour-frame", move |d: &Desktop, _| {
                let s = &d.model;
                let Some(tour) = &s.tour else { return col() };
                let t = if still {
                    [7.5, 5.5, 7.8, 3.2, 4.4, 5.4, 4.2, 2.4, 6.4][step as usize]
                } else {
                    tour.art.start.map_or(0., |_| tour.art.elapsed)
                };
                let art = match step {
                    Step::Welcome => welcome(t),
                    Step::Server => server(t),
                    Step::Projects => workspaces::projects(t, tour),
                    Step::Extensions => s.extension_art(t),
                    Step::Agents => workspaces::agents(t),
                    Step::Remote => remote(t),
                    Step::Mobile => s.mobile_art(t),
                    Step::Composer => s.composer_art(t),
                    Step::Shortcuts => s.shortcuts_art(t),
                };
                art.instant_changes()
                    .scale(m.multiplier())
                    .size(W, H)
                    .a11y_hidden()
            })
            .size(W, H)
            .center()
            .on_mount(|_: &mut Desktop, tx| tx.wake_after(Duration::ZERO));
        let scene = col()
            .key(format!("scene-{step:?}"))
            .transition(Transition::opacity())
            .child(host);
        col()
            .key("onboarding-art")
            .role("img")
            .label(description(step))
            .w(width * Metrics::ART_SHARE - m.space_12())
            .h(height - m.space_12())
            .mx(m.space_6())
            .my(m.space_6())
            .clip_rounded(m.space_10())
            .fill(theme::illustration())
            .center()
            .window_drag_only()
            .child(Token::Emphasized.apply(scene, cx))
    }
}
fn description(step: Step) -> std::borrow::Cow<'static, str> {
    match step {
        Step::Welcome => tr!("Muxy's logo above terminals running side by side."),
        Step::Server => {
            tr!(
                "The desktop app, terminal UI, command line, and phone all connected to one server."
            )
        }
        Step::Projects => tr!("A sidebar of projects with their worktrees."),
        Step::Extensions => tr!("File and Git panels sliding in beside a terminal."),
        Step::Agents => tr!("AI agents working, waiting for you, and done."),
        Step::Composer => tr!("The composer open over two terminals, with a prompt being written."),
        Step::Remote => tr!("This computer connected to remote servers over SSH."),
        Step::Mobile => tr!("A phone beside the code that pairs it."),
        Step::Shortcuts => tr!("Keys being pressed as a window splits and the palette opens."),
    }
}

fn units(i: usize) -> f32 {
    f32::from(u16::try_from(i).unwrap_or_default())
}
fn progress(t: f32, start: f32, length: f32) -> f32 {
    ((t - start) / length).clamp(0., 1.)
}
fn rise(t: f32, start: f32, length: f32) -> f32 {
    1. - (1. - progress(t, start, length)).powi(3)
}
fn ease(x: f32) -> f32 {
    if x < 0.5 {
        4. * x.powi(3)
    } else {
        1. - 4. * (1. - x).powi(3)
    }
}
fn span(t: f32, start: f32, end: f32, d: f32) -> f32 {
    ease(progress(t, start, d)) * (1. - ease(progress(t, end - d, d)))
}
fn wave(t: f32, period: f32) -> f32 {
    0.5 - 0.5 * (TAU * t / period).cos()
}
fn typed(line: &str, t: f32, at: f32, rate: f32) -> &str {
    let count = ((t - at) * rate).floor();
    let end = line
        .char_indices()
        .enumerate()
        .find(|(i, _)| units(*i) >= count);
    end.map_or(line, |(_, (i, _))| &line[..i])
}
fn cursor(t: f32, pt: f32) -> El {
    let blink = if wave(t, 1.1) > 0.5 { 1. } else { 0.25 };
    tile(pt * 0.6, pt * 1.2, 0., MUTED).opacity(blink)
}
fn window(x: f32, y: f32, w: f32, h: f32) -> El {
    let lights = lights().map(|c| dot(7., c));
    card(x, y, w, h).child(strip(4.).absolute(10., 9.).children(lights))
}
fn welcome(t: f32) -> El {
    let mut scene = col();
    let web = [
        ("VITE ready in 312 ms", green()),
        ("→ Local: localhost:5173", cyan()),
        ("page reload src/App.tsx", paper()),
    ];
    let tests = [
        ("Compiling muxy v2.1.0", paper()),
        ("Finished in 1.84s", green()),
        ("test result: ok. 128 passed", green()),
    ];
    let agent = [
        ("✻ Reading checkout.test.ts", violet()),
        ("✻ Fixing the failing test", violet()),
        ("✓ All tests pass", green()),
        ("Anything else?", paper()),
    ];
    let terminals = [
        ([26., 268., 222., 138.], "npm run dev", &web[..]),
        ([244., 248., 222., 138.], "cargo watch -x test", &tests[..]),
        ([112., 352., 268., 160.], "claude", &agent[..]),
    ];
    for (i, ([x, y, w, h], cmd, lines)) in terminals.into_iter().enumerate() {
        let title = cmd.split(" -").next().unwrap_or(cmd);
        let delay = units(i) * 0.12;
        let spread = rise(t, 0.4 + delay, 0.9);
        let x = x + (246. - w / 2. - x) * (1. - spread);
        let local = (t - 3.2 + delay * 10.).max(0.) % 8.5;
        let done = units(cmd.len()) / 20. + 0.25;
        let command = typed(cmd, local, 0.15, 20.);
        let prompt = compose!(strip(5.); mono(10., cyan(), "❯"), mono(10., paper(), command))
            .children((local < done).then(|| cursor(t, 10.)));
        let ending = 1. - progress(local, 8., 0.4);
        let mut screen = stack(3.).absolute(12., 28.).opacity(ending).child(prompt);
        for (j, &(s, c)) in lines.iter().enumerate() {
            let a = progress(local, done + 0.5 + units(j) * 0.85, 0.2);
            screen.push_child(mono(10., tint(c, 0.92), s).opacity(a));
        }
        if local >= done + 0.5 + units(lines.len()) * 0.85 {
            screen.push_child(cursor(t, 10.));
        }
        let enter = progress(t, 0.35 + delay, 0.45);
        let pane = window(x, 330. + (y - 330.) * spread, w, h).opacity(enter);
        scene.push_child(compose!(pane;
            band(0., 0., w, 25.).center().child(mono(9.5, DIM, title)), screen));
    }
    let mut logo = Shape::new();
    for (x, at, angle, from, to) in [
        (220.44, 0.05, 135_f32, cyan(), indigo()),
        (449.32, 0.28, 45., pink(), violet()),
    ] {
        let a = rise(t, at, 0.75);
        let corners = [
            [0., 186.07],
            [354.24, 512.],
            [0., 837.93],
            [0., 696.22],
            [198.38, 512.],
            [0., 327.78],
        ];
        let points = corners.map(|[u, v]| [166. + (x + u) / 6.4 - 35.2 * (1. - a), 58. + v / 6.4]);
        let fill = ShapeGradient::linear_angle(
            angle.to_radians(),
            [(0., tint(from, a)), (1., tint(to, a))],
        );
        logo = logo.fill_gradient(points, fill);
    }
    scene.child(drawing(logo))
}
const M: Metrics = Metrics::new(1.);
fn packet([x, y]: [f32; 2], r: f32, c: Color) -> El {
    let mut group = col().absolute(0., 0.);
    for (size, ink) in [(r * 2.4, tint(c, c.a * 0.22)), (r, c)] {
        group.push_child(dot(2. * size, ink).absolute(x - size, y - size));
    }
    group
}
fn caption(y: f32, a: f32, c: Color, s: impl Into<String>) -> El {
    let pill = chip(28., 13., 14., tint(ink(), 0.72))
        .border(EDGE, LINE)
        .border_layout()
        .child(label(11., c, s));
    band(0., y, W, 28.).center().opacity(a).child(pill)
}
fn server(t: f32) -> El {
    let closed = span(t % 11., 4.2, 9.2, 0.45);
    let mut scene = col();
    for offset in [0., 1. / 3., 2. / 3.] {
        let p = (t / 3.6 + offset) % 1.;
        let r = 70. + 110. * p;
        let edge = tint(violet(), (1. - p) * 0.2);
        scene.push_child(
            rect(246. - r, 244. - r, r * 2., r * 2.)
                .radius(r)
                .border(EDGE, edge),
        );
    }
    let clients = [
        (Icon::AppWindow, cyan(), tr!("Desktop app")),
        (Icon::Terminal, violet(), tr!("Terminal UI")),
        (Icon::Code, orchid(), tr!("muxy command")),
        (Icon::Tower, pink(), tr!("Phone")),
    ];
    for (i, (icon, c, title)) in clients.into_iter().enumerate() {
        let left = i % 2 == 0;
        let [x, from, to] = if left {
            [26., 138., 171.]
        } else {
            [354., 354., 321.]
        };
        let (y, end) = if i < 2 { (58., 214.) } else { (366., 274.) };
        let quiet = if i == 0 { closed } else { 0. };
        let stroke = tint(c, 0.42 - 0.32 * quiet);
        let (wire, at) = link(
            [from, y + 33.],
            [to, end],
            (to - from) * 0.55,
            stroke,
            1.4,
            0.,
            1.,
        );
        scene.push_child(wire);
        for phase in [0., 0.5] {
            let p = (t * 0.42 + units(i) * 0.27 + phase) % 1.;
            let along = if left { p } else { 1. - p };
            scene.push_child(packet(at(along), 2.4, tint(c, 1. - quiet)));
        }
        let visible = 1. - 0.55 * quiet;
        let client = card(x, y, 112., 66.)
            .center()
            .gap(M.space_6())
            .children([icon.glyph(17., c), label(10., tint(paper(), 0.88), title)]);
        scene.push_child(client.opacity(visible));
    }
    let badge =
        tile(52., 18., 9., amber())
            .absolute(94., 49.)
            .child(label(9.5, ink(), tr!("Closed")));
    let sessions = [
        ("claude", 3.1, 0.),
        ("npm dev", 2.3, 1.2),
        ("zsh", 4.4, 2.6),
    ];
    let title = Metrics::semibold(face(11.5).family(Family::SystemMono));
    let rim = tint(violet(), 0.5);
    let hub = card(171., 180., 150., 128.)
        .fill(raised())
        .border(EDGE, rim)
        .gap(M.space_7())
        .padding(M.space_11())
        .child(bold(11.5, "muxy-server").font(title))
        .child(col().h(EDGE).fill(LINE))
        .children(sessions.map(|(name, period, phase)| {
            let level = 14. + 38. * wave(t + phase, period);
            let bar = tile(level, 3., 1.5, tint(cyan(), 0.75));
            compose!(strip(6.); dot(5.,green()),mono(9.5,MUTED,name).w(M.picker_top()),bar)
        }))
        .child(label(9., DIM, tr!("Always running")));
    let show = progress(closed, 0.4, 0.4);
    compose!(scene; badge.opacity(show), hub,
        caption(470., 1.-closed, MUTED, tr!("Every app is a client of the same server.")),
        caption(470., closed, green(), tr!("App closed. Your terminals keep running.")))
}
fn letter(side: f32, c: Color, s: &str) -> El {
    tile(side, side, side * 0.26, c).child(label(side * 0.58, WHITE, s))
}

fn remote(t: f32) -> El {
    let reach = rise(t, 0.3, 0.9);
    let shown = progress(reach, 0.6, 0.4);
    let locked = progress(reach, 0.8, 0.2);
    let outage = span(t % 12., 6.4, 9.2, 0.35);
    let dropped = outage > 0.5;
    let mut scene = col();
    for (name, y, speed, color, offline) in [
        ("devbox", 68., 0.32, cyan(), 0.),
        ("prod-1", 172., 0.27, violet(), outage),
    ] {
        let (status, c, dash, wire) = if offline > 0.5 {
            (tr!("Reconnecting…"), amber(), 4., amber())
        } else {
            (tr!("Connected"), green(), 0., color)
        };
        let stroke = tint(wire, 0.55);
        let (line, at) = link(
            [172., 154.],
            [322., y + 32.],
            (322. - 172.) * 0.55,
            stroke,
            1.5,
            dash,
            reach,
        );
        scene.push_child(line);
        if reach >= 1. {
            for offset in [0., 0.33, 0.66] {
                let phase = (t * speed + offset) % 1.;
                scene.push_child(packet(at(phase), 2.3, tint(color, 1. - offline)));
            }
        }
        let lock = chip(16., 5., 8., raised())
            .border(EDGE, LINE)
            .border_layout()
            .child(label(8., MUTED, "SSH"));
        let [x, y_mid] = at(0.5);
        scene.push_child(lock.absolute(x - 15., y_mid - 8.).opacity(locked));
        let info = compose!(col(); bold(11., name), label(9., c, status));
        scene.push_child(compose!(card(322., y, 130., 64.).opacity(shown);
            compose!(band(11., 0., 118., 64.).gap(M.space_10()); Icon::Network.glyph(18., violet()), info)));
    }
    let laptop = compose!(card(40., 108., 132., 92.).center().gap(M.space_7());
        Icon::AppWindow.glyph(22., cyan()), label(11., fg(0.95), tr!("Local Server")));
    let mut list = compose!(card(72., 276., 348., 172.);
        label(10., DIM, tr!("All Projects")).absolute(12., 10.), rule(0., 33., 348., 1.));
    let rows = [
        ("muxy", "M", indigo(), ""),
        ("api", "A", orchid(), "devbox"),
        ("infra", "I", pink(), "prod-1"),
    ];
    for (i, (name, initial, color, host)) in rows.into_iter().enumerate() {
        let slide = rise(t, 1.2 + units(i) * 0.22, 0.5);
        let inactive = i == 2 && dropped;
        let a = slide * if inactive { 0.55 } else { 1. };
        let chip = if host.is_empty() {
            label(9.5, DIM, tr!("Local Server"))
        } else {
            compose!(chip(20., 8., 10., tint(WHITE, 0.07)).gap(M.space_5());
                dot(5., if inactive { amber() } else { green() }), label(9.5, MUTED, host))
        };
        let inset = 16. * (1. - slide);
        let row = band(12. + inset, 34. + units(i) * 46., 322. - inset, 46.).opacity(a);
        list.push_child(compose!(row.gap(M.space_10());
            letter(22., color, initial), label(11.5, fg(0.96), name).grow(1.), chip));
    }
    compose!(scene; laptop, list,
        caption(470., 1.-outage, MUTED, tr!("Remote projects sit beside your local ones.")),
        caption(470., outage, amber(), tr!("Connection lost. Its terminals keep running.")))
}

impl S {
    fn mobile_art(&self, t: f32) -> El {
        let code = self.phone.code(M);
        let paired = &self.phone.paired;
        let live = paired.is_some() || code.is_some();
        let color = if paired.is_some() { green() } else { violet() };
        let (stroke, dash) = if live { (0.5, 0.) } else { (0.18, 3.) };
        let (wire, at) = link(
            [252., 284.],
            [216., 284.],
            -22.,
            tint(color, stroke),
            1.4,
            dash,
            1.,
        );
        let mut scene = col().child(wire);
        if live {
            for offset in [0., 0.5] {
                scene.push_child(packet(at((t * 0.5 + offset) % 1.), 2.3, color));
            }
        }
        if let Some(name) = paired {
            let rim = tint(green(), 0.5);
            let done = card(252., 182., 204., 204.)
                .border(EDGE, rim)
                .center()
                .gap(M.space_10());
            scene.push_child(compose!(done;
                Icon::CircleCheck.glyph(44., green()), bold(13., tr!("Paired")),
                label(11., MUTED, name).max_w(M.floating_min_height()).truncate()));
        } else {
            let (slot, caption) = if let Some(code) = code {
                (
                    code.absolute(256., 186.).clip_rounded(M.space_8()),
                    tr!("Scan with the Muxy app"),
                )
            } else {
                (scanner(t), tr!("No cloud, no account"))
            };
            scene.push_child(slot);
            scene.push_child(
                band(232., 398., 244., 18.)
                    .center()
                    .child(label(10.5, MUTED, caption)),
            );
        }
        scene.child(phone(t))
    }
}
fn scanner(t: f32) -> El {
    let mut corners = Shape::new();
    let stroke = tint(violet(), 0.8);
    for (x, dx) in [(252., 22.), (456., -22.)] {
        for (y, dy) in [(182., 22.), (386., -22.)] {
            corners = corners.stroke([[x + dx, y], [x, y], [x, y + dy]], M.space_2(), stroke);
        }
    }
    let y = 192. + ease(t % 2.8 / 2.8) * 182.;
    let beam = tile(184., 2., 1., tint(cyan(), 0.8)).absolute(262., y);
    compose!(col(); drawing(corners), beam.box_shadow(shadow(0., 14., 0., tint(cyan(), 0.55))),
        compose!(rect(252., 182., 204., 204.).center().gap(M.space_8());
            Icon::Grid.glyph(30., tint(WHITE, 0.3)), label(10.5, DIM, tr!("Your code appears here"))))
}
fn phone(t: f32) -> El {
    let enter = rise(t, 0.1, 0.7);
    let local = t % 10.;
    let flash = span(rise(local, 3.2, 0.2), 0., 1., 0.5);
    let (status, action, c, rim, bg) = if local >= 3.4 {
        (
            tr!("Working"),
            tr!("Allowed"),
            cyan(),
            tint(cyan(), 0.35),
            tint(cyan(), 0.16),
        )
    } else {
        (
            tr!("Waiting for you"),
            tr!("Allow"),
            amber(),
            tint(amber(), 0.45),
            tint(violet(), 0.75 + flash * 0.25),
        )
    };
    let edge = tint(WHITE, 0.2);
    let case = rect(40., 126. - 20. * enter, 176., 356.)
        .opacity(enter)
        .fill(shell())
        .border(M.space_2(), edge);
    let prompt = rect(10., 55., 138., 89.)
        .fill(raised())
        .radius(M.space_10())
        .border(EDGE, rim);
    let agent = Icon::Claude.sized(11., Icon::Claude.brand(WHITE));
    let output = progress(local, 3.6, 0.3) * (1. - progress(local, 9.5, 0.4));
    let mut log = stack(4.).absolute(10., 157.).opacity(output).child(mono(
        9.,
        fg(0.82),
        typed("❯ npm test", local, 3.8, 18.),
    ));
    for (at, s, c) in [
        (4.8, "running 128 tests", DIM),
        (5.8, "checkout ✓", DIM),
        (6.6, "128 passed", green()),
    ] {
        if local > at {
            log.push_child(mono(9., c, s));
        }
    }
    let screen = tile(158., 338., 24., ink()).absolute(9., 9.);
    compose!(case.radius(M.space_30());
        compose!(screen;
            bold(11.5, "muxy").absolute(10., 30.), dot(6., green()).absolute(142., 35.),
            compose!(prompt; compose!(strip(5.).absolute(10., 10.); agent, label(9.5, c, status)),
                label(10., fg(0.9), tr!("Run the test suite?")).absolute(10., 30.),
                tile(118., 24., 6., bg).absolute(10., 51.).child(label(10., WHITE, action))),
            log.children((local>6.6).then(||cursor(t, 9.)))),
        tile(48., 13., 7., shell()).absolute(64., 13.))
}

#[cfg(test)]
#[test]
fn reveal_preserves_multibyte_characters() {
    let line = "hé🌏";
    assert_eq!(typed(line, 0., 1., 10.), "");
    assert_eq!(typed(line, 1.2, 1., 10.), "hé");
    assert_eq!(typed(line, 5., 1., 10.), line);
}
