//! Scanline renderer for software adapters. Reuse the same draw list and
//! glyph atlas, then upload one finished frame instead of running DX12 shaders.
use crate::{
    context::Context,
    paint::{Cmd, LEANING, MaskInst, PANE, SOFT_IMAGE, ShapeInst},
    text::SPRITE_ATLAS_SIZE,
};
use std::collections::HashMap;

#[derive(Default)]
struct Texture {
    w: usize,
    h: usize,
    data: Vec<u8>,
}
/// The window is compared with the frame before in squares of so many pixels.
const TILE: usize = 64;
/// Fewer pixels than this are drawn by one thread: starting others takes longer.
const ALONE: usize = 120_000;

/// A part of the window in pixels: left, top, right, bottom.
pub(crate) type Part = [usize; 4];

/// What lies behind everything and is as large as the window: a picture and the shades on it.
struct Background {
    key: u64,
    pixels: Vec<u8>,
}
#[derive(Default)]
pub(crate) struct Raster {
    glyph: Texture,
    sprite: Texture,
    images: HashMap<u32, Texture>,
    /// How often an image was uploaded in place of another one with its number.
    versions: HashMap<u32, u64>,
    background: Option<Background>,
    frame: Vec<u8>,
    size: (usize, usize),
    /// What was drawn in every tile of the last frame. Empty when that frame is gone.
    tiles: Vec<u64>,
    next: Vec<u64>,
}
/// One shape with what it is drawn from.
struct Item<'a> {
    shape: &'a ShapeInst,
    texture: Option<&'a Texture>,
    /// Where it may draw anything.
    bounds: Part,
}
impl Raster {
    /// Gives back what is as large as the window until the next frame.
    pub fn rest(&mut self) {
        self.frame = Vec::new();
        self.tiles = Vec::new();
        self.background = None
    }
    pub fn upload(&mut self, ctx: &mut Context) {
        for u in ctx.uploads.drain(..) {
            *self.versions.entry(u.id.0).or_default() += 1;
            self.images.insert(
                u.id.0,
                Texture {
                    w: u.w as usize,
                    h: u.h as usize,
                    data: u.rgba,
                },
            );
        }
        for id in ctx.removed_images.drain(..) {
            self.images.remove(&id.0);
            // What showed it is drawn again without it.
            if let Some(v) = self.versions.get_mut(&id.0) {
                *v += 1
            }
        }
        let text = &mut ctx.text;
        if std::mem::take(&mut text.atlas_reset) {
            self.tiles.clear()
        }
        for u in text.uploads.drain(..) {
            let (t, n, b) = if u.color {
                (&mut self.sprite, SPRITE_ATLAS_SIZE as usize, 4)
            } else {
                (&mut self.glyph, text.atlas_size as usize, 1)
            };
            if t.w != n {
                let mut data = vec![0; n * n * b];
                for y in 0..t.h.min(n) {
                    let len = t.w.min(n) * b;
                    data[y * n * b..y * n * b + len]
                        .copy_from_slice(&t.data[y * t.w * b..y * t.w * b + len]);
                }
                *t = Texture { w: n, h: n, data };
            }
            for (row, src) in u.data.chunks_exact(u.w as usize * b).enumerate() {
                let at = ((u.y as usize + row) * n + u.x as usize) * b;
                t.data[at..at + src.len()].copy_from_slice(src);
            }
        }
    }
    /// Brings the picture of the window up to date, and returns it with the parts that changed.
    pub fn draw(&mut self, ctx: &Context, w: usize, h: usize) -> (&[u8], Vec<Part>) {
        let d = &ctx.paint.data;
        if self.size != (w, h) || self.frame.len() != w * h * 4 {
            self.size = (w, h);
            self.frame.clear();
            self.frame.resize(w * h * 4, 0);
            self.tiles.clear();
            self.background = None
        }
        let (across, down) = (w.div_ceil(TILE), h.div_ceil(TILE));
        // A mask counts with all it is combined with. Those come before it.
        let mut masks: Vec<u64> = Vec::with_capacity(d.masks.len());
        for m in &d.masks {
            let parent = if m.parent == 0 { 0 } else { masks.get(m.parent as usize - 1).copied().unwrap_or(0) };
            masks.push(hash(parent ^ 0x51, bytemuck::bytes_of(m)))
        }
        self.next.clear();
        self.next.resize(across * down, 0);
        let mut items: Vec<Item> = Vec::with_capacity(d.shapes.len());
        let paper = hash(1, bytemuck::bytes_of(&d.clear));
        let (mut behind, mut still) = (paper, 0);
        for cmd in &d.cmds {
            let Cmd::Shapes { start, end, image } = *cmd else {
                continue;
            };
            let version = self.versions.get(&image.0).copied().unwrap_or(0);
            for s in &d.shapes[start as usize..end as usize] {
                let bounds = bounds(s, w, h);
                let [x0, y0, x1, y1] = bounds;
                if x0 >= x1 || y0 >= y1 {
                    continue;
                }
                let texture = match s.kind {
                    1 => Some(&self.glyph),
                    2 => Some(&self.sprite),
                    3 | LEANING | SOFT_IMAGE => self.images.get(&image.0),
                    _ => None,
                };
                // The numbers of masks change from frame to frame, what they are does not.
                let mask = if s.mask == 0 { 0 } else { masks[s.mask as usize - 1] };
                let mut key = hash(mask, bytemuck::bytes_of(&ShapeInst { mask: 0, ..*s }));
                if matches!(s.kind, 3 | LEANING | SOFT_IMAGE) {
                    key = mix(key ^ (u64::from(image.0) << 32 | version & 0xffff_ffff))
                }
                if still == items.len() && s.mask == 0 && bounds == [0, 0, w, h] {
                    still += 1;
                    behind = mix(behind.rotate_left(5) ^ key);
                }
                for row in y0 / TILE..=(y1 - 1) / TILE {
                    for t in &mut self.next[row * across..][x0 / TILE..=(x1 - 1) / TILE] {
                        *t = mix(t.rotate_left(5) ^ key)
                    }
                }
                items.push(Item { shape: s, texture, bounds });
            }
        }
        self.next.iter_mut().for_each(|t| *t = mix(*t ^ paper));
        let known = self.tiles.len() == self.next.len();
        let mut parts: Vec<Part> = Vec::new();
        for row in 0..down {
            let mut n = 0;
            while n < across {
                let fresh = |n: usize| !known || self.tiles[row * across + n] != self.next[row * across + n];
                if !fresh(n) {
                    n += 1;
                    continue;
                }
                let from = n;
                while n < across && fresh(n) {
                    n += 1
                }
                parts.push([from * TILE, row * TILE, (n * TILE).min(w), ((row + 1) * TILE).min(h)])
            }
        }
        std::mem::swap(&mut self.tiles, &mut self.next);
        if parts.is_empty() {
            return (&self.frame, parts);
        }
        // It stays the same between two songs.
        if still > 0 && self.background.as_ref().is_none_or(|b| b.key != behind) {
            let mut pixels = self.background.take().map_or_else(|| vec![0; w * h * 4], |b| b.pixels);
            let all: Vec<Part> = (0..down).map(|row| [0, row * TILE, w, ((row + 1) * TILE).min(h)]).collect();
            share(&mut pixels, w, &all, |band, part| {
                clear(band, w, part, bgra(d.clear));
                for i in &items[..still] {
                    paint(band, w, part[1], part, i, &d.masks, None)
                }
            });
            self.background = Some(Background { key: behind, pixels })
        }
        let behind = self.background.as_ref().filter(|_| still > 0);
        share(&mut self.frame, w, &parts, |band, part| {
            match behind {
                Some(b) => {
                    let at = part[1] * w * 4;
                    for y in part[1]..part[3] {
                        let (from, to) = ((y * w + part[0]) * 4, (y * w + part[2]) * 4);
                        band[from - at..to - at].copy_from_slice(&b.pixels[from..to])
                    }
                }
                None => clear(band, w, part, bgra(d.clear)),
            }
            for i in &items[still..] {
                paint(band, w, part[1], part, i, &d.masks, behind.map(|b| &b.pixels[..]))
            }
        });
        (&self.frame, together(parts))
    }
}
/// Joins parts that lie below each other, since each is sent to the window on its own.
fn together(parts: Vec<Part>) -> Vec<Part> {
    let mut out: Vec<Part> = Vec::new();
    for p in parts {
        match out.iter_mut().rev().find(|o| o[3] == p[1] && o[0] == p[0] && o[2] == p[2]) {
            Some(o) => o[3] = p[3],
            None => out.push(p),
        }
    }
    out
}
/// Draws the `parts` of a picture, each a row of tiles or less, on several threads when that is worth it.
/// `draw` gets the lines of the picture that the part lies in.
fn share(pixels: &mut [u8], w: usize, parts: &[Part], draw: impl Fn(&mut [u8], Part) + Sync) {
    let many: usize = parts.iter().map(|p| (p[2] - p[0]) * (p[3] - p[1])).sum();
    // Those of one row share its lines, so they stay together.
    let mut rows: Vec<(&mut [u8], &[Part])> = Vec::new();
    let (mut rest, mut line) = (pixels, 0);
    for row in parts.chunk_by(|a, b| a[1] == b[1]) {
        let (_, below) = std::mem::take(&mut rest).split_at_mut((row[0][1] - line) * w * 4);
        let (band, below) = below.split_at_mut((row[0][3] - row[0][1]) * w * 4);
        (rest, line) = (below, row[0][3]);
        rows.push((band, row));
    }
    let threads = if many < ALONE { 1 } else { std::thread::available_parallelism().map_or(1, |n| n.get()).min(6).min(rows.len()) };
    if threads < 2 {
        return rows.into_iter().for_each(|(band, row)| row.iter().for_each(|p| draw(band, *p)));
    }
    let rows = std::sync::Mutex::new(rows.into_iter());
    let work = || {
        loop {
            let next = rows.lock().unwrap_or_else(|e| e.into_inner()).next();
            let Some((band, row)) = next else { return };
            row.iter().for_each(|p| draw(band, *p))
        }
    };
    std::thread::scope(|s| {
        for _ in 1..threads {
            s.spawn(work);
        }
        work()
    })
}
fn mix(h: u64) -> u64 {
    let h = (h ^ (h >> 32)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    h ^ (h >> 29)
}
fn hash(start: u64, bytes: &[u8]) -> u64 {
    let (words, rest) = bytes.as_chunks::<8>();
    let h = words.iter().fold(start, |h, b| mix(h.rotate_left(5) ^ u64::from_le_bytes(*b)));
    rest.iter().fold(h, |h, b| mix(h.rotate_left(5) ^ u64::from(*b)))
}
fn clear(band: &mut [u8], w: usize, part: Part, color: [u8; 4]) {
    for row in band.chunks_exact_mut(w * 4) {
        for p in row[part[0] * 4..part[2] * 4].as_chunks_mut::<4>().0 {
            *p = color
        }
    }
}
/// The pixels a shape may touch.
fn bounds(s: &ShapeInst, w: usize, h: usize) -> Part {
    let [l, t, r, b] = s.rect;
    let [cl, ct, cr, cb] = s.clip;
    let pad = 1. + 2.5 * s.soft + if s.kind == 5 { s.stroke } else { 0. };
    let pad = if s.turn != 0. { pad * 1.5 + 0.5 * (r - l).max(b - t) } else { pad };
    // A clip cuts at the middle of a pixel, as in common.wgsl.
    let from = |edge: f32, clip: f32| (edge - pad).floor().max((clip - 0.5).ceil()) as usize;
    let to = |edge: f32, clip: f32| (edge + pad).ceil().min((clip + 0.5).floor()) as usize;
    [from(l.min(r), cl), from(t.min(b), ct), to(l.max(r), cr).min(w), to(t.max(b), cb).min(h)]
}
/// The pixels of the line at `y` that lie at least `inset` inside of a rounded rectangle. May leave
/// some out at the corners.
fn inside(r: [f32; 4], radius: [f32; 2], inset: f32, y: f32) -> (f32, f32) {
    let deep = |by: f32| y >= r[1] + by && y <= r[3] - by;
    if !deep(inset) {
        return (f32::MAX, f32::MIN);
    }
    let by = if deep(inset.max(radius[1])) { inset } else { inset.max(radius[0]) };
    (r[0] + by, r[2] - by)
}
/// Where the line at `y` is not touched by a mask, nor by those it is combined with.
fn unmasked(mut id: u32, masks: &[MaskInst], y: f32) -> (f32, f32) {
    let mut out = (f32::MIN, f32::MAX);
    while id != 0 {
        let m = &masks[id as usize - 1];
        if m.invert > 0.5 {
            return (f32::MAX, f32::MIN);
        }
        let (a, b) = inside(m.rect, m.radius, 0.5 + m.soft.max(0.), y);
        let [l, t, r, d] = m.feather.map(|f| f.max(0.));
        if y < m.rect[1] + t || y > m.rect[3] - d {
            return (f32::MAX, f32::MIN);
        }
        out = (out.0.max(a).max(m.rect[0] + l), out.1.min(b).min(m.rect[2] - r));
        id = m.parent;
    }
    out
}
fn blend(p: &mut [u8; 4], c: [u8; 4], alpha: u32) {
    for k in 0..3 {
        p[k] = ((p[k] as u32 * (256 - alpha) + c[k] as u32 * alpha + 128) >> 8) as u8;
    }
    p[3] = 255;
}
fn bgra(c: [f32; 4]) -> [u8; 4] {
    [
        (255. * c[2]) as u8,
        (255. * c[1]) as u8,
        (255. * c[0]) as u8,
        255,
    ]
}
fn edge(d: f32) -> f32 {
    (0.5 - d).clamp(0., 1.)
}
fn distance(r: [f32; 4], radius: [f32; 2], x: f32, y: f32) -> f32 {
    let dx = (r[0] - x).max(x - r[2]);
    let dy = (r[1] - y).max(y - r[3]);
    let a = dx + radius[0];
    let b = dy + radius[1];
    if a <= 0. || b <= 0. || radius[0] * radius[1] == 0. {
        return dx.max(dy);
    }
    let rx = a / radius[0];
    let ry = b / radius[1];
    ((rx * rx + ry * ry).sqrt() - 1.) * radius[0].min(radius[1])
}
fn mask_alpha(mut id: u32, masks: &[MaskInst], x: f32, y: f32) -> f32 {
    let mut alpha = 1.;
    while id != 0 && alpha > 0. {
        let m = &masks[id as usize - 1];
        let d = distance(m.rect, m.radius, x, y);
        let a = if m.soft > 0. {
            let t = (-d / m.soft).clamp(0., 1.);
            t * t * (3. - 2. * t)
        } else {
            edge(d)
        };
        alpha *= if m.invert > 0.5 { 1. - a } else { a };
        for (f, d) in
            m.feather
                .into_iter()
                .zip([x - m.rect[0], y - m.rect[1], m.rect[2] - x, m.rect[3] - y])
        {
            if f > 0. {
                let t = (d / f).clamp(0., 1.);
                alpha *= t * t * (3. - 2. * t);
            }
        }
        id = m.parent;
    }
    alpha
}
/// A part of a line of an image that nothing cuts.
fn even_image(span: &mut [[u8; 4]], s: &ShapeInst, tex: &Texture, x: usize, iw: f32, v: f32) {
    if !(0. ..1.).contains(&v) {
        return;
    }
    let ty = (((s.uv[1] + v * (s.uv[3] - s.uv[1])) * tex.h as f32) as usize).min(tex.h - 1);
    let line = tex.data[ty * tex.w * 4..(ty + 1) * tex.w * 4].as_chunks::<4>().0;
    let (wide, l) = (s.uv[2] - s.uv[0], s.rect[0]);
    // A small picture over a large area, such as a blurred cover, would show its pixels.
    let fy = (s.uv[1] + v * (s.uv[3] - s.uv[1])) * tex.h as f32 - 0.5;
    let near = |f: f32, n: usize| (f.max(0.) as usize).min(n - 1);
    let (y0, y1, down) = (near(fy, tex.h), near(fy + 1., tex.h), (fy.max(0.).fract() * 256.) as u32);
    let below = tex.data[y1 * tex.w * 4..(y1 + 1) * tex.w * 4].as_chunks::<4>().0;
    let above = tex.data[y0 * tex.w * 4..(y0 + 1) * tex.w * 4].as_chunks::<4>().0;
    let smooth = (wide * tex.w as f32 * iw).abs() < 0.5;
    let tinted = s.color[..3] != [1.; 3];
    for (i, p) in span.iter_mut().enumerate() {
        // Worked out for each on its own, so that it does not matter where a part begins.
        let u = ((x + i) as f32 + 0.5 - l) * iw;
        let fx = (s.uv[0] + u * wide) * tex.w as f32;
        let src = if smooth {
            let fx = fx - 0.5;
            let (x0, x1, right) = (near(fx, tex.w), near(fx + 1., tex.w), (fx.max(0.).fract() * 256.) as u32);
            std::array::from_fn(|k| {
                let mix = |a: u8, b: u8| a as u32 * (256 - right) + b as u32 * right;
                ((mix(above[x0][k], above[x1][k]) * (256 - down) + mix(below[x0][k], below[x1][k]) * down + 32768) >> 16) as u8
            })
        } else {
            line[(fx as usize).min(tex.w - 1)]
        };
        let mut c = [src[2], src[1], src[0], 255];
        if tinted {
            for k in 0..3 {
                c[k] = (c[k] as f32 * s.color[2 - k] + 0.5) as u8;
            }
        }
        let a = src[3] as f32 / 255. * s.color[3];
        if a >= 0.999 {
            *p = c
        } else if a > 0. {
            blend(p, c, (a * 256.) as u32)
        }
    }
}
/// Draws what `part` shows of a shape. `dst` are the lines of the picture from `top` on, and `behind`
/// is all of what lies behind everything.
fn paint(dst: &mut [u8], w: usize, top: usize, part: Part, item: &Item, masks: &[MaskInst], behind: Option<&[u8]>) {
    let (s, texture) = (item.shape, item.texture);
    let [l, t, r, b] = s.rect;
    let (sin, cos) = s.turn.sin_cos();
    let b0 = item.bounds;
    let (x0, y0, x1, y1) = (b0[0].max(part[0]), b0[1].max(part[1]), b0[2].min(part[2]), b0[3].min(part[3]));
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let dx = r - l;
    let dy = b - t;
    let iw = 1. / dx.max(0.001);
    let ih = 1. / dy.max(0.001);
    let base = bgra(s.color);
    // Most of a large shape is the same everywhere, and only its edge has to be worked out.
    let plain = s.turn == 0. && match s.kind {
        0 | PANE => true,
        3 => texture.is_some_and(|t| t.w > 0 && t.h > 0),
        _ => false,
    };
    let glass = |x: usize, y: usize| match behind {
        Some(b) if s.kind == PANE => {
            let (at, tint) = ((y * w + x) * 4, (s.color2[3] * 256.) as u32);
            let mut c = [b[at], b[at + 1], b[at + 2], 255];
            blend(&mut c, base, tint);
            c
        }
        _ => base,
    };
    let hollow = s.kind == 0 && s.stroke > 0.;
    let inset = if hollow { s.stroke + 1. } else { 0.5 + 2.9 * s.soft };
    for j in y0..y1 {
        let y = j as f32 + 0.5;
        let v = (y - t) * ih;
        let row = &mut dst[((j - top) * w + x0) * 4..((j - top) * w + x1) * 4];
        let mut even = (x1, x1);
        if plain {
            let (mut from, mut to) = inside(s.rect, s.radius, inset, y);
            if s.mask != 0 && !hollow {
                let (a, b) = unmasked(s.mask, masks, y);
                (from, to) = (from.max(a), to.min(b))
            }
            // The middle of the first and of the last pixel lie between them.
            if from + 1. < to {
                let (a, b) = (((from - 0.5).ceil().max(0.) as usize).clamp(x0, x1), ((to - 0.5).floor().max(0.) as usize).clamp(x0, x1));
                if a < b {
                    even = (a, b)
                }
            }
        }
        if even.0 < even.1 && !hollow {
            let span = row[(even.0 - x0) * 4..(even.1 - x0) * 4].as_chunks_mut::<4>().0;
            if let (3, Some(tex)) = (s.kind, texture) {
                even_image(span, s, tex, even.0, iw, v)
            } else if s.kind == PANE {
                let alpha = if s.color[3] >= 0.999 { 256 } else { (s.color[3].max(0.) * 256.) as u32 };
                for (i, p) in span.iter_mut().enumerate() {
                    blend(p, glass(even.0 + i, j), alpha)
                }
            } else if s.color != s.color2 && s.uv[..2] != [0.; 2] {
                for (i, p) in span.iter_mut().enumerate() {
                    let u = ((even.0 + i) as f32 + 0.5 - l) * iw;
                    let m = (u * s.uv[0] + v * s.uv[1]).clamp(0., 1.);
                    let c: [f32; 4] = std::array::from_fn(|k| s.color[k] + m * (s.color2[k] - s.color[k]));
                    if c[3] >= 0.999 { *p = bgra(c) } else { blend(p, bgra(c), (c[3] * 256.) as u32) }
                }
            } else if s.color[3] >= 0.999 {
                span.fill(base)
            } else {
                let alpha = (s.color[3].max(0.) * 256.) as u32;
                span.iter_mut().for_each(|p| blend(p, base, alpha))
            }
        }
        for i in (0..even.0 - x0).chain(even.1 - x0..x1 - x0) {
            let p = &mut row[i * 4..i * 4 + 4];
            let x = (x0 + i) as f32 + 0.5;
            // The masks are not turned with it.
            let at = (x, y);
            let (x, y, v) = if s.turn != 0. {
                let (dx, dy) = (x - (l + r) * 0.5, y - (t + b) * 0.5);
                let y = (t + b) * 0.5 - dx * sin + dy * cos;
                ((l + r) * 0.5 + dx * cos + dy * sin, y, (y - t) * ih)
            } else {
                (x, y, v)
            };
            let u = (x - l) * iw;
            let mut a = 1.0;
            let mut c = base;
            let mut mix = 0.;
            match s.kind {
                // One that leans lies flat here, without its light.
                1..=3 | LEANING | SOFT_IMAGE => {
                    let Some(tex) = texture else { continue };
                    if u < 0. || v < 0. || u >= 1. || v >= 1. || tex.w == 0 || tex.h == 0 {
                        continue;
                    }
                    let tx = ((s.uv[0] + u * (s.uv[2] - s.uv[0])) * tex.w as f32) as usize;
                    let ty = ((s.uv[1] + v * (s.uv[3] - s.uv[1])) * tex.h as f32) as usize;
                    let k = ty.min(tex.h - 1) * tex.w + tx.min(tex.w - 1);
                    if s.kind == 1 {
                        a *= tex.data[k] as f32 / 255.;
                        // The edge of what was sung, as in shape.wgsl.
                        if s.radius[1] > 0. {
                            let f = (0.5 + (s.radius[0] - x) / (2. * s.radius[1])).clamp(0., 1.);
                            mix = f * f * (3. - 2. * f);
                        }
                    } else if s.kind == SOFT_IMAGE {
                        let src = &tex.data[k * 4..k * 4 + 4];
                        let mut rgb = [src[0] as f32 / 255., src[1] as f32 / 255., src[2] as f32 / 255.];
                        let py = y - t;
                        if s.radius[0] > 0. && py < s.radius[0] {
                            let sa = s.radius[1] * (1. - (py / s.radius[0]).clamp(0., 1.));
                            for ch in &mut rgb {
                                *ch *= 1. - sa;
                            }
                        }
                        if s.power < 1. {
                            let gt = ((v - s.power) / (1. - s.power).max(0.001)).clamp(0., 1.);
                            for ch in 0..3 {
                                rgb[ch] += (s.color[ch] - rgb[ch]) * gt;
                            }
                        }
                        if s.color2[3] > 0. {
                            for ch in 0..3 {
                                rgb[ch] += (s.color[ch] - rgb[ch]) * s.color2[3];
                            }
                        }
                        c = [(rgb[2] * 255. + 0.5) as u8, (rgb[1] * 255. + 0.5) as u8, (rgb[0] * 255. + 0.5) as u8, 255];
                        a *= src[3] as f32 / 255.;
                    } else {
                        let src = &tex.data[k * 4..k * 4 + 4];
                        c = [src[2], src[1], src[0], 255];
                        // Images take a tint, emoji keep their colors.
                        if s.kind == 3 && s.color[..3] != [1.; 3] {
                            for k in 0..3 {
                                c[k] = (c[k] as f32 * s.color[2 - k] + 0.5) as u8;
                            }
                        }
                        a *= src[3] as f32 / 255.;
                        if s.kind == 3 && s.radius != [0.; 2] {
                            a *= edge(distance(s.rect, s.radius, x, y));
                        }
                    }
                }
                4 => {
                    let q = x - l - dx * 0.5;
                    let z = y - t - dy * 0.5;
                    let rr = dx.min(dy) * 0.5 - s.stroke;
                    let angle = (z.atan2(q) - s.radius[0]).rem_euclid(std::f32::consts::TAU);
                    let end = s.radius[1];
                    let d = if angle <= end {
                        mix = angle / end.max(0.0001);
                        ((q * q + z * z).sqrt() - rr).abs()
                    } else {
                        mix = if angle - end < std::f32::consts::TAU - angle {
                            1.
                        } else {
                            0.
                        };
                        let (sin, cos) = (s.radius[0] + mix * end).sin_cos();
                        ((q - cos * rr).powi(2) + (z - sin * rr).powi(2)).sqrt()
                    };
                    a *= edge(d - s.stroke);
                }
                5 => {
                    let f = (((x - l) * dx + (y - t) * dy) / (dx * dx + dy * dy).max(0.0001))
                        .clamp(0., 1.);
                    a *= edge(
                        ((x - l - dx * f).powi(2) + (y - t - dy * f).powi(2)).sqrt() - s.stroke,
                    );
                }
                _ => {
                    c = glass(x0 + i, j);
                    let d = distance(s.rect, s.radius, x, y);
                    a *= if s.stroke > 0. {
                        edge((d + s.stroke * 0.5).abs() - s.stroke * 0.5)
                    } else if s.soft > 0. {
                        1. / (1. + (d / (s.soft * 0.42)).exp())
                    } else {
                        edge(d)
                    };
                    mix = (u * s.uv[0] + v * s.uv[1]).clamp(0., 1.);
                }
            }
            if a <= 0. {
                continue;
            }
            if mix > 0. && s.color != s.color2 && s.kind != PANE {
                let m = std::array::from_fn(|k| s.color[k] + mix * (s.color2[k] - s.color[k]));
                c = bgra(m);
                a *= m[3];
            } else {
                a *= s.color[3];
            }
            if s.mask != 0 {
                a *= mask_alpha(s.mask, masks, at.0, at.1);
            }
            if a >= 0.999 {
                p.copy_from_slice(&c)
            } else {
                let alpha = (a * 256.) as u32;
                for k in 0..3 {
                    p[k] = ((p[k] as u32 * (256 - alpha) + c[k] as u32 * alpha + 128) >> 8) as u8;
                }
                p[3] = 255;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytemuck::Zeroable;

    /// Paints `s` on black and returns the rows of the picture in BGRA.
    fn painted(w: usize, h: usize, s: ShapeInst, texture: Option<&Texture>) -> Vec<Vec<[u8; 4]>> {
        let mut px = vec![0; w * h * 4];
        paint(&mut px, w, 0, [0, 0, w, h], &Item { shape: &s, texture, bounds: bounds(&s, w, h) }, &[], None);
        let row = |r: &[u8]| r.chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]]).collect();
        px.chunks_exact(w * 4).map(row).collect()
    }

    fn shape(kind: u32, rect: [f32; 4]) -> ShapeInst {
        let (uv, clip) = ([0., 0., 1., 1.], [-1e6, -1e6, 1e6, 1e6]);
        ShapeInst { rect, uv, clip, kind, color: [1.; 4], color2: [1.; 4], ..Zeroable::zeroed() }
    }

    #[test]
    fn only_what_changed_is_drawn_and_it_looks_like_all_of_it() {
        use crate::{geometry::rect, prelude::*};
        const SIZE: [usize; 2] = [700, 500];
        let mut ctx = Context::new();
        let mut kept = Raster::default();
        let mut last = Vec::new();
        for i in 0..40 {
            // Something moves, then everything rests.
            let x = i.min(30) as f32;
            ctx.begin_frame(vec2(700., 500.), 1., i as f64 / 60., &[]);
            let all = ctx.screen;
            let mut p = ctx.background();
            p.fill(all, 0., Color::hex(0x204060));
            p.gradient(all, 0., Color::black(0.4), Color::white(0.1), vec2(0.3, 1.));
            p.shadow(rect(40. + x, 60., 200., 120.), 20., 12., Color::black(0.5));
            p.fill(rect(40. + x, 60., 200., 120.), 20., Color::white(0.3));
            p.stroke(rect(300., 300., 250., 90.), 14., 2., Color::white(0.6));
            ctx.end_frame();
            kept.upload(&mut ctx);
            let (pixels, parts) = kept.draw(&ctx, SIZE[0], SIZE[1]);
            let drawn: usize = parts.iter().map(|p| (p[2] - p[0]) * (p[3] - p[1])).sum();
            match i {
                0 => assert_eq!(drawn, SIZE[0] * SIZE[1]),
                1..=30 => assert!(drawn > 0 && drawn < SIZE[0] * SIZE[1] / 2, "{drawn}"),
                _ => assert_eq!(drawn, 0),
            }
            let mut fresh = Raster::default();
            assert!(pixels == fresh.draw(&ctx, SIZE[0], SIZE[1]).0, "frame {i}");
            // Outside of the parts nothing may differ from what the window shows.
            for (n, (a, b)) in pixels.as_chunks::<4>().0.iter().zip(last.as_chunks::<4>().0).enumerate() {
                let (x, y) = (n % SIZE[0], n / SIZE[0]);
                assert!(a == b || parts.iter().any(|p| x >= p[0] && x < p[2] && y >= p[1] && y < p[3]));
            }
            last = pixels.to_vec();
        }
    }

    #[test]
    fn a_pane_shows_the_window_behind_it_without_the_words_between() {
        use crate::{geometry::rect, prelude::*};
        let mut ctx = Context::new();
        (ctx.paint.software, ctx.paint.raster) = (true, true);
        ctx.set_plain_glass(Color::hex(0x202020));
        let mut middle = |words: bool, wall: Color| {
            ctx.begin_frame(vec2(200., 100.), 1., 0., &[]);
            let (all, material) = (ctx.screen, Material { tint: None, ..ctx.theme.regular });
            let mut p = ctx.background();
            p.fill(all, 0., wall);
            if words {
                p.fill(rect(90., 40., 20., 20.), 0., Color::WHITE)
            }
            p.glass(&Glass::new(rect(20., 10., 160., 80.), 10., material));
            ctx.end_frame();
            let mut raster = Raster::default();
            raster.upload(&mut ctx);
            let pixels = raster.draw(&ctx, 200, 100).0;
            pixels.as_chunks::<4>().0[50 * 200 + 100]
        };
        let (red, blue) = (Color::hex(0xc00000), Color::hex(0x0000c0));
        assert_eq!(middle(true, red), middle(false, red));
        let (r, b) = (middle(false, red), middle(false, blue));
        assert!(r[2] > r[0] + 40 && b[0] > b[2] + 40, "{r:?} {b:?}");
    }

    #[test]
    fn a_lit_glyph_changes_color_from_left_to_right() {
        let mut s = shape(1, [0., 0., 8., 8.]);
        (s.color, s.color2, s.radius) = ([0., 0., 1., 1.], [1., 0., 0., 1.], [4., 1.]);
        let glyph = Texture { w: 1, h: 1, data: vec![255] };
        let rows = painted(8, 8, s, Some(&glyph));
        assert!(rows.iter().all(|r| *r == rows[0]), "the same in every row");
        assert_eq!((rows[0][0], rows[0][7]), ([0, 0, 255, 255], [255, 0, 0, 255]));
    }

    #[test]
    fn an_image_takes_a_tint_and_an_emoji_does_not() {
        let white = Texture { w: 1, h: 1, data: vec![255; 4] };
        for (kind, want) in [(3, [0, 0, 255, 255]), (2, [255; 4])] {
            let s = ShapeInst { color: [1., 0., 0., 1.], color2: [1., 0., 0., 1.], ..shape(kind, [0., 0., 4., 4.]) };
            assert_eq!(painted(4, 4, s, Some(&white))[1][1], want);
        }
    }

    #[test]
    fn a_clip_between_pixels_cuts_at_their_middle() {
        let s = |clip| ShapeInst { clip, ..shape(0, [0., 0., 20., 20.]) };
        let lit = |clip: [f32; 4]| {
            let rows = painted(20, 20, s(clip), None);
            let on = |p: &[u8; 4]| p[0] > 0;
            let (xs, ys) = (&rows[8], rows.iter().map(|r| r[8]).collect::<Vec<_>>());
            [xs.iter().position(on), xs.iter().rposition(on), ys.iter().position(on), ys.iter().rposition(on)].map(Option::unwrap)
        };
        assert_eq!(lit([4.8, 5.2, 15.2, 14.8]), [5, 14, 5, 14]);
        assert_eq!(lit([4.5, 5.5, 14.5, 15.4]), [4, 14, 5, 14]);
        assert_eq!(lit([0., 0., 20., 20.]), [0, 19, 0, 19]);
    }

    #[test]
    fn a_picture_that_leans_lies_flat() {
        let red = Texture { w: 1, h: 1, data: vec![255, 0, 0, 255] };
        let mut s: ShapeInst = bytemuck::Zeroable::zeroed();
        (s.rect, s.clip, s.uv) = ([0., 0., 4., 4.], [0., 0., 4., 4.], [0., 0., 1., 1.]);
        (s.color, s.color2, s.kind) = ([1.; 4], [0.1, 0.1, 1000., 0.3], LEANING);
        let mut pixels = vec![0; 4 * 4 * 4];
        paint(&mut pixels, 4, 0, [0, 0, 4, 4], &Item { shape: &s, texture: Some(&red), bounds: bounds(&s, 4, 4) }, &[], None);
        // Blue comes first here.
        assert!(pixels.chunks(4).all(|p| p == [0, 0, 255, 255]), "{pixels:?}");
    }

    #[test]
    fn a_soft_image_fades_into_its_tint() {
        let red = Texture { w: 1, h: 1, data: vec![255, 0, 0, 255] };
        let mut s: ShapeInst = bytemuck::Zeroable::zeroed();
        (s.rect, s.clip, s.uv) = ([0., 0., 4., 4.], [0., 0., 4., 4.], [0., 0., 1., 1.]);
        (s.color, s.color2, s.power, s.kind) = ([0., 0., 1., 1.], [0., 0., 1., 0.5], 1., SOFT_IMAGE);
        let rows = painted(4, 4, s, Some(&red));
        // Halfway between red (0,0,255) and blue tint (255,0,0) in BGRA.
        assert_eq!(rows[1][1], [128, 0, 128, 255]);
    }
}

#[cfg(windows)]
pub(crate) fn present(window: &winit::window::Window, pixels: &[u8], w: u32, h: u32, parts: &[Part]) {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetDC(hwnd: isize) -> isize;
        fn ReleaseDC(hwnd: isize, dc: isize) -> i32;
    }
    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn SetDIBitsToDevice(
            dc: isize,
            x: i32,
            y: i32,
            w: u32,
            h: u32,
            sx: i32,
            sy: i32,
            start: u32,
            lines: u32,
            bits: *const u8,
            info: *const u32,
            usage: u32,
        ) -> i32;
    }
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(win) = handle.as_raw() else {
        return;
    };
    let hwnd = win.hwnd.get();
    assert_eq!(pixels.len(), w as usize * h as usize * 4);
    // SAFETY: the live window owns the handle. The 32-bit rows are DWORD-aligned
    // and both buffers remain alive until the synchronous transfer completes.
    unsafe {
        let dc = GetDC(hwnd);
        if dc != 0 {
            for &[x0, y0, x1, y1] in parts {
                let (lines, wide) = ((y1 - y0) as u32, (x1 - x0) as u32);
                // BITMAPINFOHEADER: top-down BGRA, one plane, 32 bits per pixel, BI_RGB. The picture is
                // said to begin at the first line of the part and to end after its last one.
                let header = [40u32, w, lines.wrapping_neg(), (32 << 16) | 1, 0, 0, 0, 0, 0, 0];
                let bits = pixels[y0 * w as usize * 4..y1 * w as usize * 4].as_ptr();
                SetDIBitsToDevice(dc, x0 as i32, y0 as i32, wide, lines, x0 as i32, 0, 0, lines, bits, header.as_ptr(), 0);
            }
            ReleaseDC(hwnd, dc);
        }
    }
}
