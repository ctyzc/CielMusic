"""Draws the icons of the app into assets: an "i" that sends out waves.

    python scripts/app-icons.py

Needs Pillow and rsvg-convert. Below 48 pixels there is one wave instead of two, and no shine.
"""
import io
import math
import struct
import subprocess
from pathlib import Path

from PIL import Image
from PIL.PngImagePlugin import PngInfo

ASSETS = Path(__file__).resolve().parent.parent / "assets"
# The body from top to bottom, the letter, and the waves from the letter outwards.
LOOKS = {
    "glass": (("#4a48f0", "#8a1fb0"), "#ffffff", ("#ffffff", "#ffb08a")),
    "dark": (("#343436", "#141416"), "#f4f2ff", ("#a99cff", "#ff8f6b")),
    "silver": (("#a3a3a8", "#77777c"), "#ffffff", ("#ffffff", "#ffffff")),
    "graphite": (("#4c4c4e", "#2a2a2c"), "#ffffff", ("#e4e4e6", "#b9b9bd")),
    "midnight": (("#15123f", "#07051a"), "#8c86ff", ("#6f67f5", "#b43fd0")),
    "classic": (("#1b1b1b", "#121212"), "#ffffff", ("#1ed760", "#1ed760")),
}
SIZES = (16, 20, 24, 32, 40, 48, 64, 128, 256)


def arc(x, y, r, half):
    dx, dy = r * math.cos(math.radians(half)), r * math.sin(math.radians(half))
    return f"M{x + dx:.1f} {y - dy:.1f}A{r} {r} 0 0 1 {x + dx:.1f} {y + dy:.1f}"


def svg(look, small):
    (top, bottom), letter, waves = LOOKS[look]
    if small:
        x, y, w, dot, rings = 330, 512, 132, 82, [(330, 46)]
        stem = (450, 790)
    else:
        x, y, w, dot, rings = 322, 512, 92, 60, [(210, 48), (370, 48)]
        stem = (440, 742)
    first, last = waves
    lines = "".join(
        f'<path d="{arc(x, y, r, half)}" stroke="{first if n == 0 and not small else last}" stroke-width="{w}" stroke-linecap="round" fill="none"/>'
        for n, (r, half) in enumerate(rings)
    )
    shine = "" if small else (
        '<rect x="5" y="5" width="1014" height="1014" rx="299" fill="none" stroke="url(#edge)" stroke-width="10"/>'
        '<rect width="1024" height="1024" rx="304" fill="url(#light)"/>'
    )
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024">
<defs>
<linearGradient id="body" x1="0.2" y1="0" x2="0.8" y2="1"><stop stop-color="{top}"/><stop offset="1" stop-color="{bottom}"/></linearGradient>
<linearGradient id="edge" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#fff" stop-opacity="0.45"/><stop offset="0.5" stop-color="#fff" stop-opacity="0.04"/><stop offset="1" stop-color="#fff" stop-opacity="0.2"/></linearGradient>
<radialGradient id="light" cx="0.3" cy="0" r="0.9"><stop stop-color="#fff" stop-opacity="0.18"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></radialGradient>
</defs>
<rect width="1024" height="1024" rx="304" fill="url(#body)"/>{shine}
<circle cx="{x}" cy="{stem[0] - w / 2 - dot - 44 + (12 if small else 0)}" r="{dot}" fill="{letter}"/>
<path d="M{x} {stem[0] + w / 2}V{stem[1] - w / 2}" stroke="{letter}" stroke-width="{w}" stroke-linecap="round"/>
{lines}
</svg>'''


def draw(look, n):
    data = subprocess.run(["rsvg-convert", "-w", str(n * 4), "-h", str(n * 4)], input=svg(look, n < 48).encode(), stdout=subprocess.PIPE, check=True).stdout
    return Image.open(io.BytesIO(data)).convert("RGBA").resize((n, n), Image.LANCZOS)


def png(image):
    # By this the app knows its own files in the folders of a Linux desktop.
    note = PngInfo()
    note.add_text("Software", "IMusic icon")
    out = io.BytesIO()
    image.save(out, "PNG", optimize=True, pnginfo=note)
    return out.getvalue()


def ico(images):
    entries, data, at = b"", b"", 6 + 16 * len(images)
    for image in images:
        bytes_ = png(image)
        n = image.width % 256
        entries += struct.pack("<BBBBHHII", n, n, 0, 0, 1, 32, len(bytes_), at + len(data))
        data += bytes_
    return struct.pack("<HHH", 0, 1, len(images)) + entries + data


for look in LOOKS:
    # The usual one is where the packages take it from.
    usual = look == "glass"
    (ASSETS / ("imusic_logo_512.png" if usual else f"icons/{look}.png")).write_bytes(png(draw(look, 512)))
    (ASSETS / ("imusic.ico" if usual else f"icons/{look}.ico")).write_bytes(ico([draw(look, n) for n in SIZES]))
(ASSETS / "logo.svg").write_text(svg("glass", False))
