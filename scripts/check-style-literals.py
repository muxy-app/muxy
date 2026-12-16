from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "crates/muxy-app-next/src"
STYLE = set("""
    w h width height size min_w min_h max_w max_h min_width min_height max_width max_height
    w_frac h_frac min_w_frac min_h_frac max_w_frac max_h_frac flex_basis icon_size
    font font_size text_size line_height padding pad px py pt pb pl pr margin mx my mt mb ml mr
    gap gaps row_gap column_gap radius corners corner_radius hover_radius group_radius
    border border_sides border_gradient border_width outline focus_ring shadow drop_shadow
    color colors bg background fill stroke text_color icon_color border_color background_color
    hover hover_fill hover_border hover_color press press_fill press_border press_color
    group_color group_fill group_border gradient linear_gradient radial_gradient opacity layer_opacity
""".split())
TOKEN = re.compile(
    r'//[^\n]*|/\*.*?\*/|\'(?:\\.|[^\\\'])\''
    r'|(?P<string>r(?P<hashes>\#*)".*?"(?P=hashes)|"(?:\\.|[^"\\])*")'
    r'|\.\s*(?P<method>[a-z_]\w*)\s*\('
    r'|(?P<number>(?<![\w.])(?:0x[\da-fA-F_]+|0b[01_]+|0o[0-7_]+|'
    r'\d[\d_]*(?:\.[\d_]*)?(?:[eE][+-]?[\d_]+)?)(?:[iu](?:8|16|32|64|128|size)|f32|f64)?)'
    r'|(?P<color>\bColor\s*::\s*[A-Z][A-Z_]*\b)'
    r'|[()]',
    re.DOTALL,
)
ZERO = re.compile(r'0+\.?0*(?:[eE][+-]?\d+)?(?:[iu]\w+|f32|f64)?')
HEX = re.compile(r'"#(?:[\da-fA-F]{3,4}|[\da-fA-F]{6}|[\da-fA-F]{8})"')


def violations(source):
    stack = []
    for token in TOKEN.finditer(source):
        value = token.group()
        if value == ")" and stack:
            stack.pop()
        elif value == "(" or token["method"]:
            name = (token["method"] or "").removeprefix("set_")
            parent = stack[-1] if stack else None
            stack.append(name if name in STYLE else parent)
        elif stack and stack[-1] and (
            token["color"]
            or token["number"] and not ZERO.fullmatch(value.replace("_", ""))
            or token["string"] and HEX.search(value)
        ):
            yield source.count("\n", 0, token.start()) + 1, stack[-1], value


def main():
    failed = False
    for path in sorted(SOURCE.rglob("*.rs")):
        for line, method, value in violations(path.read_text(encoding="utf-8")):
            print(f"{path.relative_to(ROOT)}:{line}: use a muxy-ui-next token for {value} in .{method}()",
                  file=sys.stderr)
            failed = True
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
