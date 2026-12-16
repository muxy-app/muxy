use std::{fs, io::Write, path::Path};

use muxy_ui_next::{
    Button, ButtonKind, Text,
    motion::{self, Token},
    theme::Metrics,
};
use rune::{
    Align, Cx, El, Env, Key, KeyEvent, Mods, Pixels, Runtime, Side, Transition, col, el,
    render::{Gpu, Offscreen, Renderer, write_png},
    row,
};
use rune_kit::{Kit, popover};

use super::{Gallery, Result, SIZES, THEMES_TO_RENDER, gallery, overlays};
use Action::{Enter, Exit, Focus, Hover, Press};

fn snapshots<'a, S: 'static>(
    gpu: &'a Gpu,
    dir: &'a Path,
    w: u16,
    h: u16,
) -> impl FnMut(&mut Runtime<S>, &str) -> Result<()> + 'a {
    let target = Offscreen::new(&gpu.device, w.into(), h.into());
    let mut renderer = Renderer::new(&gpu.device, target.format());
    move |rt, name| {
        renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, rt);
        write_png(
            &dir.join(format!("{name}.png")),
            w.into(),
            h.into(),
            &target.read(&gpu.device),
        )?;
        Ok(())
    }
}

fn runtime(
    theme: &str,
    i: usize,
    h: u16,
    view: fn(&Gallery, &mut Cx<Gallery>) -> El,
) -> Result<Runtime<Gallery>> {
    let state = Gallery::new(theme, i)?;
    let env = Env::new(state.kit.dark, 1.0);
    let mut rt = Runtime::new(state, view, (SIZES[i].1.into(), h.into()), env);
    rt.poll = Some(|s, now, tx| s.samples.notices.poll(now, tx));
    rt.frame(0.0);
    Ok(rt)
}

fn full(name: &str, i: usize) -> Result<(Runtime<Gallery>, u16)> {
    let w = SIZES[i].1;
    let mut rt = runtime(name, i, super::DEFAULT_WINDOW_SIZE.1, gallery)?;
    let (rect, _) = rt.presented("sheet").ok_or("Missing gallery")?;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let h = (rect[1] + rect[3]).ceil() as u16;
    rt.set_viewport((w.into(), h.into()), 1.0);
    rt.frame(0.0);
    rt.update(|_, tx| tx.focus("Selection", false));
    rt.frame(0.0);
    rt.frame(0.25);
    Ok((rt, h))
}

pub(super) fn render(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    let gpu = Gpu::try_new(Gpu::instance(), None)?;
    for (i, (scale, w)) in SIZES.into_iter().enumerate() {
        for name in THEMES_TO_RENDER {
            let (mut rt, h) = full(name, i)?;
            let slug = name.to_lowercase().replace(' ', "-");
            snapshots(&gpu, dir, w, h)(&mut rt, &format!("{slug}-{scale:?}"))?;
        }
    }
    strips(dir, &gpu)
}

const FRAME_WIDTH: u16 = 112;
const TIMES: [u16; 9] = [0, 15, 30, 45, 60, 90, 120, 180, 220];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Hover,
    Press,
    Focus,
    Enter,
    Exit,
}

fn sample((k, open): &(Kit, bool), cx: &mut Cx<(Kit, bool)>) -> El {
    let m = k.ext::<Metrics>();
    let root = motion::root(col(), cx, false)
        .w_full()
        .h_full()
        .items_center()
        .pt(m.space_12())
        .fill(k.c.bg_base)
        .child(
            Button::new(ButtonKind::Primary, "Projects")
                .build(k)
                .key("button")
                .on_press(|_: &mut (Kit, bool)| {}),
        );
    if !open {
        return root;
    }
    let body = col()
        .padding(m.space_12())
        .child(Text::Body.truncated(k, "New tab"));
    let popup = popover::raised(k, body, k.radius.md)
        .key("popover")
        .anchored("button", Side::Bottom, Align::Center, m.space_8())
        .transition(Transition::offset(0.0, m.space_4()).combined(Transition::opacity()));
    root.child(Token::Standard.apply(popup, cx))
}

struct Strip {
    action: Action,
    frames: Vec<Pixels>,
    settled: u16,
}

fn measure(k: &Kit, action: Action, gpu: &Gpu, log: &mut fs::File) -> Result<Strip> {
    let overlay = matches!(action, Enter | Exit);
    let (width, height) = (FRAME_WIDTH, if overlay { 104u16 } else { 52 });
    let size = (width.into(), height.into());
    let state = (k.clone(), action == Exit);
    let mut rt = Runtime::new(state, sample, size, Env::default());
    rt.set_system_reduced_motion(false);
    rt.set_tab_visits_controls(true);
    rt.frame(0.0);
    let (x, y) = rt.find("button").ok_or("Missing button")?;
    match action {
        Hover => rt.pointer_move(x, y),
        Press => {
            rt.pointer_move(x, y);
            rt.frame(0.0);
            rt.frame(0.25);
            rt.pointer_down(x, y);
        }
        Focus => {
            rt.key(KeyEvent {
                key: Key::Tab,
                mods: Mods::default(),
            });
        }
        Enter | Exit => rt.update(|(_, open), tx| {
            *open = !*open;
            tx.animated();
        }),
    }
    let target = Offscreen::new(&gpu.device, width.into(), height.into());
    let mut renderer = Renderer::new(&gpu.device, target.format());
    let mut frames = Vec::new();
    let mut settled = None;
    let start = rt.clock();
    for ms in (0..=360u16).step_by(5) {
        rt.frame(start + f64::from(f32::from(ms) / 1000.0) - rt.clock());
        let button = rt.find_by_role("button", "Projects")?;
        let (rect, alpha) = rt.presented("popover").unwrap_or_default();
        let y = rect[1];
        let active = rt.animating();
        writeln!(
            log,
            "{action:?},{ms},{},{},{},{y},{alpha},{active}",
            button.hover, button.press, button.focus_visible
        )?;
        if TIMES.contains(&ms) {
            renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut rt);
            let pixels = target.read(&gpu.device);
            frames.push(Pixels::from_rgba(width.into(), height.into(), pixels));
        }
        if !active {
            settled.get_or_insert(ms);
        }
    }
    Ok(Strip {
        action,
        frames,
        settled: settled.ok_or("Still animating")?,
    })
}

fn plot((k, strips): &(Kit, Vec<Strip>), _: &mut Cx<(Kit, Vec<Strip>)>) -> El {
    let m = k.ext::<Metrics>();
    let w = f32::from(FRAME_WIDTH);
    let mut header = row().child(Text::Heading.truncated(k, "Motion").grow(1.0));
    for ms in TIMES {
        let time = Text::Mono.truncated(k, format!("{ms} ms"));
        header.push_child(row().center().w(w).child(time));
    }
    let mut chart = col()
        .w_full()
        .h_full()
        .padding(m.space_24())
        .gap(m.space_8())
        .fill(k.c.bg_base)
        .child(header);
    for strip in strips {
        let token = match strip.action {
            Enter | Exit => "standard",
            _ => "quick",
        };
        let duration = format!("{token} · {} ms", strip.settled);
        let label = col()
            .grow(1.0)
            .gap(m.space_4())
            .child(Text::Title.truncated(k, format!("{:?}", strip.action)))
            .child(Text::Label.truncated(k, duration).color(k.c.text_muted));
        let frames = strip.frames.iter().map(|p| el().w(w).pixels(p));
        chart.push_child(row().center_y().child(label).children(frames));
    }
    chart
}

fn strips(dir: &Path, gpu: &Gpu) -> Result<()> {
    let mut log = fs::File::create(dir.join("motion.csv"))?;
    writeln!(
        log,
        "action,ms,hover,press,focus_visible,y,opacity,animating"
    )?;
    let (_, kit) = super::palette("Muxy", 0).ok_or("Theme missing")?;
    let strips = [Hover, Press, Focus, Enter, Exit]
        .into_iter()
        .map(|a| measure(&kit, a, gpu, &mut log))
        .collect::<Result<_>>()?;
    let (w, h) = (1200u16, 476u16);
    let mut rt = Runtime::new((kit, strips), plot, (w.into(), h.into()), Env::default());
    rt.frame(0.0);
    snapshots(gpu, dir, w, h)(&mut rt, "motion")
}

pub(super) fn kit(dir: &Path, flag: &str) -> Result<()> {
    let gpu = Gpu::try_new(Gpu::instance(), None)?;
    let themes = if flag == "--kit" {
        &THEMES_TO_RENDER[..2]
    } else {
        &THEMES_TO_RENDER[..1]
    };
    for &theme in themes {
        let path = if flag == "--kit" {
            dir.join(theme.to_lowercase().replace(' ', "-"))
        } else {
            dir.to_owned()
        };
        fs::create_dir_all(&path)?;
        scenes(theme, flag, |w, h| snapshots(&gpu, &path, w, h))?;
    }
    Ok(())
}

fn scenes<F>(theme: &str, flag: &str, capture: impl Fn(u16, u16) -> F) -> Result<()>
where
    F: FnMut(&mut Runtime<Gallery>, &str) -> Result<()>,
{
    let w = SIZES[0].1;
    if flag == "--kit" {
        let (mut rt, h) = full(theme, 0)?;
        capture(w, h)(&mut rt, "Gallery")?;
        let h = super::DEFAULT_WINDOW_SIZE.1;
        let mut rt = runtime(theme, 0, h, gallery)?;
        rt.click("theme-trigger");
        rt.frame(0.0);
        rt.frame(0.35);
        capture(w, h)(&mut rt, "Theme")?;
    }
    for picker in [false, true] {
        let part = if picker { "--picker" } else { "--overlays" };
        if flag == "--kit" || flag == part {
            let h = super::DEFAULT_WINDOW_SIZE.1 * 3 / 4;
            overlays(theme, picker, h, || capture(w, h))?;
        }
    }
    if matches!(flag, "--kit" | "--forms") {
        let h = super::DEFAULT_WINDOW_SIZE.1 / 2;
        forms(theme, h, capture(w, h))?;
    }
    Ok(())
}

fn overlays<F>(theme: &str, picker: bool, h: u16, snapshots: impl Fn() -> F) -> Result<()>
where
    F: FnMut(&mut Runtime<Gallery>, &str) -> Result<()>,
{
    let keys: &[&str] = if picker {
        &["Projects", "Loading", "Error"]
    } else {
        &[
            "Below",
            "Above",
            "Left",
            "Menu",
            "Right-click",
            "Tooltip",
            "Toasts",
            "Alert",
            "Confirm",
            "Danger",
            "Form",
            "System",
        ]
    };
    for &key in keys {
        let mut capture = snapshots();
        let mut rt = runtime(
            theme,
            0,
            h,
            if picker {
                |s, cx| overlays::preview(s, cx, overlays::picker, false)
            } else {
                |s, cx| overlays::preview(s, cx, overlays::samples, true)
            },
        )?;
        if key == "Tooltip" {
            rt.update(|_, tx| tx.focus("Tooltip", true));
        } else if key == "Right-click" {
            let (x, y) = rt.find(key).ok_or("Missing context trigger")?;
            rt.secondary_down(x, y);
            rt.secondary_up(x, y);
        } else {
            rt.click(key);
        }
        if key == "Menu" {
            rt.frame(0.0);
            for key in [Key::Home, Key::Down, Key::Right] {
                rt.key(KeyEvent {
                    key,
                    mods: Mods::default(),
                });
                rt.frame(0.0);
            }
        }
        rt.frame(0.0);
        rt.frame(0.35);
        capture(&mut rt, key)?;
        if key == "Projects" {
            rt.key(Key::Enter.into());
            rt.key(Key::Down.into());
            rt.key(Key::Enter.into());
            rt.frame(0.0);
            rt.frame(0.35);
            capture(&mut rt, "Selected")?;
            for (query, name) in [("mx", "Matches"), ("z", "Empty")] {
                rt.paste(query);
                rt.frame(0.0);
                rt.frame(0.35);
                capture(&mut rt, name)?;
            }
        }
        if key == "Toasts" {
            rt.frame(motion::NOTICE_TIMEOUT.as_secs_f64());
            rt.frame(0.35);
            rt.click_by_role("button", "Retry");
            rt.frame(0.0);
            rt.frame(0.35);
            capture(&mut rt, "Retry")?;
        }
    }
    Ok(())
}

fn forms(
    theme: &str,
    h: u16,
    mut capture: impl FnMut(&mut Runtime<Gallery>, &str) -> Result<()>,
) -> Result<()> {
    let mut rt = runtime(theme, 0, h, |s, cx| {
        overlays::preview(s, cx, super::forms::samples, false)
    })?;
    capture(&mut rt, "Forms")?;
    rt.click("profile");
    rt.paste("Development");
    rt.frame(0.0);
    rt.click("Configuration files");
    rt.resolve_file_dialog_files(Some(vec!["shell.json".into(), "theme.json".into()]))?;
    rt.frame(0.0);
    rt.click("Working directory");
    rt.resolve_file_dialog(Some("/work/muxy".into()))?;
    rt.frame(0.0);
    rt.click("shell-trigger");
    rt.key(Key::Down.into());
    rt.frame(0.0);
    rt.frame(0.35);
    capture(&mut rt, "Select")?;
    rt.key(Key::Enter.into());
    rt.frame(0.0);
    rt.frame(0.35);
    rt.click("font-value-trigger");
    rt.paste("mono");
    rt.frame(0.0);
    rt.frame(0.35);
    capture(&mut rt, "Combobox")?;
    rt.key(Key::Enter.into());
    rt.frame(0.0);
    rt.click("shortcut");
    rt.frame(0.35);
    capture(&mut rt, "Recording")
}

pub(super) fn lists(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    let gpu = Gpu::try_new(Gpu::instance(), None)?;
    let (w, h) = (SIZES[0].1, 524);
    let mut rt = runtime("Muxy", 0, h, |s, cx| {
        overlays::preview(s, cx, super::lists::samples, false)
    })?;
    let mut capture = snapshots(&gpu, dir, w, h);
    let (x, y) = rt.find("Console").ok_or("Missing project")?;
    rt.pointer_move(x, y);
    rt.frame(0.35);
    capture(&mut rt, "Right")?;
    rt.pointer_down(x, y);
    let (_, end) = rt.find("Server").ok_or("Missing drop target")?;
    let end = end - rt.state.kit.ext::<Metrics>().space_8();
    rt.pointer_move(x, end);
    rt.frame(0.0);
    rt.frame(0.1);
    capture(&mut rt, "Drag")?;
    rt.pointer_up(x, end);
    rt.frame(0.35);
    rt.click("session-0");
    rt.key(Key::End.into());
    rt.frame(0.0);
    rt.frame(0.2);
    capture(&mut rt, "Drop")?;
    for (label, target) in [("Bottom", "main.rs"), ("Floating", "resize")] {
        rt.click_by_role("tab", label);
        rt.frame(0.0);
        let (x, y) = rt.find(target).ok_or("Missing hover target")?;
        rt.pointer_move(x, y);
        rt.frame(0.0);
        rt.frame(0.35);
        capture(&mut rt, label)?;
    }
    Ok(())
}

#[test]
fn interactive_gallery_nodes_have_a_role_and_name() -> Result<()> {
    let check = |rt: &mut Runtime<Gallery>, scene: &str| {
        let tree = rt.accessibility_json();
        let mut nodes = vec![(&tree, false)];
        let mut interactive = false;
        while let Some((node, inside_control)) = nodes.pop() {
            let role = node["role"].as_str().unwrap_or_default().trim();
            let named = node["name"].as_str().is_some_and(|s| !s.trim().is_empty());
            let actions = node["actions"].as_array().into_iter().flatten();
            let actionable = actions.filter_map(|a| a.as_str()).any(|a| {
                a != "scroll-into-view"
                    && !(inside_control
                        && role == "scroll-view"
                        && (a.starts_with("scroll-") || a == "set-scroll-offset"))
            });
            let control = !matches!(
                role,
                "window" | "group" | "label" | "status" | "scroll-view" | "separator"
            );
            if actionable || control {
                assert!(
                    named
                        && !matches!(
                            role,
                            "" | "none" | "unknown" | "generic" | "group" | "presentation"
                        ),
                    "{scene} has an unnamed or untyped control at {} ({role}, key {})",
                    node["bounds"],
                    node["key"]
                );
                interactive |= actionable;
            }
            let owner = match role {
                "group" => inside_control,
                "dialog" | "tree" | "menu" | "list-box" | "toolbar" => named,
                _ => false,
            };
            if let Some(children) = node["children"].as_array() {
                nodes.extend(children.iter().map(|child| (child, owner)));
            }
        }
        assert!(interactive, "No accessible controls in {scene}");
        Ok(())
    };
    scenes("Muxy", "--kit", |_, _| check)
}
