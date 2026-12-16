use rune::{Cx, Env, Key, Runtime};
use rune_kit::{Tree, TreeModel};

use super::*;
use crate::{motion, theme::ColorScheme};

fn runtime<S: 'static>(state: S, view: fn(&S, &mut Cx<S>) -> El) -> Runtime<S> {
    let m = Metrics::new(1.0);
    let mut rt = Runtime::new(
        state,
        view,
        (m.notice_width(), m.control_medium() * 4.0),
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
        let h = k.ext::<Metrics>().control_medium();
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

#[test]
fn keyboard_and_drag_reorder_the_same_stable_rows() -> Result<(), &'static str> {
    let order = vec!["a", "b", "c"];
    let mut rt = runtime((order, Reorder::new()), |(order, drag), cx| {
        let rows = order.iter().map(|id| ListRow {
            id,
            label: id,
            selected: false,
            actions: None,
        });
        let content = reorderable_list(
            &kit(),
            "Tasks",
            rows,
            drag,
            |s: &mut (Vec<&str>, Reorder)| &mut s.1,
            |_, _, _| {},
            |(order, _), id, to, _| {
                if let Some(i) = order.iter().position(|v| *v == id) {
                    let row = order.remove(i);
                    order.insert(to, row);
                }
            },
        );
        motion::root(col(), cx, false).child(content)
    });
    rt.key(Key::Tab.into());
    for key in [Key::Down, Key::Down] {
        rt.key(rune::KeyEvent {
            key,
            mods: rune::Mods {
                alt: true,
                ..Default::default()
            },
        });
        rt.frame(0.0);
    }
    assert_eq!(rt.state.0, ["b", "c", "a"]);
    rt.frame(0.35);
    let (x, y) = rt.find("b").ok_or("missing source")?;
    let (_, end) = rt.find("a").ok_or("missing target")?;
    rt.pointer_down(x, y);
    rt.pointer_move(x, end);
    rt.frame(0.0);
    rt.pointer_up(x, end);
    rt.frame(0.0);
    assert_eq!(rt.state.0, ["c", "a", "b"]);
    Ok(())
}
