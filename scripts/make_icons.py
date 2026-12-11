"""Draws Aesplin's icons.

- App icon: the Aesplin brand artwork (src-tauri/icons/brand-source.jpg) on a
  white rounded tile with a blue edge. Also the logo in the window header.
- Tray icons: a simple microphone, which stays legible at 16 px and shows
  the recording state (red) and transcribing state (amber).

Run from the repo root:  python3 scripts/make_icons.py
Then regenerate the platform icon sizes from src-tauri/icons/icon-source.png:
    bunx tauri icon src-tauri/icons/icon-source.png
Needs Pillow.
"""

from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parent.parent
RES = ROOT / "src-tauri" / "resources"
ICONS = ROOT / "src-tauri" / "icons"

BLUE = (31, 111, 209, 255)

RED = (220, 38, 38, 255)
AMBER = (217, 119, 6, 255)
WHITE = (255, 255, 255, 255)
BLACK = (20, 20, 20, 255)
CLEAR = (0, 0, 0, 0)

S = 512  # drawing size; downscaled for smooth edges


def mic(draw: ImageDraw.ImageDraw, color, cx: float, cy: float, scale: float, filled=True):
    """A microphone centred on (cx, cy); scale 1.0 is about 300 px tall."""
    w = 120 * scale  # capsule width
    h = 190 * scale  # capsule height
    top = cy - 150 * scale
    lw = max(2, int(26 * scale))
    box = (cx - w / 2, top, cx + w / 2, top + h)
    if filled:
        draw.rounded_rectangle(box, radius=w / 2, fill=color)
    else:
        draw.rounded_rectangle(box, radius=w / 2, outline=color, width=lw)
    # Holder arc
    r = 105 * scale
    arc_cy = top + h * 0.55
    draw.arc((cx - r, arc_cy - r, cx + r, arc_cy + r), start=0, end=180, fill=color, width=lw)
    # Stem and base
    stem_top = arc_cy + r - lw / 2
    stem_bottom = cy + 125 * scale
    draw.rectangle((cx - lw / 2, stem_top, cx + lw / 2, stem_bottom), fill=color)
    draw.rounded_rectangle(
        (cx - 70 * scale, stem_bottom - lw / 2, cx + 70 * scale, stem_bottom + lw / 2),
        radius=lw / 2,
        fill=color,
    )


def canvas():
    img = Image.new("RGBA", (S, S), CLEAR)
    return img, ImageDraw.Draw(img)


def save(img: Image.Image, path: Path, size: int):
    img.resize((size, size), Image.LANCZOS).save(path)
    print("wrote", path.relative_to(ROOT))


def plain_mic(color):
    img, d = canvas()
    mic(d, color, S / 2, S / 2, 1.45)
    return img


def disc_with_mic(disc_color, mic_color):
    img, d = canvas()
    d.ellipse((8, 8, S - 8, S - 8), fill=disc_color)
    mic(d, mic_color, S / 2, S / 2 + 6, 1.05)
    return img


def disc_with_dots(disc_color, dot_color):
    img, d = canvas()
    d.ellipse((8, 8, S - 8, S - 8), fill=disc_color)
    r = 34
    for dx in (-110, 0, 110):
        d.ellipse((S / 2 + dx - r, S / 2 - r, S / 2 + dx + r, S / 2 + r), fill=dot_color)
    return img


def with_badge(img: Image.Image, badge_color):
    d = ImageDraw.Draw(img)
    r = 115
    cx, cy = S - r - 6, S - r - 6
    d.ellipse((cx - r - 18, cy - r - 18, cx + r + 18, cy + r + 18), fill=CLEAR)
    d.ellipse((cx - r, cy - r, cx + r, cy + r), fill=badge_color)
    d.rounded_rectangle((cx - 16, cy - 72, cx + 16, cy + 22), radius=14, fill=WHITE)
    d.ellipse((cx - 17, cy + 40, cx + 17, cy + 74), fill=WHITE)
    return img


def cut_out(img: Image.Image) -> Image.Image:
    """Makes white pixels transparent (mic punched out of a disc)."""
    px = img.load()
    for y in range(img.height):
        for x in range(img.width):
            r, g, b, a = px[x, y]
            if a and r > 250 and g > 250 and b > 250:
                px[x, y] = CLEAR
    return img


def main():
    # Tray, dark taskbar (light icons) and light taskbar (dark icons).
    save(plain_mic(WHITE), RES / "tray_idle.png", 64)
    save(plain_mic(BLACK), RES / "tray_idle_dark.png", 64)
    save(cut_out(disc_with_mic(RED, WHITE)), RES / "tray_recording.png", 64)
    save(cut_out(disc_with_mic(RED, WHITE)), RES / "tray_recording_dark.png", 64)
    save(cut_out(disc_with_dots(AMBER, WHITE)), RES / "tray_transcribing.png", 64)
    save(cut_out(disc_with_dots(AMBER, WHITE)), RES / "tray_transcribing_dark.png", 64)
    save(with_badge(plain_mic(WHITE), AMBER), RES / "tray_idle_warning.png", 64)
    save(with_badge(plain_mic(BLACK), AMBER), RES / "tray_idle_warning_dark.png", 64)
    # Coloured set (Linux).
    save(plain_mic(BLUE), RES / "handy.png", 64)
    save(with_badge(plain_mic(BLUE), AMBER), RES / "handy_warning.png", 64)
    save(cut_out(disc_with_mic(RED, WHITE)), RES / "recording.png", 64)
    save(cut_out(disc_with_dots(AMBER, WHITE)), RES / "transcribing.png", 64)

    # App icon and header logo from the brand artwork.
    brand_icon(thicken=9).save(ICONS / "icon-source.png")
    print("wrote", (ICONS / "icon-source.png").relative_to(ROOT))
    save(brand_icon(thicken=1), ROOT / "public" / "aesplin-logo.png", 128)


def brand_icon(thicken: int) -> Image.Image:
    """The brand artwork's head-and-hammer crop on a rounded white tile."""
    art = Image.open(ICONS / "brand-source.jpg").convert("L").crop((300, 40, 1960, 1700))
    lines = art.point(lambda p: 255 if p < 140 else 0)
    if thicken > 1:
        # Heavier lines survive the downscale to taskbar sizes.
        lines = lines.filter(ImageFilter.MaxFilter(thicken))
    size = 1024
    art_size = int(size * 0.84)
    lines = lines.resize((art_size, art_size), Image.LANCZOS)
    tile = Image.new("RGBA", (size, size), CLEAR)
    box = (8, 8, size - 8, size - 8)
    ImageDraw.Draw(tile).rounded_rectangle(box, radius=200, fill=WHITE, outline=BLUE, width=28)
    offset = (size - art_size) // 2
    tile.paste(Image.new("RGBA", lines.size, BLACK), (offset, offset + 10), lines)
    mask = Image.new("L", (size, size), 0)
    ImageDraw.Draw(mask).rounded_rectangle(box, radius=200, fill=255)
    tile.putalpha(Image.composite(tile.getchannel("A"), Image.new("L", (size, size), 0), mask))
    return tile

if __name__ == "__main__":
    main()
