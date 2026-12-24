"""Draws assets/oyshot.ico: a dark key with crop corners in the program's teal. Each size is drawn on its own."""
from pathlib import Path
from PIL import Image, ImageDraw

SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]
OUT = Path(__file__).resolve().parent.parent / "assets"


def icon(n):
    k = 8 if n < 128 else 4
    s = n * k
    img = Image.new("RGBA", (s, s))
    body = Image.new("RGBA", (s, s))
    for y in range(s):                                  # a rubber key: lighter on top
        t = y / s
        body.paste(tuple(round(a + (b - a) * t) for a, b in zip((44, 52, 66), (20, 24, 32))) + (255,), (0, y, s, y + 1))
    mask = Image.new("L", (s, s))
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, s - 1, s - 1), radius=s * .23, fill=255)
    img.paste(body, (0, 0), mask)
    d = ImageDraw.Draw(img)
    if n >= 32:
        d.rounded_rectangle((k / 2, k / 2, s - 1 - k / 2, s - 1 - k / 2), radius=s * .23, outline=(255, 255, 255, 34), width=k)
    w = max(k * round(n * .08), k * 2)                 # whole pixels at the small sizes
    a, b = k * round(n * .22), s - k * round(n * .22)
    arm = k * round(n * .23)
    ink = (72, 190, 198, 255)
    for x, dx in ((a, 1), (b, -1)):
        for y, dy in ((a, 1), (b, -1)):
            d.rounded_rectangle(sorted_box(x, y, x + dx * arm, y + dy * w), radius=w * .3, fill=ink)
            d.rounded_rectangle(sorted_box(x, y, x + dx * w, y + dy * arm), radius=w * .3, fill=ink)
    r = s * .085
    d.ellipse((s / 2 - r, s / 2 - r, s / 2 + r, s / 2 + r), fill=(243, 243, 243, 255))
    return img.resize((n, n), Image.LANCZOS)


def sorted_box(x0, y0, x1, y1):
    return min(x0, x1), min(y0, y1), max(x0, x1), max(y0, y1)


frames = [icon(n) for n in SIZES]
frames[-1].save(OUT / "oyshot.ico", append_images=frames[:-1], sizes=[(n, n) for n in SIZES])
sheet = Image.new("RGBA", (sum(SIZES) + 10 * len(SIZES), 270), (120, 120, 120, 255))
x = 5
for f in frames:
    sheet.alpha_composite(f, (x, 5))
    x += f.width + 10
sheet.save(OUT.parent / "out/icon-sheet.png")
