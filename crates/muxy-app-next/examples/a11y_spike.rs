use rune::{
    App, AppSpec, Color, Cx, El, PointerPress, PopupEntry, PopupItem, PopupMenu, PopupMenuRequest,
    TextEdit, TextStyle, Tx, col, row, text, text_input,
};

const SIZE: (f32, f32) = (400.0, 320.0);
const REGION: &str = "Right-click for tab actions";

#[derive(Default)]
struct State {
    name: TextEdit,
    menu: Option<PopupMenuRequest>,
    actions: u32,
    last: String,
}

impl State {
    fn record(&mut self, action: &str) {
        self.actions += 1;
        self.last = format!("Action {} · {action}", self.actions);
    }
}

fn button(name: &'static str) -> El {
    row()
        .key(name)
        .role("button")
        .label(name)
        .focusable(true)
        .grow(1.0)
        .h(36.0)
        .center()
        .radius(6.0)
        .fill(Color::srgb(0x20_55_a5))
        .hover(Color::WHITE.alpha(0.1))
        .child(text(name).color(Color::WHITE))
        .on_press(move |state: &mut State| state.record(name))
}

fn open_menu(_: &mut State, press: PointerPress, tx: &mut Tx) {
    let menu = PopupMenu::new()
        .item(PopupItem::new("pin", "Pin tab"))
        .item(PopupItem::new("close", "Close tab"));
    tx.popup_menu(menu, press, |state: &mut State, picked, _| {
        if let Some(id) = picked {
            state.record(id);
        }
    });
}

fn popup(request: &PopupMenuRequest, (width, height): (f32, f32)) -> El {
    let point = request.point();
    let x = point.x.min(width - 160.0).max(0.0);
    let y = point.y.min(height - 80.0).max(0.0);
    let mut menu = col()
        .key("menu")
        .role("menu")
        .label("Tab actions")
        .pin(Some(x), Some(y), None, None)
        .w(160.0)
        .padding(4.0)
        .radius(8.0)
        .fill(Color::srgb(0x19_26_3c))
        .modal_tx(true, |_: &mut State, tx| tx.resolve_popup_menu(None));
    for entry in request.menu().entries() {
        if let PopupEntry::Item(item) = entry {
            let id = item.id().to_owned();
            menu = menu.child(
                row()
                    .key(item.id())
                    .role("menuitem")
                    .label(item.title())
                    .focusable(true)
                    .w_full()
                    .h(36.0)
                    .px(12.0)
                    .center_y()
                    .radius(4.0)
                    .hover(Color::WHITE.alpha(0.15))
                    .child(text(item.title()).color(Color::WHITE))
                    .on_press(move |_: &mut State, tx: &mut Tx| tx.resolve_popup_menu(Some(&id))),
            );
        }
    }
    menu
}

fn view(state: &State, cx: &mut Cx<State>) -> El {
    let ink = Color::srgb(0x19_26_3c);
    let status = if state.last.is_empty() {
        "Ready"
    } else {
        &state.last
    };
    col()
        .instant_changes()
        .w_full()
        .h_full()
        .fill(Color::WHITE)
        .padding(24.0)
        .gap(16.0)
        .child(text(status).font(TextStyle::new(20.0, 600.0)).color(ink))
        .child(
            row()
                .w_full()
                .gap(12.0)
                .child(button("New tab"))
                .child(button("Split pane")),
        )
        .child(
            text_input(&state.name, TextStyle::new(15.0, 400.0))
                .key("name")
                .label("Tab name")
                .single_line()
                .w_full()
                .padding(10.0)
                .radius(6.0)
                .border(1.0, ink.alpha(0.4))
                .color(ink)
                .placeholder("Tab name", ink.alpha(0.7))
                .on_edit(|state: &mut State| &mut state.name),
        )
        .child(
            row()
                .key("region")
                .role("region")
                .label(REGION)
                .w_full()
                .grow(1.0)
                .center()
                .radius(6.0)
                .fill(Color::srgb(0xe8_ef_fa))
                .child(text(REGION).color(ink).a11y_hidden())
                .on_secondary_press(open_menu),
        )
        .children(
            state
                .menu
                .as_ref()
                .filter(|req| req.is_open())
                .map(|req| popup(req, cx.window_size())),
        )
}

fn app() -> App<State> {
    App::new(AppSpec::new(
        "Rune accessibility",
        SIZE,
        State::default,
        view,
    ))
    .in_window_popup_menus(true)
    .on_popup_menu(|state, request, _| state.menu = Some(request))
}

fn main() -> Result<(), String> {
    app().try_run()
}

#[test]
fn menu_pick_reaches_the_callback_and_releases_the_buttons() -> Result<(), &'static str> {
    let mut rt = app().headless_runtime(SIZE, rune::Env::default());
    rt.frame(0.0);
    let (x, y) = rt.find("region").ok_or("missing context menu target")?;
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.0);
    rt.click_by_role("menuitem", "Pin tab");
    rt.frame(0.0);
    assert_eq!(rt.state.actions, 1);
    rt.click_by_role("button", "New tab");
    assert_eq!(rt.state.actions, 2);
    Ok(())
}
