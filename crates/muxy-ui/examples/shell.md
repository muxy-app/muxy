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
