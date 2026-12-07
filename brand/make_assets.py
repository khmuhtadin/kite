"""Kite's logo (concept A, "Grid kite"): four squares turned 45 degrees into a kite, one lit magenta, a tail of
three small squares. Writes brand/AppIcon-1024.png, brand/AppIcon.iconset, brand/kite.svg,
brand/kite-monochrome.svg and ui/assets/logos/kite.svg. Then: iconutil -c icns brand/AppIcon.iconset -o brand/Kite.icns
    python3 brand/make_assets.py
"""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parent
INK, WASH, MAGENTA, BEAM = (18, 18, 18), (61, 10, 34), (204, 0, 89), (230, 128, 172)

# The mark in a 192 box: each cell is a diamond (centre x, centre y); half its diagonal is 45.
CELLS = [(96, 45), (45, 96), (96, 147)]
LIT = (147, 96)
# The tail, from the kite's bottom tip down to the right: (centre x, centre y, half diagonal, opacity).
TAIL = [(120, 216, 14, 0.55), (146, 242, 10, 0.3), (168, 262, 6, None)]


def diamond(cx, cy, r):
    return [(cx, cy - r), (cx + r, cy), (cx, cy + r), (cx - r, cy)]


def icon(size):
    s = size * 2  # drawn at twice the size, then scaled down
    u = s / 1024
    tile = int(824 * u)  # the macOS icon grid: an 824 tile on a 1024 canvas
    k = tile / 320  # the design was drawn on a 320 tile
    art = Image.new("RGBA", (tile, tile), INK + (255,))

    # The dark magenta wash towards the bottom-right corner.
    wash = Image.new("RGBA", (tile, tile), WASH + (0,))
    px = wash.load()
    for y in range(tile):
        for x in range(tile):
            t = (0.8 * x + y) / (1.8 * tile)
            px[x, y] = WASH + (int(255 * max(0, (t - 0.5) / 0.5)),)
    art.alpha_composite(wash)

    # The beam of light from the top-left corner, blurred.
    beam = Image.new("RGBA", (tile, tile), (0, 0, 0, 0))
    ImageDraw.Draw(beam).polygon([(p[0] * k, p[1] * k) for p in [(0, 0), (110, 0), (250, 140), (140, 250), (0, 110)]], fill=BEAM + (80,))
    art.alpha_composite(beam.filter(ImageFilter.GaussianBlur(28 * k)))

    # Two faint grid lines each way, fading out along their length.
    lines = Image.new("RGBA", (tile, tile), (0, 0, 0, 0))
    d = ImageDraw.Draw(lines)
    w = max(1, round(k))
    for i, alpha in ((80, 36), (160, 28)):
        length = int((320 - i) * k)
        for t in range(length):
            fade = (255, 255, 255, int(alpha * (1 - t / length)))
            d.rectangle([i * k, t, i * k + w - 1, t], fill=fade)
            d.rectangle([t, i * k, t, i * k + w - 1], fill=fade)
    art.alpha_composite(lines)

    ox, oy = 64 * k, 44 * k  # where the mark's 192 box sits on the tile

    def at(points):
        return [(ox + x * k, oy + y * k) for x, y in points]

    # The lit cell's glow, then the cells.
    glow = Image.new("RGBA", (tile, tile), (0, 0, 0, 0))
    ImageDraw.Draw(glow).polygon(at(diamond(LIT[0], LIT[1] + 6, 45)), fill=MAGENTA + (150,))
    art.alpha_composite(glow.filter(ImageFilter.GaussianBlur(14 * k)))
    d = ImageDraw.Draw(art)
    for cx, cy in CELLS:
        d.polygon(at(diamond(cx, cy, 45)), fill=(255, 255, 255, 255))
    d.polygon(at(diamond(LIT[0], LIT[1], 45)), fill=MAGENTA + (255,))
    tail = Image.new("RGBA", (tile, tile), (0, 0, 0, 0))
    for cx, cy, r, a in TAIL:
        ImageDraw.Draw(tail).polygon(at(diamond(cx, cy, r)), fill=MAGENTA + (255,) if a is None else (255, 255, 255, int(255 * a)))
    art.alpha_composite(tail)

    # The rounded tile on a clear canvas.
    mask = Image.new("L", (tile, tile), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, tile - 1, tile - 1], radius=int(185 * u), fill=255)
    canvas = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    canvas.paste(art, ((s - tile) // 2, (s - tile) // 2), mask)
    return canvas.resize((size, size), Image.LANCZOS)


def svg(cells_fill, lit_fill):
    """The mark alone in a 24 box (no tail: it is for small sizes)."""
    k, o = 22 / 192, 1

    def path(cx, cy):
        p = [(o + x * k, o + y * k) for x, y in diamond(cx, cy, 45)]
        return "M" + " L".join(f"{x:.2f} {y:.2f}" for x, y in p) + " Z"

    cells = " ".join(path(cx, cy) for cx, cy in CELLS)
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">\n'
        f'  <path fill="{cells_fill}" d="{cells}"/>\n'
        f'  <path fill="{lit_fill}" d="{path(*LIT)}"/>\n'
        "</svg>\n"
    )


big = icon(1024)
big.save(ROOT / "AppIcon-1024.png")
iconset = ROOT / "AppIcon.iconset"
for points in (16, 32, 64, 128, 256, 512):
    for scale in (1, 2):
        name = f"icon_{points}x{points}{'@2x' if scale == 2 else ''}.png"
        big.resize((points * scale, points * scale), Image.LANCZOS).save(iconset / name)
(ROOT / "kite.svg").write_text(svg("#FFFFFF", "#CC0059"))
(ROOT / "kite-monochrome.svg").write_text(svg("#000000", "#000000"))
# In the app the mark is tinted with the text colour, so it is one colour there.
(ROOT.parent / "ui/assets/logos/kite.svg").write_text(svg("#000000", "#000000"))
