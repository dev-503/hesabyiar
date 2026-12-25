"""ساخت آیکون منبع (1024x1024) برای `cargo tauri icon`."""
from PIL import Image, ImageDraw

S = 1024
img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
d = ImageDraw.Draw(img)

# پس‌زمینه‌ی مربع گرد با گرادیان سبز-فیروزه‌ای
top = (13, 148, 136)
bottom = (15, 76, 92)
grad = Image.new("RGB", (S, S), top)
gd = ImageDraw.Draw(grad)
for y in range(S):
    t = y / (S - 1)
    c = tuple(int(top[i] + (bottom[i] - top[i]) * t) for i in range(3))
    gd.line([(0, y), (S, y)], fill=c)

mask = Image.new("L", (S, S), 0)
ImageDraw.Draw(mask).rounded_rectangle([0, 0, S - 1, S - 1], radius=210, fill=255)
img.paste(grad, (0, 0), mask)
d = ImageDraw.Draw(img)

# دفتر: صفحه‌ی سفید با گوشه‌ی تاخورده
white = (247, 250, 249)
ink = (15, 76, 92)
d.rounded_rectangle([236, 250, 788, 774], radius=54, fill=white)
# شیرازه‌ی سمت راست (لبه‌ی دفتر)
d.rounded_rectangle([712, 250, 788, 774], radius=54, fill=(226, 238, 236))
d.rectangle([712, 300, 788, 724], fill=(226, 238, 236))
d.line([(712, 250), (712, 774)], fill=(196, 214, 211), width=10)

# خطوط نوشته
for i, y in enumerate((372, 468, 564)):
    w = 360 if i < 2 else 240
    d.rounded_rectangle([312, y, 312 + w, y + 34], radius=17, fill=(148, 176, 172))

# سکه‌ی طلایی + تیک
cx, cy, r = 640, 606, 132
d.ellipse([cx - r, cy - r, cx + r, cy + r], fill=(250, 204, 21), outline=ink, width=12)
d.line([(cx - 62, cy + 6), (cx - 14, cy + 56), (cx + 68, cy - 52)], fill=ink, width=30, joint="curve")

img.save(r"H:\hesabyar\src-tauri\app-icon.png")
print("ok")
