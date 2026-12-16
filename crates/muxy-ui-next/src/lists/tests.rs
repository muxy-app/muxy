use rune::{Cx, Env, Key, Runtime};
use rune_kit::{Tree, TreeModel};

use super::*;
use crate::{motion, theme::ColorScheme};

fn runtime<S: 'static>(state: S, view: fn(&S, &mut Cx<S>) -> El) -> Runtime<S> {
    let m = Metrics::new(1.0);
    let mut rt = Runtime::new(
        state,
        view,
        (m.notice_width(), m.control_large() * 4.0),
        Env::default(),
    );
    rt.set_full_keyboard_access(false);
    rt.frame(0.0);
    rt
}

fn kit() -> Kit {
    ColorScheme::default().kit(Metrics::new(1.0))
}

#[test]
fn tree_arrows_enter_children_return_to_parent_and_skip_collapsed_nodes() {
    let mut nodes = TreeModel::new();
    nodes.insert(None, "src", "src");
    nodes.insert(Some("src"), "lib", "lib.rs");
    nodes.insert(None, "cargo", "Cargo.toml");
    let mut rt = runtime(nodes, |s, cx| {
        let view = Tree::new(|s| s, |s| s, |label| *label);
        motion::root(col(), cx, false)
            .h_full()
            .child(tree(&kit(), s, "Files", view))
    });
    rt.key(Key::Tab.into());
    for (key, id, open) in [
        (Key::Home, "src", false),
        (Key::Right, "src", true),
        (Key::Right, "lib", true),
        (Key::Left, "src", true),
        (Key::Left, "src", false),
        (Key::Down, "cargo", false),
    ] {
        rt.key(key.into());
        rt.frame(0.0);
        assert_eq!(rt.state.cursor(), Some(id));
        assert_eq!(rt.state.is_expanded("src"), open);
    }
}

#[test]
fn ten_thousand_rows_only_build_the_visible_window_even_after_a_jump() {
    use std::{cell::RefCell, collections::BTreeSet};
    let mut rt = runtime(RefCell::new(BTreeSet::<usize>::new()), |_, cx| {
        let k = kit();
        let h = k.ext::<Metrics>().control_large();
        let list = virtual_list(
            &k,
            "log",
            "History",
            10_000,
            None,
            |_, i| i.to_string().into(),
            move |seen: &RefCell<BTreeSet<usize>>, i| {
                seen.borrow_mut().insert(i);
                rune::el().h(h)
            },
        );
        motion::root(col(), cx, false).h_full().child(list)
    });
    assert_eq!(rt.state.take(), BTreeSet::from([0, 1, 2, 3]));
    rt.update(|_, tx| {
        tx.scroll_to_bottom_instant("log");
        tx.live_only();
    });
    rt.frame(0.0);
    assert_eq!(rt.state.take(), (9996..10_000).collect());
}
