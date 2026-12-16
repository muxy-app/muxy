use rune::{Cx, El, Env, Key, KeyEvent, Runtime, col};
use rune_kit::Placement;

use super::{OverlayStack, Popover};
use crate::{
    Button, ButtonKind, DEFAULT_WINDOW_SIZE, motion,
    theme::{ColorScheme, Metrics},
};

#[derive(Default)]
struct Model {
    open: bool,
    removed: bool,
}

fn view(s: &Model, cx: &mut Cx<Model>) -> El {
    let k = ColorScheme::default().kit(Metrics::new(1.0));
    let root = motion::root(col(), cx, false).w_full().h_full();
    let mut stack = OverlayStack::new(&k, cx);
    let button = |name| Button::new(ButtonKind::Secondary, name).build(&k);
    let mut row = col();
    if !s.removed {
        let popover = s.open.then(|| Popover {
            name: "Details",
            placement: Placement::Bottom,
            boundary: None,
            body: button("More").key("more").on_press(|_: &mut Model| {}),
        });
        row.push_child(stack.popover(
            "show",
            button("Show").on_press(|s: &mut Model| s.open = true),
            popover,
            |s, _| s.open = false,
        ));
    }
    stack.mount(root.child(row))
}

fn runtime() -> Runtime<Model> {
    let (w, h) = DEFAULT_WINDOW_SIZE;
    let mut rt = Runtime::new(Model::default(), view, (w.into(), h.into()), Env::default());
    rt.set_tab_visits_controls(true);
    rt.frame(0.0);
    rt
}

fn press(rt: &mut Runtime<Model>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Default::default(),
    });
    rt.frame(0.0);
}

fn focus(rt: &Runtime<Model>, key: &str) {
    let actual = rt
        .elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key);
    assert_eq!(actual.as_deref(), Some(key));
}

#[test]
fn popover_restores_focus_and_closes_with_its_anchor() {
    let mut rt = runtime();
    press(&mut rt, Key::Tab);
    press(&mut rt, Key::Enter);
    assert!(rt.state.open);
    focus(&rt, "more");
    press(&mut rt, Key::Escape);
    focus(&rt, "show");
    rt.click("show");
    rt.frame(0.0);
    focus(&rt, "more");
    let (w, h) = DEFAULT_WINDOW_SIZE;
    let x = f32::from(w / 2);
    let y = f32::from(h / 2);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    focus(&rt, "show");
    rt.click("show");
    rt.frame(0.0);
    assert!(rt.state.open);
    rt.update(|s, _| s.removed = true);
    rt.frame(0.0);
    assert!(!rt.state.open);
}
