"""Writes the shells' icons: Material Symbols as SVG paths, for the desktop shell (Rust) and the
Android app (Kotlin).

    python dev/rune_icons.py

Takes the rounded fonts from the pinned `egui_material_icons` crate, which carries them, so both
shells draw the same shapes, and keeps only the glyphs named below. Needs `fonttools`.
Material Symbols is Google's, under Apache-2.0.
"""

import hashlib
import io
import re
import sys
import tarfile
import urllib.request
from pathlib import Path

from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "crates/rune-shell/src/ui/icons.rs"
KOTLIN = ROOT / "android/app/src/main/java/io/github/lgpy/tabbyfin/ui/Icons.kt"
CRATE = "egui_material_icons-0.9.0"
CRATE_URL = f"https://static.crates.io/crates/egui_material_icons/{CRATE}.crate"
CRATE_SHA256 = "a49b8d9217d02f0344160bff2f04fdc598f3244f65dc04ea7bf6ab74196d419c"

FILLED = """
account_circle add add_to_queue arrow_back arrow_downward arrow_drop_down arrow_upward
aspect_ratio audiotrack brightness_medium calendar_month cast cast_connected check check_box check_box_outline_blank check_circle
chevron_left chevron_right close closed_caption cloud_done cloud_off computer content_copy delete
dns download download_done downloading drag_handle edit error expand_less expand_more fast_forward fast_rewind high_quality history
favorite folder forward_5 forward_10 forward_30 fullscreen fullscreen_exit groups hide_image home home_storage info layers
replay_5 replay_10 replay_30
library_add library_music link_off lock lock_open logout more_horiz more_vert movie open_in_full open_in_new palette pause
person phonelink picture_in_picture_alt play_arrow play_circle playlist_add playlist_play
queue_music queue_play_next refresh remove repeat repeat_one replay restart_alt schedule search settings
shuffle skip_next skip_previous smartphone sort_by_alpha speed speaker_group star storage subtitles swap_horiz sync translate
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


def kotlin(symbols):
    out = [
        "// The icons: Material Symbols Rounded (Google, Apache-2.0), as the desktop draws them.",
        "// Written by dev/rune_icons.py; add a name there, not here.",
        "package io.github.lgpy.tabbyfin.ui",
        "",
        "import androidx.compose.ui.graphics.Color",
        "import androidx.compose.ui.graphics.SolidColor",
        "import androidx.compose.ui.graphics.vector.ImageVector",
        "import androidx.compose.ui.graphics.vector.addPathNodes",
        "import androidx.compose.ui.unit.dp",
        "",
        "private fun symbol(name: String, path: String): Lazy<ImageVector> = lazy(LazyThreadSafetyMode.NONE) {",
        "    ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f)",
        "        .addPath(addPathNodes(path), fill = SolidColor(Color.Black))",
        "        .build()",
        "}",
        "",
        "object Icons {",
    ]
    for name, path in symbols:
        const = "".join(word.capitalize() for word in name.split("_"))
        out.append(f'    val {const} by symbol("{name}", "{path}")')
    return "\n".join(out + ["}"]) + "\n"


def main():
    data = urllib.request.urlopen(CRATE_URL).read()
    if hashlib.sha256(data).hexdigest() != CRATE_SHA256:
        sys.exit(f"{CRATE_URL} isn't the pinned file")
    crate = tarfile.open(fileobj=io.BytesIO(data))

    def held(name):
        path = next(n for n in crate.getnames() if n.endswith("/" + name))
        return io.BytesIO(crate.extractfile(path).read())

    codepoints = {}
    for line in held("MaterialSymbolsRounded-Regular.codepoints").read().decode().splitlines():
        name, code = line.split()
        codepoints[name] = int(code, 16)
    out = [
        "//! The icons: Material Symbols Rounded (Google, Apache-2.0), as the Android app draws them.",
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
    filled = paths(held("MaterialSymbolsRounded_Filled-Regular.ttf"), FILLED, codepoints)
    outline = paths(held("MaterialSymbolsRounded-Regular.ttf"), OUTLINE, codepoints)
    symbols = [(name + suffix, path) for suffix, found in (("", filled), ("_outline", outline)) for name, path in found]
    for name, path in symbols:
        const = re.sub(r"\W", "_", name).upper()
        out.append(f'\npub static {const}: Icon = symbol(\n    "{name}",\n    r#"<path d="{path}" fill="currentColor"/>"#,\n);')
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text("\n".join(out) + "\n", encoding="utf-8", newline="\n")
    KOTLIN.write_text(kotlin(symbols), encoding="utf-8", newline="\n")
    print(f"{OUT.relative_to(ROOT)}: {len(FILLED) + len(OUTLINE)} icons, {OUT.stat().st_size} bytes")


if __name__ == "__main__":
    main()
