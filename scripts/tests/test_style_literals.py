import importlib.util
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location("style", Path(__file__).parents[1] / "check-style-literals.py")
STYLE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(STYLE)


class StyleLiteralTests(unittest.TestCase):
    def test_scans_nested_components_but_excludes_token_modules(self):
        with TemporaryDirectory() as root:
            ui, app = Path(root) / "ui", Path(root) / "app"
            for path in (ui / "theme.rs", ui / "theme/palette.rs", ui / "motion.rs",
                         ui / "overlay/menu.rs", app / "view.rs"):
                path.parent.mkdir(parents=True, exist_ok=True)
                path.touch()
            with patch.multiple(STYLE, UI=ui, APP=app):
                self.assertCountEqual(STYLE.sources(), [ui / "overlay/menu.rs", app / "view.rs"])

    def test_catches_style_constructors_without_flagging_app_timers(self):
        source = '''
        let ink = Color::srgb(0x123456);
        let font = TextStyle::new(m.scaled(13.0), weight);
        let motion = Curve::tween(0.12, easing);
        let delay = Duration::from_millis(250);
        const MENU_WIDTH: f32 = 200.0;
        style.row_height = 30.0;
        '''
        self.assertEqual(list(STYLE.violations(source, components=True)), [
            (2, "Color::srgb", "0x123456"), (3, "scaled", "13.0"),
            (4, "Curve::tween", "0.12"), (5, "Duration::from_millis", "250"),
            (6, "MENU_WIDTH", "200.0"), (7, "row_height", "30.0"),
        ])
        self.assertEqual(list(STYLE.violations("tick(Duration::from_millis(20))")), [])

    def test_reports_nested_and_multiline_literals_in_any_argument(self):
        source = '''
        row().size(width(), -8.0_f32).padding(px(12)).gaps(
            m.space_4(), 1e1).set_radius(2)
            .border(m.stroke(), Color::srgb(0xff_44_22))
            .fill(Color::WHITE).color(hex("#abc"))
        '''
        self.assertEqual(list(STYLE.violations(source)), [
            (2, "size", "8.0_f32"), (2, "padding", "12"), (3, "gaps", "1e1"),
            (3, "radius", "2"), (4, "border", "0xff_44_22"),
            (5, "fill", "Color::WHITE"), (5, "color", '"#abc"'),
        ])

    def test_ignores_zero_tokens_strings_and_unrelated_calls(self):
        source = '''
        col().size(0, 0.0f32).px(m.space_8()).fill(k.c.layer_01)
            .child(text(r#".w(3)"#)).grow(1.0).child(text("#abcdef"))
            .border(0.0, theme().border).h(dimensions.1)
        '''
        self.assertEqual(list(STYLE.violations(source)), [])


if __name__ == "__main__":
    unittest.main()
