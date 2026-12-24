"""Draws assets/oyshot.ico: a teal camera with selection corners. Each size is drawn on its own, edges on whole pixels."""
import math
from pathlib import Path
from PIL import Image, ImageDraw

SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]
OUT = Path(__file__).resolve().parent.parent / "assets"
TEAL, DEEP, WHITE = "#3FA6AD", "#1F6B73", "#F3F3F3"


def rounded(points):
    """Closed outline from (x, y, radius) corners."""
    out = []
    for i, (x, y, r) in enumerate(points):
        (ax, ay, _), (bx, by, _) = points[i - 1], points[(i + 1) % len(points)]
        la, lb = math.dist((ax, ay), (x, y)), math.dist((bx, by), (x, y))
        ux, uy, vx, vy = (ax - x) / la, (ay - y) / la, (bx - x) / lb, (by - y) / lb
        half = math.acos(ux * vx + uy * vy) / 2
        t, reach = r / math.tan(half), r / math.sin(half) / math.hypot(ux + vx, uy + vy)
        cx, cy = x + (ux + vx) * reach, y + (uy + vy) * reach
        a = math.atan2(y + uy * t - cy, x + ux * t - cx)
        turn = (math.atan2(y + vy * t - cy, x + vx * t - cx) - a + math.pi) % (2 * math.pi) - math.pi
        out += [(cx + r * math.cos(a + turn * j / 16), cy + r * math.sin(a + turn * j / 16)) for j in range(17)]
    return out


def icon(n):
    k = 8 if n < 128 else 4
    img = Image.new("RGBA", (n * k, n * k), (63, 166, 173, 0))
    d = ImageDraw.Draw(img)

    def px(v):
        return max(1, round(v * n))

    def shape(points, ink):
        # row by row: ImageDraw.polygon cuts the fractions off and spills over the edge
        line = rounded(points)
        for j in range(n * k):
            v = (j + .5) / k
            cuts = sorted(ax + (v - ay) * (bx - ax) / (by - ay)
                          for (ax, ay), (bx, by) in zip(line, line[1:] + line[:1]) if (ay <= v) != (by <= v))
            for a, b in zip(cuts[::2], cuts[1::2]):
                a, b = math.ceil(a * k - .5), math.ceil(b * k - .5) - 1
                if b >= a:
                    d.line((a, j, b, j), fill=ink)

    def disc(r, ink):
        d.ellipse(((c - r) * k, (y - r) * k, (c + r) * k - 1, (y + r) * k - 1), fill=ink)

    c = n / 2
    half, top, hump = px(.36), c - px(.3), px(.125)
    y, low, r, f = top + half, top + 2 * half, px(.12), hump * .45
    wide, narrow = px(.215), px(.145)
    shape([(0, top, r), (c - wide, top, f), (c - narrow, top - hump, f), (c + narrow, top - hump, f),
           (c + wide, top, f), (n, top, r), (n, low, r), (0, low, r)], TEAL)

    w, h = px(.405), px(.29 if n == 24 else .265)       # at 24 the frame is a little taller, so that its bars can be two pixels thick
    t, arm = max(px(.06), 2 if n >= 24 else 1), max(px(.15), 5 if n == 24 else 3)
    end, bend = (t * .49, px(.05)) if t > 1 else (0.01, 0.01)
    for sx, sy in ((-1, -1), (1, -1), (1, 1), (-1, 1)):
        x0, y0 = c + sx * w, y + sy * h
        x1, y1, x2, y2 = x0 - sx * t, y0 - sy * t, x0 - sx * arm, y0 - sy * arm
        shape([(x0, y0, bend), (x0, y2, end), (x1, y2, end), (x1, y1, max(.01, bend - t)), (x2, y1, end), (x2, y0, end)], WHITE)

    if n > 24:                                          # the dark ring needs room, the light stays
        disc(px(.2), DEEP)
    disc(px(.135) if n > 24 else px(.14), WHITE)
    return img.reduce(k)


if __name__ == "__main__":
    frames = [icon(n) for n in SIZES]
    frames[-1].save(OUT / "oyshot.ico", append_images=frames[:-1], sizes=[(n, n) for n in SIZES])
    sheet = Image.new("RGBA", (sum(SIZES) + 10 * len(SIZES), 270), (120, 120, 120, 255))
    x = 5
    for f in frames:
        sheet.alpha_composite(f, (x, 5))
        x += f.width + 10
    sheet.save(OUT.parent / "out/icon-sheet.png")
