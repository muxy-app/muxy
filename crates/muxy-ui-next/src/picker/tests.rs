use rune::{Cx, Env, Runtime};

use super::*;
use crate::{
    Button, ButtonKind, DEFAULT_WINDOW_SIZE, OverlayStack, Placement, Popover, motion,
    theme::ColorScheme,
};

#[derive(Default)]
struct Host {
    picker: PickerState,
    closed: bool,
    last: Option<PickerEvent>,
}

fn view(s: &Host, cx: &mut Cx<Host>) -> El {
    let k = ColorScheme::default().kit(Metrics::new(1.0));
    let root = motion::root(col(), cx, false).w_full().h_full();
    let mut stack = OverlayStack::new(&k, cx);
    let picker = Picker {
        key: "pick",
        name: "Search",
        ..Picker::default()
    };
    let popup = (!s.closed).then(|| Popover {
        name: "Commands",
        width: Some(k.ext::<Metrics>().notice_width()),
        placement: Placement::BottomStart,
        boundary: None,
        body: picker.build(
            &k,
            &s.picker,
            |s: &mut Host| &mut s.picker,
            |s, e, _| s.last = Some(e),
        ),
    });
    let trigger = Button::new(ButtonKind::Secondary, "Show").build(&k);
    let button = stack.popover("show", trigger, popup, |s, _| s.closed = true);
    stack.mount(root.child(button))
}

fn open(filter: PickerFilter, rows: Vec<PickerRow>) -> Runtime<Host> {
    let (w, h) = DEFAULT_WINDOW_SIZE;
    let state = Host {
        picker: PickerState::new(filter, rows),
        ..Host::default()
    };
    let mut rt = Runtime::new(state, view, (w.into(), h.into()), Env::default());
    rt.frame(0.0);
    rt
}

fn press(rt: &mut Runtime<Host>, key: Key) -> &str {
    rt.state.last = None;
    rt.key(key.into());
    rt.frame(0.0);
    rt.state.picker.active().map_or("", |r| &r.id)
}

#[test]
fn keyboard_skips_headings_and_disabled_rows_and_reveals_offscreen_choices() {
    let mut rows: Vec<_> = (0..100)
        .map(|i| PickerRow::new(i.to_string(), format!("Project {i}")))
        .collect();
    rows[1].heading = true;
    rows[2].disabled = true;
    let mut rt = open(PickerFilter::External, rows);
    assert!(rt.find("pick-option-99").is_none());
    assert_eq!(press(&mut rt, Key::Down), "3");
    assert_eq!(press(&mut rt, Key::Up), "0");
    assert_eq!(press(&mut rt, Key::Up), "99");
    assert!(rt.find("pick-option-99").is_some());
    assert_eq!(press(&mut rt, Key::Tab), "0");
    assert_ne!(press(&mut rt, Key::PageDown), "0");
    assert_eq!(press(&mut rt, Key::PageUp), "0");
    assert_eq!(press(&mut rt, Key::End), "99");
    assert_eq!(press(&mut rt, Key::Home), "0");
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.last, Some(PickerEvent::Confirm));
    press(&mut rt, Key::Escape);
    assert!(rt.state.closed);
}

#[test]
fn fuzzy_fallback_keeps_the_folder_match_tiers_and_palette_words_keep_source_order() {
    let mut rows =
        ["Cafe tools", "My Cafe", "Craft editor", "Other", "Café"].map(|s| PickerRow::new(s, s));
    rows[4].keywords = "tools".into();
    let mut rt = open(PickerFilter::Fuzzy, rows.into());
    rt.paste("CAFE");
    rt.frame(0.0);
    for expected in ["Cafe tools", "My Cafe", "Craft editor", "Café"] {
        assert_eq!(press(&mut rt, Key::Down), expected);
    }
    rt.paste(" tools");
    rt.frame(0.0);
    assert_eq!(press(&mut rt, Key::Down), "Cafe tools");
    assert_eq!(press(&mut rt, Key::Down), "Café");
    let mut commands =
        ["Open project", "Close", "Open", "Open tab", "Open folder"].map(|s| PickerRow::new(s, s));
    for command in &mut commands[..4] {
        command.keywords = "workspace".into();
    }
    for i in [0, 1, 2, 4] {
        commands[i].badge = "Remote".into();
    }
    let mut rt = open(PickerFilter::Words, commands.into());
    rt.paste("remote OPEN space");
    rt.frame(0.0);
    assert_eq!(press(&mut rt, Key::Down), "Open");
    assert_eq!(press(&mut rt, Key::Down), "Open project");
}

#[test]
fn multiselect_follows_ids_on_refresh_and_hidden_rows_cannot_submit() {
    let rows = || ["one", "two", "three"].map(|s| PickerRow::new(s, s));
    let mut rt = open(PickerFilter::External, rows().into());
    rt.update(|s, _| {
        s.picker.multiple = true;
        s.picker.tab = PickerTab::Complete;
    });
    rt.frame(0.0);
    for key in [Key::Enter, Key::Down, Key::Enter] {
        press(&mut rt, key);
    }
    assert_eq!(rt.state.picker.selected().len(), 2);
    rt.update(|s, _| {
        let mut changed = rows();
        changed.rotate_left(1);
        s.picker.set_rows(changed.into());
    });
    rt.frame(0.0);
    assert_eq!(press(&mut rt, Key::Enter), "two");
    assert_eq!(rt.state.picker.selected(), &HashSet::from(["one".into()]));
    press(&mut rt, Key::Tab);
    assert_eq!(rt.state.last, Some(PickerEvent::Complete));
    for status in [ContentState::Loading, ContentState::Error] {
        rt.update(move |s, _| s.picker.status = Some((status, "Pending".into(), String::new())));
        rt.frame(0.0);
        for key in [Key::Down, Key::Enter, Key::Tab] {
            press(&mut rt, key);
            assert_eq!(rt.state.last, None);
        }
    }
}
