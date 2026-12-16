from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
APP = ROOT / "crates/muxy-app-next/src"
UI = ROOT / "crates/muxy-ui-next/src"
STYLE = set("""
    w h width height size min_w min_h max_w max_h min_width min_height max_width max_height
    w_frac h_frac min_w_frac min_h_frac max_w_frac max_h_frac flex_basis icon_size
    font font_size text_size line_height padding pad px py pt pb pl pr margin mx my mt mb ml mr
    gap gaps row_gap column_gap radius corners corner_radius hover_radius group_radius
    border border_sides border_gradient border_width outline focus_ring shadow drop_shadow
    color colors bg background fill stroke text_color icon_color border_color background_color
    hover hover_fill hover_border hover_color press press_fill press_border press_color
    group_color group_fill group_border gradient linear_gradient radial_gradient opacity layer_opacity
    scaled weight tracking lh gutter inner_border anchored_margin layer_margin submenu_min_width
    hover_width min_thumb track_inset keycap_shape focus_visible_within_ring clip_rounded alpha
    delay skip_delay duration with_duration hover_delays hold fade motion transition transition_motion
    hover_motion press_motion group_motion opacity_motion frame_motion token_motion
""".split())
TOKEN = re.compile(
    r'//[^\n]*|/\*.*?\*/|\'(?:\\.|[^\\\'])\''
    r'|(?P<string>r(?P<hashes>\#*)".*?"(?P=hashes)|"(?:\\.|[^"\\])*")'
    r'|\.\s*(?P<method>[a-z_]\w*)\s*\('
    r'|(?P<constructor>\b(?:Color|TextStyle|Spring|Curve|Transition|Duration)\s*::\s*[a-z_]\w*)\s*\('
    r'|(?:(?P<dimension>\b(?i:(?:\w+_)?(?:width|height|size|radius|gap|padding|margin|indent|duration)))'
    r'\s*(?::\s*(?:f32|f64|u16|u32)\s*)?[:=]\s*-?\s*)?'
    r'(?P<number>(?<![\w.])(?:0x[\da-fA-F_]+|0b[01_]+|0o[0-7_]+|'
    r'\d[\d_]*(?:\.[\d_]*)?(?:[eE][+-]?[\d_]+)?)(?:[iu](?:8|16|32|64|128|size)|f32|f64)?)'
    r'|(?P<color>\bColor\s*::\s*[A-Z][A-Z_]*\b)'
    r'|[()]',
    re.DOTALL,
)
ZERO = re.compile(r'0+\.?0*(?:[eE][+-]?\d+)?(?:[iu]\w+|f32|f64)?')
HEX = re.compile(r'"#(?:[\da-fA-F]{3,4}|[\da-fA-F]{6}|[\da-fA-F]{8})"')


def violations(source, *, components=False):
    stack = []
    for token in TOKEN.finditer(source):
        value = token.group()
        scope = stack[-1] if stack else None
        if value == ")" and stack:
            stack.pop()
        elif token["constructor"]:
            constructor = token["constructor"]
            if not components and constructor.startswith("Duration"):
                constructor = None
            stack.append(scope or constructor)
        elif value == "(" or token["method"]:
            name = (token["method"] or "").removeprefix("set_")
            stack.append(name if name in STYLE else scope)
        elif token["number"]:
            if components and token["dimension"]:
                scope = token["dimension"]
            number = token["number"]
            if scope and not ZERO.fullmatch(number.replace("_", "")):
                yield source.count("\n", 0, token.start("number")) + 1, scope, number
        elif token["color"] or scope and token["string"] and HEX.search(value):
            yield source.count("\n", 0, token.start()) + 1, scope or "Color", value


def sources():
    yield from APP.rglob("*.rs")
    for path in UI.rglob("*.rs"):
        if path not in (UI / "theme.rs", UI / "motion.rs") and UI / "theme" not in path.parents:
            yield path


def main():
    failed = False
    for path in sorted(sources()):
        for line, method, value in violations(path.read_text(encoding="utf-8"), components=UI in path.parents):
            print(f"{path.relative_to(ROOT)}:{line}: use a muxy-ui-next token for {value} in {method}",
                  file=sys.stderr)
            failed = True
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
