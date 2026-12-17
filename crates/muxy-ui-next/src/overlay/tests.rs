use rune::{Cx, El, Env, Key, KeyEvent, Runtime, col};
use rune_kit::Placement;

use super::{
    Dialog, DialogAnswer, DialogState, Menu,
    MenuEntry::{Heading, Item, Separator},
    MenuItem, MenuState, OverlayStack, Popover,
};
use crate::{
    Button, ButtonKind, DEFAULT_WINDOW_SIZE, motion,
    theme::{ColorScheme, Metrics},
};

#[derive(Default)]
struct Model {
    open: bool,
    removed: bool,
    menu: MenuState,
    picked: String,
    dialog: DialogState<Self>,
    answers: Vec<DialogAnswer>,
}

fn view(s: &Model, cx: &mut Cx<Model>) -> El {
    let k = ColorScheme::default().kit(Metrics::new(1.0));
    let root = motion::root(col(), cx, false).w_full().h_full();
    let mut stack = OverlayStack::new(&k, cx);
    let button = |name| Button::new(ButtonKind::Secondary, name).build(&k);
    let mut row = col().w(k.ext::<Metrics>().menu_width());
    if !s.removed {
        let popover = s.open.then(|| Popover {
            name: "Details",
            width: Some(k.ext::<Metrics>().menu_width()),
            placement: Placement::LeftStart,
            boundary: None,
            body: button("More")
                .key("more")
                .press_on_return()
                .on_press(|s: &mut Model| {
                    s.dialog
                        .open(
                            Dialog::confirm("Close?", "Edits will be lost.", "Close", "Cancel")
                                .danger(),
                            |s, answer, _| s.answers.push(answer),
                        )
                        .unwrap();
                }),
        });
        row.push_child(stack.popover(
            "show",
            button("Show").on_press(|s: &mut Model| s.open = true),
            popover,
            |s, _| s.open = false,
        ));
    }
    let menu = Menu {
        key: "actions",
        name: "Actions",
        context: false,
        entries: vec![
            Heading("Projects".into()),
            Item(MenuItem::new("new", "New")),
            Item(MenuItem {
                disabled: true,
                ..MenuItem::new("locked", "Locked")
            }),
            Separator,
            Item(MenuItem {
                submenu: vec![
                    Item(MenuItem::new("a", "One")),
                    Item(MenuItem::new("b", "Two")),
                ],
                ..MenuItem::new("recent", "Recent")
            }),
        ],
    };
    row.push_child(stack.menu(
        menu,
        button("Actions"),
        &s.menu,
        |s| &mut s.menu,
        |s, id, _| s.picked = id.into(),
    ));
    stack.dialog("close", &s.dialog, |s| &mut s.dialog, None);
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
        mods: rune::Mods::default(),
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

#[test]
fn menu_wraps_skips_unavailable_commands_and_restores_each_level() {
    let mut rt = runtime();
    rt.set_tab_visits_controls(false);
    rt.click("actions");
    rt.frame(0.0);
    focus(&rt, "new");
    press(&mut rt, Key::Up);
    focus(&rt, "recent");
    press(&mut rt, Key::Down);
    focus(&rt, "new");
    press(&mut rt, Key::Down);
    focus(&rt, "recent");
    for key in [Key::Left, Key::Escape] {
        press(&mut rt, Key::Right);
        focus(&rt, "a");
        press(&mut rt, Key::Up);
        focus(&rt, "b");
        press(&mut rt, key);
        focus(&rt, "recent");
    }
    press(&mut rt, Key::Escape);
    focus(&rt, "actions");
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Right);
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.picked, "a");
    focus(&rt, "actions");
}

#[test]
fn dialog_traps_tab_and_escape_restores_the_underlying_popover() {
    let mut rt = runtime();
    rt.click("show");
    rt.frame(0.0);
    rt.click("more");
    rt.frame(0.0);
    focus(&rt, "close-action-0");
    press(&mut rt, Key::Tab);
    focus(&rt, "close-action-1");
    press(&mut rt, Key::Tab);
    focus(&rt, "close-action-0");
    press(&mut rt, Key::Escape);
    assert_eq!(rt.state.answers, [DialogAnswer::Cancelled]);
    focus(&rt, "more");
    press(&mut rt, Key::Escape);
    focus(&rt, "show");
}

#[test]
fn escape_discards_form_edits_and_enter_submits_only_the_next_draft() {
    let mut rt = runtime();
    press(&mut rt, Key::Tab);
    for (name, key) in [("discard", Key::Escape), ("keep", Key::Enter)] {
        rt.update(|s, _| {
            let mut dialog = Dialog::form("Name", "Save", "Cancel");
            dialog.input = Some((String::new(), String::new()));
            s.dialog
                .open(dialog, |s, answer, _| s.answers.push(answer))
                .unwrap();
        });
        rt.frame(0.0);
        rt.paste(name);
        rt.frame(0.0);
        press(&mut rt, key);
        focus(&rt, "show");
    }
    assert_eq!(
        rt.state.answers,
        [
            DialogAnswer::Cancelled,
            DialogAnswer::Chosen {
                index: 0,
                checked: false,
                input: Some("keep".into()),
            }
        ]
    );
}
