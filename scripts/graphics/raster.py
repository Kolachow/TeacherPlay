# Składa app.ico, BMP instalatora i przycięte PNG logo z eksportów Canva (design/final).
# Użycie: python -P -s raster.py <katalog_repo>   (Pillow w D:\DevTools\pylib)
import sys
from pathlib import Path
from PIL import Image

root = Path(sys.argv[1]); src = root / "design/final"; out = root / "assets/brand"
LZ = Image.LANCZOS

def scaled(path, size):
    return Image.open(path).convert("RGBA").resize((size, size), LZ)

# app.ico: 16/24/32 z wariantu uproszczonego, 48–256 z pełnego (źródła 1024 px).
small = src / "app-icon/app-icon-small-1024.png"; full = src / "app-icon/app-icon-1024.png"
imgs = [scaled(small, s) for s in (16, 24, 32)] + [scaled(full, s) for s in (48, 64, 128, 256)]
imgs[-1].save(out / "app.ico", format="ICO", sizes=[(i.width, i.height) for i in imgs], append_images=imgs[:-1])
scaled(full, 256).save(out / "app-icon-256.png")

# BMP Inno Setup (24-bit, bez przezroczystości): 100/125/150/200 %.
def bmp(path, base, name):
    im = Image.open(path).convert("RGBA")
    bg = Image.new("RGBA", im.size, (255, 255, 255, 255)); bg.alpha_composite(im)
    for pct in (100, 125, 150, 200):
        w, h = round(base[0] * pct / 100), round(base[1] * pct / 100)
        bg.convert("RGB").resize((w, h), LZ).save(out / "installer" / f"{name}-{pct}.bmp")

bmp(src / "installer/wizard-image-328x628.png", (164, 314), "wizard-image")
bmp(src / "installer/wizard-small-110x110.png", (55, 55), "wizard-small")

# Logo PNG: przycięty margines, szerokość 1024 px.
for v in ("color", "light", "dark"):
    im = Image.open(src / f"logo/logo-{v}.png").convert("RGBA")
    im = im.crop(im.getbbox())
    im.resize((1024, round(im.height * 1024 / im.width)), LZ).save(out / f"logo-{v}.png")
