use crate::*;
use tiny_skia::{FilterQuality, LineCap, LineJoin, Pattern, SpreadMode, StrokeDash};
fn sample(image: &Pixmap, [x, y, w, h]: Rect, repeat: bool, nearest: bool) -> Result<Paint<'_>> {
    valid_rect([x, y, w, h])?;
    if w == 0. || h == 0. {
        return fail("empty image tile");
    }
    let mode = if repeat {
        SpreadMode::Repeat
    } else {
        SpreadMode::Pad
    };
    let quality = if nearest {
        FilterQuality::Nearest
    } else {
        FilterQuality::Bilinear
    };
    let ts = Transform::from_translate(x, y)
        .pre_scale(w / image.width() as f32, h / image.height() as f32);
    Ok(Paint {
        force_hq_pipeline: !nearest,
        shader: Pattern::new(image.as_ref(), mode, quality, 1., ts),
        ..Default::default()
    })
}
fn ramp(stops: &Stops) -> Result<Vec<(f32, [f32; 4])>> {
    if !(2..=1024).contains(&stops.len()) {
        return fail("gradients need 2 to 1024 stops");
    }
    let mut prev = f32::NEG_INFINITY;
    stops
        .iter()
        .map(|(v, name)| {
            check(&[*v])?;
            if *v < prev {
                return fail("unordered gradient stops");
            }
            prev = *v;
            let c = color(name)?.premultiply();
            Ok((*v, [c.red(), c.green(), c.blue(), c.alpha()]))
        })
        .collect()
}
fn interpolate(stops: &[(f32, [f32; 4])], mut v: f32, repeat: bool) -> [u8; 4] {
    let (lo, hi) = (stops[0].0, stops[stops.len() - 1].0);
    if repeat && hi > lo {
        v = lo + (v - lo).rem_euclid(hi - lo)
    }
    let ix = stops.partition_point(|s| s.0 <= v);
    let c = if ix == 0 {
        stops[0].1
    } else if ix == stops.len() {
        stops[ix - 1].1
    } else {
        let (a, x) = stops[ix - 1];
        let (b, y) = stops[ix];
        let t = (v - a) / (b - a);
        std::array::from_fn(|i| x[i] + (y[i] - x[i]) * t)
    };
    c.map(|c| (c * 255. + 0.5) as u8)
}
impl Renderer<'_> {
    pub(crate) fn fill(
        &self,
        p: &mut Pixmap,
        path: &Path,
        f: &Fill,
        r: FillRule,
        t: Transform,
    ) -> Result<()> {
        let gradient = match f {
            Fill::Color(name) => {
                p.fill_path(path, &solid(color(name)?), r, t, None);
                return Ok(());
            }
            Fill::Gradient(Gradient::Pattern {
                image,
                rect,
                pixelated,
            }) => {
                p.fill_path(
                    path,
                    &sample(self.resources.image(image)?, *rect, true, *pixelated)?,
                    r,
                    t,
                    None,
                );
                return Ok(());
            }
            Fill::Gradient(g) => g,
        };
        // Device pixel centers in local space, using premultiplied gradient stops.
        let (stops, repeat) = match gradient {
            Gradient::Linear {
                from,
                to,
                stops,
                repeat,
            } => {
                check(from)?;
                check(to)?;
                if from == to {
                    return fail("zero gradient length");
                }
                (ramp(stops)?, *repeat)
            }
            Gradient::Radial {
                center,
                radius,
                stops,
                repeat,
            } => {
                check(center)?;
                check(radius)?;
                if radius.iter().any(|r| *r <= 0.) {
                    return fail("invalid gradient radius");
                }
                (ramp(stops)?, *repeat)
            }
            Gradient::Conic {
                center,
                angle,
                stops,
                repeat,
            } => {
                check(center)?;
                check(&[*angle])?;
                (ramp(stops)?, *repeat)
            }
            Gradient::Pattern { .. } => unreachable!(),
        };
        let Some(inv) = t.invert() else { return Ok(()) };
        let bounds = path.bounds().transform(t).ok_or("gradient bounds")?;
        let x = (bounds.left().floor() as i32).clamp(0, p.width() as i32);
        let y = (bounds.top().floor() as i32).clamp(0, p.height() as i32);
        let w = (bounds.right().ceil() as i32).clamp(0, p.width() as i32) - x;
        let h = (bounds.bottom().ceil() as i32).clamp(0, p.height() as i32) - y;
        if w <= 0 || h <= 0 {
            return Ok(());
        }
        let mut tile = surface(w as u32, h as u32)?;
        for (i, pixel) in tile
            .data_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .enumerate()
        {
            let mut q = tiny_skia::Point::from_xy(
                (x + i as i32 % w) as f32 + 0.5,
                (y + i as i32 / w) as f32 + 0.5,
            );
            inv.map_point(&mut q);
            let v = match gradient {
                Gradient::Linear {
                    from: [x, y],
                    to: [a, b],
                    ..
                } => {
                    let (dx, dy) = (a - x, b - y);
                    ((q.x - x) * dx + (q.y - y) * dy) / (dx * dx + dy * dy)
                }
                Gradient::Radial {
                    center: [x, y],
                    radius: [a, b],
                    ..
                } => ((q.x - x) / a).hypot((q.y - y) / b),
                Gradient::Conic {
                    center: [x, y],
                    angle,
                    ..
                } => {
                    ((q.x - x).atan2(y - q.y) / std::f32::consts::TAU - angle / 360.).rem_euclid(1.)
                }
                Gradient::Pattern { .. } => unreachable!(),
            };
            pixel.copy_from_slice(&interpolate(&stops, v, repeat))
        }
        let mut alpha = mask(w as u32, h as u32)?;
        alpha.fill_path(path, r, true, t.post_translate(-x as f32, -y as f32));
        tile.apply_mask(&alpha);
        p.draw_pixmap(
            x,
            y,
            tile.as_ref(),
            &Default::default(),
            Transform::identity(),
            None,
        );
        Ok(())
    }
    pub(crate) fn image(&self, p: &mut Pixmap, i: &Image, t: Transform) -> Result<()> {
        let img = self.resources.image(&i.image)?;
        let [x, y, w, h] = i.rect;
        valid_rect(i.rect)?;
        check(&i.position)?;
        if w == 0. || h == 0. {
            return Ok(());
        }
        let (a, b) = (img.width() as f32, img.height() as f32);
        let scale = match i.fit {
            Fit::Contain => (w / a).min(h / b),
            Fit::Cover => (w / a).max(h / b),
            Fit::ScaleDown => (w / a).min(h / b).min(1.),
            _ => 1.,
        };
        let (iw, ih) = if matches!(i.fit, Fit::Fill) {
            (w, h)
        } else {
            (a * scale, b * scale)
        };
        let mut dest = [
            x + (w - iw) * i.position[0],
            y + (h - ih) * i.position[1],
            iw,
            ih,
        ];
        // Snap intrinsic, nearest-neighbor image edges in device coordinates.
        // A half-pixel shift can move every pixel in a tiny, odd-width icon.
        if i.pixelated
            && matches!(i.fit, Fit::None | Fit::ScaleDown)
            && scale == 1.
            && t.kx == 0.
            && t.ky == 0.
            && t.sx > 0.
            && t.sy > 0.
        {
            check(&dest)?;
            let left = dest[0] * t.sx + t.tx;
            let top = dest[1] * t.sy + t.ty;
            let (x0, x1) = (left.round() as i64, (left + iw * t.sx).round() as i64);
            let (y0, y1) = (top.round() as i64, (top + ih * t.sy).round() as i64);
            let (l, r) = (x0.max(0), x1.min(p.width() as i64));
            let (u, d) = (y0.max(0), y1.min(p.height() as i64));
            if l >= r || u >= d {
                return Ok(());
            }
            let mut tile = surface((r - l) as u32, (d - u) as u32)?;
            // A destination center exactly between two source pixels takes
            // the earlier one. Integer arithmetic makes ties reproducible.
            let nearest = |pos: i64, len: i64, src: u32| {
                (((2 * pos + 1) * i64::from(src) - 1) / (2 * len)) as usize
            };
            for (row, buf) in tile.pixels_mut().chunks_mut((r - l) as usize).enumerate() {
                let sy = nearest(row as i64 + u - y0, y1 - y0, img.height());
                for (col, px) in buf.iter_mut().enumerate() {
                    let sx = nearest(col as i64 + l - x0, x1 - x0, img.width());
                    *px = img.pixels()[sy * img.width() as usize + sx];
                }
            }
            if let Some(edge) = Rounded::new(i.rect, &i.radius)?.path() {
                let mut clip = mask(tile.width(), tile.height())?;
                clip.fill_path(
                    &edge,
                    rule(false),
                    true,
                    t.post_translate(-l as f32, -u as f32),
                );
                tile.apply_mask(&clip);
                p.draw_pixmap(
                    l as i32,
                    u as i32,
                    tile.as_ref(),
                    &Default::default(),
                    Transform::identity(),
                    None,
                );
            }
            return Ok(());
        }
        // Fit the image to the device grid before sampling an axis-aligned
        // crop. Round negative half pixels toward the positive edge too.
        if matches!(i.fit, Fit::Cover | Fit::Contain)
            && t.kx == 0.
            && t.ky == 0.
            && t.sx > 0.
            && t.sy > 0.
        {
            for (axis, factor, offset) in [(0, t.sx, t.tx), (1, t.sy, t.ty)] {
                let start = dest[axis] * factor + offset;
                let end = (start + dest[axis + 2] * factor + 0.5).floor();
                let start = (start + 0.5).floor();
                if end <= start {
                    return Ok(());
                }
                dest[axis] = (start - offset) / factor;
                dest[axis + 2] = (end - start) / factor;
            }
        }
        let [_, _, iw, ih] = dest;
        let paint = sample(img, dest, false, i.pixelated)?;
        if let Some(path) = Rounded::new(i.rect, &i.radius)?.path() {
            if dest[0] <= x && dest[1] <= y && dest[0] + iw >= x + w && dest[1] + ih >= y + h {
                p.fill_path(&path, &paint, rule(false), t, None)
            } else {
                let mut clip = mask(p.width(), p.height())?;
                clip.fill_path(&path, rule(false), true, t);
                if let Some(r) = tiny_skia::Rect::from_xywh(dest[0], dest[1], iw, ih) {
                    p.fill_rect(r, &paint, t, Some(&clip))
                }
            }
        }
        Ok(())
    }
    pub(crate) fn vector(&self, p: &mut Pixmap, v: &Vector, t: Transform) -> Result<()> {
        let path = parse_path(&v.d)?;
        if let Some(f) = &v.fill {
            self.fill(p, &path, f, rule(v.evenodd), t)?
        }
        if let Some(s) = &v.stroke {
            check(&[s.width, s.offset])?;
            check(&s.dash)?;
            if s.width < 0. || s.dash.len() > 128 {
                return fail("invalid stroke");
            }
            if s.width == 0. {
                return Ok(());
            }
            let mut stroke = tiny_skia::Stroke {
                width: s.width,
                ..Default::default()
            };
            if s.round {
                stroke.line_cap = LineCap::Round;
                stroke.line_join = LineJoin::Round
            }
            if !s.dash.is_empty() {
                let mut d = s.dash.clone();
                if d.len() % 2 == 1 {
                    d.extend_from_slice(&s.dash)
                }
                if d.iter().sum::<f32>() < 0.1 {
                    return fail("dash period too short");
                }
                stroke.dash = Some(StrokeDash::new(d, s.offset).ok_or("invalid dash pattern")?)
            }
            p.stroke_path(&path, &solid(color(&s.color)?), &stroke, t, None)
        }
        Ok(())
    }
}
