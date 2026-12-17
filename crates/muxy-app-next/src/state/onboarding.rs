pub(super) mod offers;
pub(super) mod phone;
mod scenes;
mod steps;

use super::{Effect, Effects, Msg, S, Win, window::Overlay};
use crate::commands::{Command, all, keymap::bind_commands};
use crate::desktop::{Desktop, dispatch};
use muxy_app_core::{ProjectId, ServerId};
use muxy_core::tr;
use muxy_ui_next::{
    Button,
    ButtonKind::{self, Ghost, Primary, Secondary},
    Icon, Kit, State,
    motion::Token,
    theme::{self, Metrics},
};
use rune::{Cx, El, Key, Transition, Tx, col, row, text};

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) enum Step {
    #[default]
    Welcome,
    Server,
    Projects,
    Extensions,
    Agents,
    Composer,
    Remote,
    Mobile,
    Shortcuts,
}
use Step::{Agents, Composer, Extensions, Mobile, Projects, Remote, Server, Shortcuts, Welcome};
const STEPS: [Step; 9] = [
    Welcome, Server, Projects, Extensions, Agents, Composer, Remote, Mobile, Shortcuts,
];
const LOCAL: ServerId = ServerId::local();

#[derive(Default)]
pub(super) struct Tour {
    pub(super) step: Step,
    art: scenes::Art,
    projects: Option<Vec<ProjectId>>,
    servers: Option<Vec<ServerId>>,
    added_project: Option<String>,
    added_server: Option<String>,
}

#[derive(Clone, Copy)]
pub(crate) enum Action {
    Open,
    Go(Step),
    Finish,
    Project,
    Pair,
    Cancel,
    Install,
    Retry,
    Toggle(usize),
    AddServer,
}

impl S {
    pub(super) fn tour_action(&mut self, action: Action, out: &mut Effects) {
        let Some(tour) = &mut self.tour else {
            if matches!(action, Action::Open) {
                self.offers.reset();
                self.tour = Some(Tour::default());
                out.push(Effect::Raise);
            }
            return;
        };
        let previous = tour.step;
        match action {
            Action::Open => {}
            Action::Finish => {
                self.tour = None;
                self.windows.entry(Win::Main).or_default().overlay = None;
                let a = &mut self.settings.appearance;
                if !a.onboarding_completed {
                    let old = Box::new(a.clone());
                    a.onboarding_completed = true;
                    out.push(Effect::Appearance(old));
                }
            }
            Action::Pair => self.pair(out),
            Action::Cancel => {
                self.cancel_phone(out);
                out.push(Effect::FocusField("onboarding".into()));
            }
            Action::Install => self.install_offers(out),
            Action::Toggle(i) => self.toggle_offer(i),
            Action::Retry => self.load_offers(out),
            Action::Go(step) => {
                if tour.step != step {
                    tour.art.start = None;
                }
                tour.step = step;
                if previous != step && step == Mobile {
                    self.read_phone(out);
                }
                if step == Extensions {
                    self.load_offers(out);
                }
                out.push(Effect::FocusField("onboarding".into()));
            }
            Action::Project => {
                tour.projects = Some(self.state.projects().iter().map(|p| p.id).collect());
                self.open_folders(Win::Main, LOCAL, false, out);
            }
            Action::AddServer => {
                tour.servers = Some(self.settings.servers.iter().map(|e| e.id).collect());
                out.push(Msg::Remote(super::remotes::Action::Edit(None)).dispatch());
            }
        }
        if previous == Mobile && !self.tour.as_ref().is_some_and(|t| t.step == Mobile) {
            self.cancel_phone(out);
        }
        out.push(Effect::RedrawShared);
    }

    pub(super) fn sync_onboarding(&mut self, out: &mut Effects) {
        let Some(tour) = &mut self.tour else { return };
        if let Some(known) = &tour.projects
            && let Some(p) = self
                .state
                .projects()
                .iter()
                .rfind(|p| !known.contains(&p.id))
        {
            tour.added_project = Some(p.name.clone());
            tour.projects = None;
        }
        if let Some(known) = &tour.servers
            && let Some(e) = self
                .settings
                .servers
                .iter()
                .rfind(|e| !known.contains(&e.id))
        {
            tour.added_server = Some(e.name.clone());
            tour.servers = None;
        }
        let ui = self.windows.entry(Win::Main).or_default();
        let show =
            !ui.palette.is_open() && !ui.hides_overlay_webviews() && !ui.tab_dialog.is_open();
        if show != (ui.overlay == Some(Overlay::Unmarked)) {
            ui.overlay = show.then_some(Overlay::Unmarked);
            if show {
                out.push(Effect::FocusField("onboarding".into()));
                if tour.step == Mobile {
                    self.read_phone(out);
                }
            } else if tour.step == Mobile {
                self.cancel_phone(out);
            }
            out.push(Effect::RedrawShared);
        }
    }

    pub(crate) fn onboarding(&self, k: &Kit, cx: &Cx<Desktop>) -> Option<El> {
        let tour = self.tour.as_ref()?;
        if self.windows.get(&Win::Main)?.overlay != Some(Overlay::Unmarked) {
            return None;
        }
        let m = k.ext::<Metrics>();
        let margin = Metrics::new(1.).space_32();
        let width = (cx.window_width() - margin).min(m.tour_width());
        let height = (cx.window_height() - margin).min(m.tour_height());
        let step = tour.step;
        let index = step as usize;
        let advance = STEPS
            .get(index + 1)
            .copied()
            .map_or(Action::Finish, Action::Go);
        let (header, footer) = self.controls(k, step, advance);
        let wide = width >= m.art_min();
        let body = self
            .tour_body(k, tour, wide)
            .key(format!("tour-body-{index}"))
            .px(m.space_24())
            .pb(m.space_12());
        let body = enter(body, cx, m.space_16(), 0.)
            .transition_motion(Token::Emphasized.resolve(cx), Token::Instant.resolve(cx));
        let column = col()
            .grow(1.)
            .min_w(0.)
            .flex_basis(0.)
            .child(header)
            .child(
                col()
                    .key(format!("tour-scroll-{index}"))
                    .grow(1.)
                    .min_h(0.)
                    .flex_basis(0.)
                    .scroll(rune::ScrollSpec::default())
                    .child(body),
            )
            .child(footer);
        let card = row()
            .key("tour-card")
            .size(width, height)
            .radius(m.space_16())
            .no_window_drag()
            .border(m.stroke(), k.c.border_base)
            .border_layout()
            .fill(k.c.bg_base)
            .children(wide.then(|| Self::scene(k, cx, tour, width, height)))
            .child(column);
        let card = k.elevate(card, &k.elevation.overlay);
        let modal = col()
            .absolute(0., 0.)
            .w_full()
            .h_full()
            .center()
            .key("onboarding")
            .role("dialog")
            .label(tr!("Welcome to Muxy"))
            .key_context("Onboarding")
            .focusable(true)
            .window_drag_only()
            .fill(theme::modal_scrim())
            .modal_tx(false, send(Action::Finish))
            .on_mount(|_: &mut Desktop, tx| tx.focus("onboarding", false))
            .key_layer(move |d: &mut Desktop, event, tx| {
                if !event.mods.is_empty() {
                    return false;
                }
                let action = match event.key {
                    Key::Left => Action::Go(STEPS[index.saturating_sub(1)]),
                    Key::Right if step != Shortcuts => advance,
                    Key::Enter => advance,
                    _ => return false,
                };
                dispatch(d, Msg::Tour(action), tx);
                true
            })
            .child(enter(card, cx, 0., m.space_14()));
        let allowed = all().filter(Command::during_tour);
        Some(bind_commands(modal, Win::Main, allowed))
    }
    fn controls(&self, k: &Kit, step: Step, advance: Action) -> (El, El) {
        let index = step as usize;
        let m = k.ext::<Metrics>();
        let mut header = row()
            .center_y()
            .h(m.picker_top())
            .pl(m.space_24())
            .pr(m.space_16())
            .window_drag_only()
            .child(
                text(tr!("%lld of %lld", index + 1, STEPS.len()))
                    .font(Metrics::semibold(k.caption()))
                    .color(k.c.text_accent)
                    .grow(1.),
            );
        if step != Shortcuts {
            let skip = button(k, "skip", tr!("Skip Tour"), Ghost, Action::Finish, true);
            header.push_child(skip);
        }
        let mut footer = row()
            .center_y()
            .gap(m.space_6())
            .px(m.space_24())
            .py(m.space_16());
        let mut dots = row().center_y().gap(m.space_2()).grow(1.);
        for (i, s) in STEPS.iter().copied().enumerate() {
            let (side, color) = if i == index {
                (m.space_8(), k.c.bg_accent)
            } else {
                (m.space_6(), k.c.text_faint)
            };
            let hit = m.space_14();
            dots.push_child(
                row()
                    .size(hit, hit)
                    .center()
                    .key(format!("onboarding-dot-{i}"))
                    .role("button")
                    .label(tr!("Go to step %lld of %lld", i + 1, STEPS.len()))
                    .focusable(true)
                    .radius(hit)
                    .focus_ring(m.stroke(), 0., k.c.border_focus)
                    .child(row().size(side, side).radius(side).fill(color))
                    .on_press(send(Action::Go(s))),
            );
        }
        footer.push_child(dots);
        if index > 0 {
            let back = Action::Go(STEPS[index - 1]);
            footer.push_child(button(k, "back", tr!("Back"), Secondary, back, true));
        }
        let label = match step {
            Welcome => tr!("Start Tour"),
            Shortcuts => tr!("Get Started"),
            _ => tr!("Continue"),
        };
        let kind = if step == Extensions && self.install_first() {
            Secondary
        } else {
            Primary
        };
        footer.push_child(button(k, "next", label, kind, advance, true));
        (header, footer)
    }
}

fn enter(el: El, cx: &Cx<Desktop>, x: f32, y: f32) -> El {
    Token::Emphasized.apply(
        el.transition(Transition::offset(x, y).combined(Transition::opacity())),
        cx,
    )
}

fn send(action: Action) -> impl Fn(&mut Desktop, &mut Tx) {
    move |d, tx| dispatch(d, Msg::Tour(action), tx)
}

fn button(
    k: &Kit,
    key: &str,
    label: impl Into<String>,
    kind: ButtonKind,
    action: Action,
    enabled: bool,
) -> El {
    let state = if enabled {
        State::Rest
    } else {
        State::Disabled
    };
    Button::new(kind, label)
        .state(state)
        .build(k)
        .key(format!("onboarding-{key}"))
        .no_window_drag()
        .on_press(send(action))
}
