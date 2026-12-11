"""The link preview image (public/og.png, 1200 x 630): python3 tools/og.py
Drawn at twice the size and scaled down. Needs Pillow and Urbanist in ~/Library/Fonts."""
import os
from PIL import Image, ImageDraw, ImageFilter, ImageFont

S = 2  # drawn at 2x
W, H, U = 1200 * S, 630 * S, 80 * S
INK, PAPER, ACCENT, MUTED = (18, 18, 18), (255, 255, 255), (204, 0, 89), (255, 255, 255, 166)
fonts = os.path.expanduser('~/Library/Fonts')
font = lambda weight, size: ImageFont.truetype(f'{fonts}/Urbanist-{weight}.ttf', size * S)

img = Image.new('RGBA', (W, H), INK + (255,))

# Magenta light from the top left corner, and the beam.
light = Image.new('RGBA', (W, H), (0, 0, 0, 0))
d = ImageDraw.Draw(light)
d.ellipse((-9 * U, -6 * U, 9 * U, 6 * U), fill=ACCENT + (92,))
d.polygon([(2 * U, -U), (5 * U, -U), (9 * U, 7 * U), (5 * U, 7 * U)], fill=(255, 92, 157, 26))
img.alpha_composite(light.filter(ImageFilter.GaussianBlur(110 * S)))

# The grid, fading away from the corner, with a few lit cells.
grid = Image.new('RGBA', (W, H), (0, 0, 0, 0))
d = ImageDraw.Draw(grid)
for x in range(U, W, U):
    d.line((x, 0, x, H), fill=(255, 255, 255, 28), width=S)
for y in range(U, H, U):
    d.line((0, y, W, y), fill=(255, 255, 255, 28), width=S)
for x, y, color in [(2, 0, (255, 255, 255, 14)), (4, 1, (255, 255, 255, 10)), (1, 2, ACCENT + (46,)), (6, 2, (255, 255, 255, 10))]:
    d.rectangle((x * U, y * U, (x + 1) * U, (y + 1) * U), fill=color)
fade = Image.new('L', (W, H), 0)
ImageDraw.Draw(fade).ellipse((-14 * U, -9 * U, 14 * U, 9 * U), fill=255)
grid.putalpha(Image.composite(grid.getchannel('A'), Image.new('L', (W, H), 0), fade.filter(ImageFilter.GaussianBlur(160 * S))))
img.alpha_composite(grid)

d = ImageDraw.Draw(img)
X = 80 * S

# The mark (four cells, the right one lit) and the name.
def cell(points, color, at, k):
    d.polygon([(at[0] + x * k, at[1] + y * k) for x, y in points], fill=color)
k = 44 * S / 24
at = (X, 72 * S)
cell([(12, 1), (17.16, 6.16), (12, 11.31), (6.84, 6.16)], PAPER, at, k)
cell([(6.16, 6.84), (11.31, 12), (6.16, 17.16), (1, 12)], PAPER, at, k)
cell([(12, 12.69), (17.16, 17.84), (12, 23), (6.84, 17.84)], PAPER, at, k)
cell([(17.84, 6.84), (23, 12), (17.84, 17.16), (12.69, 12)], ACCENT, at, k)
d.text((X + 58 * S, 72 * S + 22 * S), 'Kite', font=font('Bold', 44), fill=PAPER, anchor='lm')

# The line: bold, then light magenta, on two rows.
big = font('Bold', 84)
d.text((X, 318 * S), 'The browser', font=big, fill=PAPER, anchor='ls')
d.text((X, 412 * S), 'your agents', font=big, fill=PAPER, anchor='ls')
x = X + d.textlength('your agents ', font=big)
light_face = font('Light', 84)
d.text((x, 412 * S), 'work in', font=light_face, fill=ACCENT, anchor='ls')
d.text((x + d.textlength('work in', font=light_face), 412 * S), '.', font=light_face, fill=PAPER, anchor='ls')

# The one button: white, with the arrow.
label = font('SemiBold', 30)
w = d.textlength('Download now', font=label)
top, height = 476 * S, 76 * S
d.rounded_rectangle((X, top, X + w + 108 * S, top + height), radius=12 * S, fill=PAPER)
d.text((X + 34 * S, top + height / 2), 'Download now', font=label, fill=INK, anchor='lm')
ax, ay, a = X + w + 54 * S, top + height / 2 + 9 * S, 18 * S
d.line((ax, ay, ax + a, ay - a), fill=INK, width=3 * S)
d.line((ax + 4 * S, ay - a, ax + a, ay - a, ax + a, ay - 4 * S), fill=INK, width=3 * S, joint='curve')

out = os.path.join(os.path.dirname(__file__), '..', 'public', 'og.png')
img.convert('RGB').resize((1200, 630), Image.LANCZOS).save(out, optimize=True)
print(os.path.normpath(out))
