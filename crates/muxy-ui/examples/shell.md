# A native preview in the split editor

Run `cargo run -p muxy-ui --example shell` to try the split editor. Move
to the left edge to see the source width, drag the divider to adjust it
or use the toolbar menu to choose a preset.

The example's preview places a marker on a left press. To display an
existing webview there instead, retain one `PointerState` alongside the
page for its lifetime. Update the bitmap when the page emits a new
snapshot and the cursor when it emits a cursor change.

```rust
use muxy_ui::runtime::CursorStyle;
use muxy_ui::webview::{NativeWebview, PointerState};
use muxy_ui::{Bitmap, Image, Paint, Radius, Stack, Style};
use std::rc::Rc;

struct Preview {
    page: Rc<NativeWebview>,
    pointer: Rc<PointerState>,
    snapshot: Option<Bitmap>,
    cursor: CursorStyle,
}

impl Preview {
    fn render(&self, style: &Style, visible: bool) -> Stack {
        let page = self.page.clone();
        let background = style.paint(Paint::Surface);
        let drawn = NativeWebview::DRAWN_BY_APP;
        Stack::block(style)
            .relative()
            .fill()
            .clip(true)
            .background(background)
            .children(
                self.snapshot.clone()
                    .filter(|_| drawn || !visible)
                    .map(|frame| Image::snapshot(style, frame, Radius::px(0.))),
            )
            .child(self.pointer.clone().surface(
                style,
                drawn && visible,
                self.cursor,
                move |bounds, clip, scale| {
                    page.sync(bounds, clip, background.into(), 0., scale);
                    page.set_visible(visible);
                },
                self.page.clone().into(),
            ))
    }
}
```

The surface keeps the native page aligned with the pane even while a
snapshot covers it. Add an option menu after the surface so the menu
receives input first.

## Overlays and native input

Create a fresh set of regions each frame. Register shared resize handles
with no owner and set the last argument to `include` to true for pages
that should forward those presses. Add the result of `present` after
every cover and grip in the window.

```rust
use muxy_ui::activity::Spinners;
use muxy_ui::runtime::{CursorStyle, EntityId};
use muxy_ui::webview::{Covers, Grips, NativeSurface, SurfaceRegions};
use muxy_ui::{Measure, Stack, Style};

fn overlay(style: &Style, page: NativeSurface, id: EntityId, spinners: &Spinners) -> Stack {
    let covers = Covers::default();
    let grips = Grips::default();
    let mut regions = SurfaceRegions::new(&covers, &grips);
    regions.include(id, page, true);
    Stack::block(style)
        .fill()
        .child(Stack::block(style).child("Details").child(
            Measure::new(style, move |bounds| {
                covers.borrow_mut().push((None, bounds.into()));
            }),
        ))
        .child(Stack::block(style).height(muxy_ui::Space::S2).child(
            Measure::drop_zone(style, move |_, bounds| {
                grips.borrow_mut().push((None, bounds, CursorStyle::ResizeUpDown));
            }),
        ))
        .child(regions.present(spinners))
}
```

A pane that already has a parent controlling its size can use
`muxy_ui::CachedRegion::full_size(view)` as its sole child. This caches the
view directly. See `examples/regions.rs` for timing the three render phases.

## Measuring menu labels in tests

With `test-support`, measure a label using the window's text style and the
menu's font settings. Round the result only when checking a rounded layout.

```rust
use muxy_ui::runtime::{FontWeight, Pixels, Window};
use muxy_ui::testing::text_width;

fn label_width(window: &Window, label: &str, size: Pixels) -> Pixels {
    text_width(window, label, size, ".SystemUIFont", FontWeight::NORMAL).ceil()
}
```
