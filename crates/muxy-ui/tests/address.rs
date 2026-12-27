use gpui::{
    AppContext, Bounds, Context, DevicePixels, Entity, Font, FontId, FontMetrics, FontRun, GlyphId,
    HeadlessAppContext, HeadlessAtlas, IntoElement, LineLayout, NoopTextSystem, Pixels,
    PlatformAtlas, PlatformHeadlessRenderer, PlatformTextSystem, Render, RenderGlyphParams, Scene,
    Size, TextRenderingMode, Window, point, px, size,
};
use muxy_ui::find::{self, Site};
use muxy_ui::text_input::TextInput;
use muxy_ui::theme::{ColorScheme, Metrics, Theme};
use muxy_ui::{Direction, Stack, Style};
use std::borrow::Cow;
use std::sync::{Arc, Mutex};

const NAME: &str = "accounts.docs.example.org";
const PORT: &str = ":8000";

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Clone, Copy)]
enum Shown {
    CutName,
    Name,
    NameAndPort,
    NameAndPortAndPath,
}

#[derive(Clone, Default)]
struct Drawn(Arc<Mutex<Vec<(f32, char)>>>);

struct Recorder {
    atlas: Arc<HeadlessAtlas>,
    drawn: Drawn,
}

impl PlatformHeadlessRenderer for Recorder {
    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
        self.atlas.clone()
    }

    fn render_scene(&mut self, _: &Scene, _: Size<DevicePixels>) -> gpui::Result<()> {
        Ok(())
    }

    fn render_scene_to_image(
        &mut self,
        scene: &Scene,
        _: Size<DevicePixels>,
    ) -> gpui::Result<image::RgbaImage> {
        let mut glyphs: Vec<_> = scene
            .monochrome_sprites
            .iter()
            .filter_map(|sprite| {
                let code = sprite.bounds.size.height.as_f32();
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let character = char::from_u32(code as u32)?;
                Some((sprite.bounds.origin.x.as_f32(), character))
            })
            .collect();
        glyphs.sort_by(|left, right| left.0.total_cmp(&right.0));
        if let Ok(mut drawn) = self.drawn.0.lock() {
            *drawn = glyphs;
        }
        Ok(image::RgbaImage::default())
    }
}

struct Spelling(NoopTextSystem);

impl PlatformTextSystem for Spelling {
    fn add_fonts(&self, fonts: Vec<Cow<'static, [u8]>>) -> gpui::Result<()> {
        self.0.add_fonts(fonts)
    }

    fn all_font_names(&self) -> Vec<String> {
        self.0.all_font_names()
    }

    fn font_id(&self, descriptor: &Font) -> gpui::Result<FontId> {
        self.0.font_id(descriptor)
    }

    fn font_metrics(&self, font_id: FontId) -> FontMetrics {
        self.0.font_metrics(font_id)
    }

    fn typographic_bounds(&self, font: FontId, glyph: GlyphId) -> gpui::Result<Bounds<f32>> {
        self.0.typographic_bounds(font, glyph)
    }

    fn advance(&self, font: FontId, glyph: GlyphId) -> gpui::Result<Size<f32>> {
        self.0.advance(font, glyph)
    }

    fn glyph_for_char(&self, font: FontId, character: char) -> Option<GlyphId> {
        self.0.glyph_for_char(font, character)
    }

    fn glyph_raster_bounds(
        &self,
        params: &RenderGlyphParams,
    ) -> gpui::Result<Bounds<DevicePixels>> {
        #[allow(clippy::cast_possible_wrap)]
        let code = DevicePixels(params.glyph_id.0 as i32);
        Ok(Bounds::new(
            point(DevicePixels(0), DevicePixels(-code.0)),
            size(DevicePixels(1), code),
        ))
    }

    fn rasterize_glyph(
        &self,
        _: &RenderGlyphParams,
        bounds: Bounds<DevicePixels>,
    ) -> gpui::Result<(Size<DevicePixels>, Vec<u8>)> {
        Ok((bounds.size, Vec::new()))
    }

    fn layout_line(&self, text: &str, font_size: Pixels, runs: &[FontRun]) -> LineLayout {
        let mut layout = self.0.layout_line(text, font_size, runs);
        for run in &mut layout.runs {
            run.glyphs = std::mem::take(&mut run.glyphs)
                .into_iter()
                .map(|mut glyph| {
                    if let Some(character) = text[glyph.index..].chars().next() {
                        glyph.id = GlyphId(u32::from(character));
                        glyph.is_emoji = false;
                    }
                    glyph
                })
                .collect();
        }
        layout
    }

    fn recommended_rendering_mode(&self, font: FontId, size: Pixels) -> TextRenderingMode {
        self.0.recommended_rendering_mode(font, size)
    }
}

struct Field {
    style: Style,
    input: Entity<TextInput>,
    width: Pixels,
    warning: Option<&'static str>,
}

impl Render for Field {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let site = Site {
            host: NAME.into(),
            port: PORT.into(),
            rest: "/reference".into(),
            warning: self.warning.map(Into::into),
        };
        Stack::new(&self.style)
            .direction(Direction::Column)
            .width(self.width)
            .child(find::address(
                &self.style,
                "address",
                &self.input,
                muxy_ui::empty(),
                Some(site),
            ))
    }
}

fn shown(text: &str) -> Shown {
    if let Some(path) = text.strip_prefix(&format!("{NAME}{PORT}")) {
        if path.is_empty() {
            return Shown::NameAndPort;
        }
        assert!(path.starts_with(['/', '…']), "{text}");
        return Shown::NameAndPortAndPath;
    }
    if text == NAME {
        return Shown::Name;
    }
    let end = text.strip_prefix('…');
    assert!(end.is_some_and(|end| NAME.ends_with(end)), "{text}");
    Shown::CutName
}

#[test]
fn a_narrowing_address_drops_the_path_then_the_port_and_only_then_cuts_the_name() {
    let drawn = Drawn::default();
    let recorder = drawn.clone();
    let mut cx = HeadlessAppContext::with_platform(
        Arc::new(Spelling(NoopTextSystem)),
        Arc::new(muxy_ui::assets::Assets::default()),
        move || {
            Ok(Some(Box::new(Recorder {
                atlas: Arc::new(HeadlessAtlas::default()),
                drawn: recorder.clone(),
            })))
        },
    );
    let window = cx
        .open_window(size(px(800.0), px(100.0)), |_, cx| {
            let style = Style::new(
                Theme::from_scheme(&ColorScheme::default()).into(),
                Metrics::new(1.0),
            );
            let input =
                cx.new(|cx| TextInput::new(find::input_style(&style.theme, &style.metrics), cx));
            cx.new(|_| Field {
                style,
                input,
                width: px(600.0),
                warning: None,
            })
        })
        .expect("headless window");

    let mut start = None;
    for warning in [None, Some("Not secure")] {
        let mut seen = Vec::new();
        for width in (60_u16..=600).rev().step_by(3) {
            cx.update_window(window.into(), |view, window, cx| {
                if let Ok(view) = view.downcast::<Field>() {
                    view.update(cx, |view, cx| {
                        view.width = px(width.into());
                        view.warning = warning;
                        cx.notify();
                    });
                }
                window.draw(cx).clear(cx);
            })
            .expect("draw");
            cx.capture_screenshot(window.into()).expect("scene");
            let glyphs = drawn.0.lock().expect("glyphs").clone();
            let first = glyphs.first().expect("text").0;
            assert_eq!(*start.get_or_insert(first), first, "at {width}");
            let text: String = glyphs
                .iter()
                .map(|(_, character)| *character)
                .filter(|character| *character != ' ')
                .collect();
            if let Some(address) = text.strip_prefix("Notsecure") {
                assert!(shown(address) >= Shown::NameAndPort, "{text} at {width}");
            } else {
                seen.push(shown(&text));
            }
        }
        seen.dedup();
        if warning.is_none() {
            assert_eq!(
                seen,
                [
                    Shown::NameAndPortAndPath,
                    Shown::NameAndPort,
                    Shown::Name,
                    Shown::CutName
                ]
            );
        }
    }
}
