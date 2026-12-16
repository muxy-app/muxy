import importlib.util
from pathlib import Path
import unittest

SPEC = importlib.util.spec_from_file_location("style", Path(__file__).parents[1] / "check-style-literals.py")
STYLE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(STYLE)


class StyleLiteralTests(unittest.TestCase):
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
