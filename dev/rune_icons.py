"""Writes the Rune shell's icons: the Material Symbols the egui app draws, as SVG paths.

    python dev/rune_icons.py

Reads the rounded fonts inside the `egui_material_icons` crate Cargo already downloaded, so both
shells draw the same shapes, and keeps only the glyphs named below. Needs `fonttools`.
Material Symbols is Google's, under Apache-2.0.
"""

import re
import sys
from pathlib import Path

from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "crates/rune-shell/src/ui/icons.rs"
CRATE = "egui_material_icons-0.9.0"

FILLED = """
account_circle add add_to_queue arrow_back arrow_downward arrow_drop_down arrow_upward
aspect_ratio audiotrack cast cast_connected check check_box check_box_outline_blank check_circle
chevron_left chevron_right close closed_caption cloud_done cloud_off computer content_copy delete
dns download download_done downloading edit error expand_less expand_more fast_forward fast_rewind
favorite folder forward_5 forward_10 forward_30 fullscreen fullscreen_exit groups hide_image home home_storage info layers
replay_5 replay_10 replay_30
library_music link_off logout more_horiz more_vert movie open_in_full open_in_new palette pause
person phonelink picture_in_picture_alt play_arrow play_circle playlist_add playlist_play
queue_music queue_play_next refresh remove repeat repeat_one replay restart_alt search settings
shuffle skip_next skip_previous speaker_group star storage subtitles swap_horiz sync translate
tune tv undo video_library view_list visibility visibility_off volume_down volume_off volume_up
warning watch_later
""".split()
OUTLINE = ["check", "check_circle", "chevron_right", "delete", "error", "favorite", "info"]


def paths(font_file, names, codepoints):
    font = TTFont(font_file)
    glyphs, cmap = font.getGlyphSet(), font.getBestCmap()
    em = font["head"].unitsPerEm
    # The icon's square stands on the font's descent.
    bottom = (font["hhea"].ascent + font["hhea"].descent - em) / 2
    scale = 24 / em
    for name in names:
        pen = SVGPathPen(glyphs, ntos=lambda v: f"{v:.2f}".rstrip("0").rstrip("."))
        flip = TransformPen(pen, (scale, 0, 0, -scale, 0, 24 + bottom * scale))
        glyphs[cmap[codepoints[name]]].draw(flip)
        yield name, pen.getCommands()


def main():
    found = sorted(Path.home().glob(f".cargo/registry/src/*/{CRATE}"))
    if not found:
        sys.exit(f"{CRATE} isn't downloaded: run `cargo fetch` first")
    crate = found[0]
    codepoints = {}
    for line in (crate / "MaterialSymbolsRounded-Regular.codepoints").read_text().splitlines():
        name, code = line.split()
        codepoints[name] = int(code, 16)
    out = [
        "//! The icons: Material Symbols Rounded (Google, Apache-2.0), as the egui app draws them.",
        "//! Written by `dev/rune_icons.py`; add a name there, not here.",
        "",
        "#![allow(dead_code, reason = \"the set is generated whole\")]",
        "",
        "use rune::Icon;",
        "",
        "const fn symbol(name: &'static str, body: &'static str) -> Icon {",
        "    Icon { name, view: 24., body }",
        "}",
    ]
    filled = paths(crate / "MaterialSymbolsRounded_Filled-Regular.ttf", FILLED, codepoints)
    outline = paths(crate / "MaterialSymbolsRounded-Regular.ttf", OUTLINE, codepoints)
    for suffix, found in (("", filled), ("_outline", outline)):
        for name, path in found:
            const = re.sub(r"\W", "_", name + suffix).upper()
            out.append(f'\npub static {const}: Icon = symbol(\n    "{name}{suffix}",\n    r#"<path d="{path}" fill="currentColor"/>"#,\n);')
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text("\n".join(out) + "\n", encoding="utf-8", newline="\n")
    print(f"{OUT.relative_to(ROOT)}: {len(FILLED) + len(OUTLINE)} icons, {OUT.stat().st_size} bytes")


if __name__ == "__main__":
    main()
