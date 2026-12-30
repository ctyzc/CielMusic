"""Draws the icons of the app into assets: the C of the Ciel logo, and the whole logo.

    python scripts/app-icons.py

Needs Pillow and rsvg-convert. Below 48 pixels the letter is bolder and there is no shine.
The outlines in assets/logo are traced from the logo. The C is cut out of it, with a little less detail.
"""
import io
import re
import struct
import subprocess
from pathlib import Path

from PIL import Image
from PIL.PngImagePlugin import PngInfo

ASSETS = Path(__file__).resolve().parent.parent / "assets"
# The body from top to bottom, and the letter from its arch to its tail.
LOOKS = {
    "glass": (("#4a48f0", "#8a1fb0"), "#ffffff", "#ffb08a"),
    "dark": (("#343436", "#141416"), "#f4f2ff", "#ff8f6b"),
    "silver": (("#a3a3a8", "#77777c"), "#ffffff", "#ffffff"),
    "graphite": (("#4c4c4e", "#2a2a2c"), "#ffffff", "#b9b9bd"),
    "midnight": (("#15123f", "#07051a"), "#8c86ff", "#b43fd0"),
    "classic": (("#1b1b1b", "#121212"), "#ffffff", "#1ed760"),
    "sky": (("#58b4ff", "#1f5fd6"), "#ffffff", "#d3f1ff"),
    "dawn": (("#ff9a76", "#a3459f"), "#fff6ee", "#ffe08a"),
    "ember": (("#2a1410", "#0d0606"), "#ffc24d", "#ff3d1f"),
    "aurora": (("#0d3b45", "#0a1230"), "#d9fff2", "#a88bff"),
    "crimson": (("#240a10", "#0a0406"), "#ff3b52", "#ffd9dc"),
    "ivory": (("#f7f1e6", "#d9cdb9"), "#1d1a18", "#b4472f"),
}
SIZES = (16, 20, 24, 32, 40, 48, 64, 128, 256)


def outline(name):
    """The size of a traced drawing, and its shapes."""
    text = (ASSETS / "logo" / f"{name}.svg").read_text()
    size = re.search(r'viewBox="0 0 (\S+) (\S+)"', text).groups()
    return size, re.search(r'<g transform="([^"]+)"', text).group(1), "".join(re.findall(r"<path [^>]*/>", text))


def shape(name, fill):
    _, move, paths = outline(name)
    return f'<g transform="{move}" fill="{fill}">{paths}</g>'


def svg(look, n):
    (top, bottom), letter, accent = LOOKS[look]
    small = n < 48
    # In the units of the traced drawing, which has its beginning below on the left.
    ink = f'<linearGradient id="ink" gradientUnits="userSpaceOnUse" x1="4500" y1="7000" x2="8200" y2="1500"><stop stop-color="{letter}"/><stop offset="1" stop-color="{accent}"/></linearGradient>'
    shine = "" if small else (
        '<rect x="5" y="5" width="1014" height="1014" rx="299" fill="none" stroke="url(#edge)" stroke-width="10"/>'
        '<rect width="1024" height="1024" rx="304" fill="url(#light)"/>'
    )
    # The C is centered and a little more upright than in the logo, which opens it.
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024">
<defs>
<linearGradient id="body" x1="0.2" y1="0" x2="0.8" y2="1"><stop stop-color="{top}"/><stop offset="1" stop-color="{bottom}"/></linearGradient>
<linearGradient id="edge" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#fff" stop-opacity="0.45"/><stop offset="0.5" stop-color="#fff" stop-opacity="0.04"/><stop offset="1" stop-color="#fff" stop-opacity="0.2"/></linearGradient>
<radialGradient id="light" cx="0.3" cy="0" r="0.9"><stop stop-color="#fff" stop-opacity="0.18"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></radialGradient>
{ink}
</defs>
<rect width="1024" height="1024" rx="304" fill="url(#body)"/>{shine}
<g transform="translate(512 512) rotate(-10) scale({0.7 if small else 0.66}) translate(-632 -592)">{shape("c-small" if small else "c", "url(#ink)")}</g>
</svg>'''


def draw(look, n):
    data = subprocess.run(["rsvg-convert", "-w", str(n * 4), "-h", str(n * 4)], input=svg(look, n).encode(), stdout=subprocess.PIPE, check=True).stdout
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
    (ASSETS / ("cielmusic_logo_512.png" if usual else f"icons/{look}.png")).write_bytes(png(draw(look, 512)))
    (ASSETS / ("cielmusic.ico" if usual else f"icons/{look}.ico")).write_bytes(ico([draw(look, n) for n in SIZES]))
(ASSETS / "logo.svg").write_text(svg("glass", 512))

# The whole logo for the pages of the app, white, to be tinted there. Twice as large as it is shown.
(width, height), _, _ = outline("ciel")
page = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}">{shape("ciel", "#fff")}</svg>'
data = subprocess.run(["rsvg-convert", "-w", "1440"], input=page.encode(), stdout=subprocess.PIPE, check=True).stdout
logo = Image.open(io.BytesIO(data)).convert("RGBA")
logo = logo.crop(logo.getchannel("A").getbbox())
logo.resize((360, round(360 * logo.height / logo.width)), Image.LANCZOS).save(ASSETS / "logo" / "ciel.png", optimize=True)
