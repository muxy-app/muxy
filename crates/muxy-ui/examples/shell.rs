mod support;

use muxy_ui::activity::{Spinners, progress_ring};
use muxy_ui::controls::{Glyph, IconButton};
use muxy_ui::drag::Pointer;
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{Bounds, IntoElement, MouseButton, Pixels, WindowId, px};
use muxy_ui::webview::{MenuOption, OptionMenu};
use muxy_ui::{
    Align, BorderWidth, Cursor, Direction, Drawing, Justify, Length, Measure, Paint, SidebarEdge,
    Sides, Space, SplitAxis, SplitPane, Stack, Style,
};
use std::cell::Cell;
use std::rc::Rc;

struct Editor {
    bounds: Cell<Bounds<Pixels>>,
    anchor: Cell<Bounds<Pixels>>,
    status: Rc<Cell<Bounds<Pixels>>>,
    edge: SidebarEdge,
    spinners: Spinners,
    ratio: Cell<f32>,
    dragging: Cell<Option<WindowId>>,
    menu: Cell<bool>,
    marker: Cell<Option<muxy_ui::runtime::Point<Pixels>>>,
}

fn toolbar(style: &Style, editor: &Rc<Editor>) -> Stack {
    let open = editor.clone();
    let reset = editor.clone();
    let anchor = editor.clone();
    Stack::new(style)
        .fixed()
        .align(Align::Center)
        .padding(Space::S4)
        .gap(Space::S4)
        .measure_strip(move |cells, clip| {
            anchor.anchor.set(cells[0].intersect(&clip));
            if let Some(last) = cells.last() {
                anchor.status.set(last.intersect(&clip));
            }
            false
        })
        .child(
            IconButton::toolbar(style, "balance", "Pane sizes", Icon::ChevronDown)
                .on_accessible_click(move |_, window, _| {
                    open.menu.set(true);
                    window.refresh();
                }),
        )
        .child(
            IconButton::glyph(
                style,
                "reset",
                "Equal panes",
                Glyph::new(Icon::Refresh, Length::ICON_SM),
                Length::CONTROL_MEDIUM,
                None,
            )
            .on_accessible_click(move |_, window, _| {
                reset.ratio.set(0.5);
                window.refresh();
            }),
        )
        .child(if editor.dragging.get().is_some() {
            editor
                .spinners
                .glyph(style, "resizing", Length::ICON_LG, Paint::Accent)
        } else {
            progress_ring(style, Length::ICON_LG, editor.ratio.get(), Paint::Accent)
        })
        .child("Drag the divider to resize")
}

fn preview(style: &Style, editor: &Rc<Editor>) -> Stack {
    let pointer = editor.clone();
    let paint = editor.clone();
    Stack::new(style)
        .fill()
        .relative()
        .justify(Justify::Center)
        .align(Align::Center)
        .child("Click to place a marker")
        .cursor(Cursor::PointingHand)
        .on_press(MouseButton::Left, move |event, window, _| {
            pointer.marker.set(Some(event.position));
            window.refresh();
        })
        .child(
            Drawing::new(style, move |bounds, drawing| {
                paint.spinners.present(&[]);
                if let Some(center) = paint.marker.get().filter(|center| bounds.contains(center)) {
                    let marker = Bounds::new(
                        center - muxy_ui::runtime::point(px(4.), px(4.)),
                        muxy_ui::runtime::size(px(8.), px(8.)),
                    );
                    drawing.rect(marker, px(4.), Paint::Accent);
                }
                drawing.outline(
                    bounds.inset(px(6.)),
                    px(4.),
                    BorderWidth::Hairline,
                    true,
                    Paint::BorderSolid,
                );
            })
            .fill()
            .into_element()
            .absolute(),
        )
}

fn panes(style: &Style, editor: &Rc<Editor>) -> Stack {
    let ratio = editor.ratio.get();
    let measure = editor.clone();
    let start = editor.clone();
    let active = editor.clone();
    let update = editor.clone();
    let edge = editor.edge.clone();
    let showing_width = edge.at_edge();
    let text = Stack::new(style)
        .fill()
        .relative()
        .justify(Justify::Center)
        .align(Align::Center)
        .background(Paint::Surface)
        .child(if showing_width {
            format!("Source width {:.0}%", ratio * 100.)
        } else {
            "Source".into()
        })
        .child(Measure::sidebar_edge(
            style,
            &editor.edge,
            Length::px(20.),
            px(120.),
            |_| {},
            move |_, cx| {
                if edge.at_edge() != showing_width {
                    cx.refresh_windows();
                }
            },
        ));
    SplitPane::new(
        style,
        SplitAxis::Horizontal,
        ratio,
        Paint::BorderSolid,
        [
            text.into_any_element(),
            preview(style, editor).into_any_element(),
        ],
        move |bounds| measure.bounds.set(bounds),
    )
    .into_element()
    .child(
        Stack::block(style)
            .absolute()
            .height(Length::FULL)
            .width(Length::px(10.))
            .left(Length::relative(ratio))
            .margin(Sides::LEFT, px(-5.))
            .cursor(Cursor::ResizeLeftRight)
            .on_press(MouseButton::Left, move |_, window, _| {
                start.dragging.set(Some(window.window_handle().window_id()));
                window.refresh();
            }),
    )
    .move_drag(
        move |window, _| active.dragging.get() == Some(window),
        move |pointer, window, _| {
            if let Pointer::Moved(at) = pointer {
                let bounds = update.bounds.get();
                let ratio = f32::from(at.x - bounds.left()) / f32::from(bounds.size.width).max(1.);
                update.ratio.set(ratio.clamp(0.2, 0.8));
            } else {
                update.dragging.set(None);
            }
            window.refresh();
            true
        },
    )
}

fn main() {
    let editor = Rc::new(Editor {
        bounds: Cell::default(),
        anchor: Cell::default(),
        status: Rc::default(),
        edge: SidebarEdge::default(),
        spinners: Spinners::default(),
        ratio: Cell::new(0.5),
        dragging: Cell::default(),
        menu: Cell::default(),
        marker: Cell::default(),
    });
    support::run(move |style| {
        let status = editor.dragging.get().map(|_| {
            let percent = editor.ratio.get() * 100.;
            let label = Stack::block(style)
                .id("sizes")
                .padding(Space::S4)
                .background(Paint::Raised)
                .child(format!("Source {percent:.0}%"));
            let spinners = editor.spinners.clone();
            muxy_ui::popover::below_field(
                style,
                editor.status.clone(),
                Space::S1,
                label,
                move |bounds| spinners.present(&[(None, bounds.into())]),
            )
        });
        let options = editor.menu.get().then(|| {
            let choose = editor.clone();
            OptionMenu {
                anchor: editor.anchor.get(),
                options: ["Narrow source", "Equal panes", "Wide source"]
                    .map(|label| MenuOption {
                        label: label.into(),
                        enabled: true,
                        selected: false,
                        heading: false,
                    })
                    .into(),
            }
            .popup(
                style,
                "balance-options",
                |index, _| ("size", index),
                move |index, window, _| {
                    if let Some(index) = index {
                        choose.ratio.set([0.3, 0.5, 0.7][*index]);
                    }
                    choose.menu.set(false);
                    window.refresh();
                },
            )
        });
        Stack::new(style)
            .direction(Direction::Column)
            .fill()
            .relative()
            .child(toolbar(style, &editor))
            .child(
                Stack::block(style)
                    .flexible()
                    .relative()
                    .child(panes(style, &editor))
                    .on_window_press(|_, window, _| window.refresh()),
            )
            .children(status)
            .children(options)
    });
}
