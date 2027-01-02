"""Round 2 pictures from round2/raw/launcher-dark--<slug>.png.

Run: uv run --quiet --with pillow python3 -I make-round2.py
One labelled 2x crop per variant (selected row over an unselected one,
with recipe, measured hex and contrast against the surface 191919), and
an overview grid of all crops.
"""

from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

here = Path(__file__).resolve().parent / "round2"
raw = here / "raw"

SURFACE = (0x19, 0x19, 0x19)

# slug, recipe label, row hover used
VARIANTS = [
    ("today-n4", "today: neutral 4", "n3"),
    ("ref-n6", "reference: neutral 6", "n5"),
    ("t-a3-50", "n4 + accent3 50%", "n3"),
    ("t-a4-35", "n4 + accent4 35%", "n3"),
    ("t-a4-50", "n4 + accent4 50%", "n3"),
    ("t-a4-65", "n4 + accent4 65%", "n3"),
    ("t-a5-35", "n4 + accent5 35%", "n3"),
    ("t-a5-50", "n4 + accent5 50%", "n3"),
    ("t-a5-65", "n4 + accent5 65%", "n3"),
    ("t-a6-50", "n4 + accent6 50%", "n3"),
    ("t-a6-65", "n4 + accent6 65%", "n3"),
    ("t-a6-80", "n4 + accent6 80%", "n3"),
    ("b-i4-50", "n4 + blue4 50%", "n3"),
    ("b-i5-50", "n4 + blue5 50%", "n3"),
    ("b-i5-65", "n4 + blue5 65%", "n3"),
    ("b-i6-50", "n4 + blue6 50%", "n3"),
    ("w-n6-a6-20", "warm: n6 + accent6 20%", "n3"),
    ("w-n5-a9-5", "warm: n5 + accent9 5%", "n3"),
    ("d-a5-s50", "accent5, saturation x0.5", "n3"),
    ("d-a6-s50", "accent6, saturation x0.5", "n3"),
]
SELECTED = (128, 486, 828, 598)
OTHER = (128, 598, 828, 710)


def channel(v):
    v /= 255
    return v / 12.92 if v <= 0.03928 else ((v + 0.055) / 1.055) ** 2.4


def luminance(c):
    return 0.2126 * channel(c[0]) + 0.7152 * channel(c[1]) + 0.0722 * channel(c[2])


def ratio(a, b):
    hi, lo = sorted((luminance(a), luminance(b)), reverse=True)
    return (hi + 0.05) / (lo + 0.05)


font = ImageFont.load_default(size=24)
tiles = []
table = []
for slug, recipe, hover in VARIANTS:
    image = Image.open(raw / f"launcher-dark--{slug}.png").convert("RGB")
    colour = image.getpixel((800, 520))
    hexcode = "%02x%02x%02x" % colour
    r = ratio(colour, SURFACE)
    table.append((slug, recipe, hexcode, r, hover))
    a, b = image.crop(SELECTED), image.crop(OTHER)
    pair = Image.new("RGB", (a.width, a.height + b.height + 4), "#808080")
    pair.paste(a, (0, 0))
    pair.paste(b, (0, a.height + 4))
    pair = pair.resize((pair.width * 2, pair.height * 2), Image.NEAREST)
    head = 76
    tile = Image.new("RGB", (pair.width, pair.height + head), "#808080")
    draw = ImageDraw.Draw(tile)
    draw.text((8, 6), f"{recipe}", fill="#ffffff", font=font)
    draw.text((8, 40), f"#{hexcode}  {r:.2f}:1  hover {hover}", fill="#ffffff", font=font)
    tile.paste(pair, (0, head))
    tile.save(here / f"crop--{slug}.png")
    tiles.append(tile)

columns = 2
gap = 16
tw, th = tiles[0].size
rows = (len(tiles) + columns - 1) // columns
sheet = Image.new("RGB", (columns * tw + (columns + 1) * gap, rows * th + (rows + 1) * gap), "#808080")
for index, tile in enumerate(tiles):
    x = gap + (index % columns) * (tw + gap)
    y = gap + (index // columns) * (th + gap)
    sheet.paste(tile, (x, y))
sheet.save(here / "overview.png")

with open(here / "table.md", "w") as handle:
    handle.write("| variant | recipe | rendered hex | contrast vs surface 191919 | row_hover |\n|---|---|---|---|---|\n")
    for slug, recipe, hexcode, r, hover in table:
        handle.write(f"| {slug} | {recipe} | #{hexcode} | {r:.3f} | {hover} |\n")
print(open(here / "table.md").read())
