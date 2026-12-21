mod support;

use muxy_ui::icon::Icon;
use muxy_ui::{Bitmap, Image, ImageFit, Length, Paint, Radius, Space, Stack};

fn main() {
    let pixels = [
        [52, 126, 234, 255],
        [95, 205, 184, 255],
        [255, 170, 72, 255],
    ];
    let Some(bitmap) = Bitmap::from_rgba(3, 1, pixels.concat()) else {
        return;
    };
    support::run(move |style| {
        let side = Length::scaled(64.0);
        Stack::new(style)
            .gap(Space::S8)
            .child(
                Image::bitmap(style, bitmap.clone())
                    .size(side)
                    .fit(ImageFit::Contain),
            )
            .child(
                Image::bitmap(style, bitmap.clone())
                    .size(side)
                    .radius(Radius::MD)
                    .fit(ImageFit::Cover),
            )
            .child(
                Stack::block(style)
                    .relative()
                    .width(side)
                    .height(side)
                    .child(Image::snapshot(style, bitmap.clone(), Radius::MD)),
            )
            .child(Image::svg(style, Icon::Activity.path(), Paint::Fg).size(side))
            .children(
                Image::named_icon(style, "terminal", Paint::Accent).map(|icon| icon.size(side)),
            )
    });
}
