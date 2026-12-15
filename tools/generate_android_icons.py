"""Generates Paperlane's Android launcher icons (adaptive foreground + legacy PNGs).

Run from app/:  python tools/generate_android_icons.py
Needs Pillow (pip install pillow).
"""

from pathlib import Path

from PIL import Image, ImageDraw

RES = Path(__file__).resolve().parent.parent / "android" / "app" / "src" / "main" / "res"
ACCENT = (226, 98, 63, 255)
ACCENT_DARK = (201, 82, 49, 255)
PAPER = (251, 241, 226, 255)
FOLD = (247, 207, 191, 255)
INK_LINE = (196, 88, 58, 255)
TRANSPARENT = (0, 0, 0, 0)

DENSITIES = {
    "mdpi": 1.0,
    "hdpi": 1.5,
    "xhdpi": 2.0,
    "xxhdpi": 3.0,
    "xxxhdpi": 4.0,
}

SS = 4  # supersampling factor for smooth edges


def draw_paper(draw: ImageDraw.ImageDraw, cx: float, cy: float, w: float, h: float, unit: float):
    """Draws the folded paper sheet with three terracotta text lines."""
    x0, y0 = cx - w / 2, cy - h / 2
    x1, y1 = cx + w / 2, cy + h / 2
    fold = w * 0.30
    radius = w * 0.08
    body = [x0, y0, x1, y1]
    draw.rounded_rectangle(body, radius=radius, fill=PAPER)
    # Trim the top-right corner with the folded triangle.
    draw.polygon([(x1 - fold, y0 - 1), (x1 + 1, y0 - 1), (x1 + 1, y0 + fold)], fill=FOLD)
    draw.polygon([(x1 - fold, y0), (x1 - fold, y0 + fold), (x1, y0 + fold)], fill=FOLD)
    # Text lines.
    line_h = max(1.0, unit * 0.055)
    lx0, lx1 = x0 + w * 0.20, x1 - w * 0.20
    for i, frac in enumerate((0.50, 0.65, 0.80)):
        y = y0 + h * frac
        end = lx0 + (lx1 - lx0) * (0.55 if i == 2 else 1.0)
        draw.rounded_rectangle([lx0, y, end, y + line_h], radius=line_h / 2, fill=INK_LINE)


def legacy_icon(size: int, round_shape: bool) -> Image.Image:
    big = size * SS
    img = Image.new("RGBA", (big, big), TRANSPARENT)
    draw = ImageDraw.Draw(img)
    margin = big * 0.04
    box = [margin, margin, big - margin, big - margin]
    if round_shape:
        draw.ellipse(box, fill=ACCENT)
    else:
        draw.rounded_rectangle(box, radius=big * 0.22, fill=ACCENT)
    draw_paper(draw, big / 2, big / 2, big * 0.40, big * 0.54, big)
    return img.resize((size, size), Image.LANCZOS)


def foreground_icon(size: int) -> Image.Image:
    """108dp adaptive foreground: transparent, art kept inside the central safe zone."""
    big = size * SS
    img = Image.new("RGBA", (big, big), TRANSPARENT)
    draw = ImageDraw.Draw(img)
    draw_paper(draw, big / 2, big / 2, big * 0.33, big * 0.45, big)
    return img.resize((size, size), Image.LANCZOS)


def main():
    for density, scale in DENSITIES.items():
        folder = RES / f"mipmap-{density}"
        folder.mkdir(parents=True, exist_ok=True)
        legacy = int(round(48 * scale))
        adaptive = int(round(108 * scale))
        legacy_icon(legacy, False).save(folder / "ic_launcher.png")
        legacy_icon(legacy, True).save(folder / "ic_launcher_round.png")
        foreground_icon(adaptive).save(folder / "ic_launcher_foreground.png")
        print(f"{density}: legacy {legacy}px, foreground {adaptive}px")


if __name__ == "__main__":
    main()
