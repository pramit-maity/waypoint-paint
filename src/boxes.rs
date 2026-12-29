use crate::*;
use tiny_skia::{LineCap, StrokeDash};
fn shadow(p: &mut Pixmap, b: Rounded, s: &Shadow, t: Transform) -> Result<()> {
    let [dx, dy] = s.offset;
    check(&[dx, dy, s.spread, s.blur])?;
    let Some(edge) = b.path() else { return Ok(()) };
    let sigma = s.blur * scale(t) / 2.;
    let pad = effects::blur_pad(sigma)?;
    let (w, h) = (p.width() + 2 * pad, p.height() + 2 * pad);
    dimensions(w, h)?;
    let mut expanded = mask(w, h)?;
    let distance = if s.inset { s.spread } else { -s.spread };
    if let Some(path) = b.inset([distance; 4]).path() {
        expanded.fill_path(
            &path,
            rule(false),
            true,
            t.pre_translate(dx, dy)
                .post_translate(pad as f32, pad as f32),
        );
    }
    if s.inset {
        expanded.invert()
    }
    effects::blur(expanded.data_mut(), w as usize, h as usize, sigma, s.inset)?;
    let mut a = if pad == 0 {
        expanded
    } else {
        let mut crop = mask(p.width(), p.height())?;
        for (y, row) in crop.data_mut().chunks_mut(p.width() as usize).enumerate() {
            let start = (y + pad as usize) * w as usize + pad as usize;
            row.copy_from_slice(&expanded.data()[start..start + row.len()]);
        }
        crop
    };
    let mut clip = mask(p.width(), p.height())?;
    clip.fill_path(&edge, rule(false), true, t);
    if !s.inset {
        clip.invert()
    }
    for (dst, &src) in a.data_mut().iter_mut().zip(clip.data()) {
        *dst = ((*dst as u16 * src as u16 + 127) / 255) as u8;
    }
    p.fill_rect(
        tiny_skia::Rect::from_xywh(0., 0., p.width() as f32, p.height() as f32)
            .ok_or("bad bounds")?,
        &solid(color(&s.color)?),
        Transform::identity(),
        Some(&a),
    );
    Ok(())
}
fn ring(p: &mut Pixmap, b: Rounded, widths: [f32; 4], colors: &Colors, t: Transform) -> Result<()> {
    let Some(outer) = b.path() else { return Ok(()) };
    let inner = b.inset(widths);
    let mut path = PathBuilder::new();
    path.push_path(&outer);
    if let Some(i) = inner.path() {
        path.push_path(&i)
    }
    let path = path.finish().ok_or("invalid ring")?;
    match colors {
        Colors::All(c) => p.fill_path(&path, &solid(color(c)?), rule(true), t, None),
        Colors::Sides(cs) => {
            let points = |[x, y, w, h]: Rect| [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
            let (a, d) = (points(b.rect), points(inner.rect));
            for i in 0..4 {
                if widths[i] == 0. {
                    continue;
                }
                let j = (i + 1) % 4;
                let mut sector = PathBuilder::new();
                sector.move_to(a[i].0, a[i].1);
                sector.line_to(a[j].0, a[j].1);
                sector.line_to(d[j].0, d[j].1);
                sector.line_to(d[i].0, d[i].1);
                sector.close();
                let mut clip = mask(p.width(), p.height())?;
                if let Some(q) = sector.finish() {
                    clip.fill_path(&q, rule(false), false, t);
                    p.fill_path(&path, &solid(color(&cs[i])?), rule(true), t, Some(&clip))
                }
            }
        }
    }
    Ok(())
}
fn widths(b: &Border) -> Result<[f32; 4]> {
    let widths = match b.width {
        Widths::Sides(v) => v,
        Widths::All(x) => [x; 4],
    };
    check(&widths)?;
    if widths.iter().any(|v| *v < 0.) {
        return fail("negative border width");
    }
    Ok(widths)
}
fn border(
    p: &mut Pixmap,
    b: Rounded,
    s: &Border,
    t: Transform,
    policy: BorderPattern,
) -> Result<()> {
    // Border thickness is resolved in physical pixels before dividing
    // a double border or placing the repeating pattern.
    let density = if t.kx == 0. && t.ky == 0. && t.sx.abs() == t.sy.abs() {
        t.sx.abs()
    } else {
        1.
    };
    let w = widths(s)?.map(|v| {
        if v > 0. {
            (v * density).floor().max(1.) / density
        } else {
            v
        }
    });
    if w == [0.; 4] {
        return Ok(());
    }
    match s.style {
        Style::Solid => ring(p, b, w, &s.color, t),
        Style::Double => {
            let third = w.map(|v| {
                if v * density >= 3. {
                    let third = v * density / 3.;
                    (if policy == BorderPattern::Square {
                        third.ceil()
                    } else {
                        third.round()
                    }) / density
                } else {
                    v
                }
            });
            ring(p, b, third, &s.color, t)?;
            if w.iter().all(|v| *v * density < 3.) {
                return Ok(());
            }
            ring(
                p,
                b.inset(std::array::from_fn(|i| w[i] - third[i])),
                std::array::from_fn(|i| if w[i] * density >= 3. { third[i] } else { 0. }),
                &s.color,
                t,
            )
        }
        Style::Dotted | Style::Dashed => {
            let Colors::All(c) = &s.color else {
                return fail("dashed/dotted require a single color");
            };
            if w != [w[0]; 4] || w[0] < 0.05 {
                return fail("dashed/dotted require uniform width >= 0.05");
            }
            let size = w[0];
            let dot = matches!(s.style, Style::Dotted);
            if b.radii == [[0.; 2]; 4] && b.rect[2].min(b.rect[3]) >= size * 4. {
                if policy == BorderPattern::Square
                    || (policy == BorderPattern::Balanced && (!dot || size * scale(t) <= 2.01))
                {
                    return centered_marks(p, b, size, dot, color(c)?, t, policy);
                }
                return straight_marks(p, b, size, dot, color(c)?, t, policy);
            }
            let pattern = if dot {
                vec![0.001, 2. * size - 0.001]
            } else {
                vec![2. * size, size]
            };
            let stroke = tiny_skia::Stroke {
                width: size,
                line_cap: if dot { LineCap::Round } else { LineCap::Butt },
                dash: StrokeDash::new(pattern, 0.),
                ..Default::default()
            };
            if let Some(path) = b.inset([size / 2.; 4]).path() {
                p.stroke_path(&path, &solid(color(c)?), &stroke, t, None)
            }
            Ok(())
        }
    }
}
impl Renderer<'_> {
    pub(crate) fn paint_box(&self, p: &mut Pixmap, b: &BoxStyle, t: Transform) -> Result<()> {
        let bounds = Rounded::new(b.rect, &b.radius)?;
        let Some(outer) = bounds.path() else {
            return Ok(());
        };
        if b.shadows.len() > 32 || b.layers.len() > 32 {
            return fail("too many shadows or backgrounds");
        }
        for s in b.shadows.iter().rev().filter(|s| !s.inset) {
            shadow(p, bounds, s, t)?
        }
        if let Some(fill) = &b.fill {
            self.fill(p, &outer, fill, rule(false), t)?
        }
        for f in b.layers.iter().rev() {
            self.fill(p, &outer, f, rule(false), t)?
        }
        let inner = if let Some(s) = &b.border {
            bounds.inset(widths(s)?)
        } else {
            bounds
        };
        for s in b.shadows.iter().rev().filter(|s| s.inset) {
            shadow(p, inner, s, t)?
        }
        if let Some(s) = &b.border {
            border(p, bounds, s, t, self.borders)?
        }
        if let Some(s) = &b.outline {
            check(&[b.outline_offset])?;
            border(
                p,
                bounds.inset(widths(s)?.map(|v| -v - b.outline_offset)),
                s,
                t,
                self.borders,
            )?
        }
        Ok(())
    }
}
/// Space marks along each edge separately, with a mark at both ends.
fn straight_marks(
    p: &mut Pixmap,
    b: Rounded,
    size: f32,
    dot: bool,
    c: Color,
    t: Transform,
    policy: BorderPattern,
) -> Result<()> {
    let [x, y, w, h] = b.rect;
    let mut path = PathBuilder::new();
    for side in 0..4 {
        let horizontal = side % 2 == 0;
        let (u, v, len) = match side {
            0 => (x, y, w),
            1 => (y, x + w - size, h),
            2 => (x, y + h - size, w),
            _ => (y, x, h),
        };
        let physical = size * scale(t);
        if dot && physical <= 3.01 && policy == BorderPattern::Compact {
            // A dot too narrow for a round cap uses a rectangular mark.
            let mut pos = if physical <= 1.01 { 0. } else { -0.5 * size };
            if (len / size).round() as usize % 2 == 1 {
                pos = 0.
            }
            if len / size > 65536. {
                return fail("too many dots");
            }
            let mut mark = |start: f32, end: f32| {
                let (x, y, w, h) = if horizontal {
                    (u + start, v, end - start, size)
                } else {
                    (v, u + start, size, end - start)
                };
                if let Some(r) = tiny_skia::Rect::from_xywh(x, y, w, h) {
                    path.push_rect(r)
                }
            };
            mark(0., size);
            mark(len - size, len);
            if ((len / size).round() as usize).is_multiple_of(2) {
                pos = if physical <= 1.01 {
                    size
                } else if physical <= 2.01 {
                    -0.5 * size
                } else {
                    size / 3.
                }
            }
            while pos < len {
                mark(pos.max(0.), (pos + size).min(len));
                pos += size * 2.;
            }
            continue;
        }
        let narrow = physical <= 2.01;
        let unit = if dot {
            size
        } else if narrow {
            3. * size
        } else {
            2. * size
        };
        let intervals = if dot {
            ((len - size) / (2. * size)).round().max(1.)
        } else {
            ((len - unit) / (if narrow { 5. } else { 3. } * size))
                .round()
                .max(1.)
        };
        if intervals > 32768. {
            return fail("too many border marks");
        }
        let step = (len - unit) / intervals;
        for i in 0..=intervals as usize {
            if dot && !horizontal && (i == 0 || i == intervals as usize) {
                continue;
            }
            let start = u + i as f32 * step;
            let (left, top, sw, sh) = if horizontal {
                (start, v, unit, size)
            } else {
                (v, start, size, unit)
            };
            if dot {
                path.push_circle(left + size / 2., top + size / 2., size / 2.)
            } else if let Some(r) = tiny_skia::Rect::from_xywh(left, top, sw, sh) {
                path.push_rect(r)
            }
        }
    }
    let mut paint = solid(c);
    paint.anti_alias = (dot && (size * scale(t) > 3.01 || policy == BorderPattern::Balanced))
        || t.kx != 0.
        || t.ky != 0.;
    if let Some(path) = path.finish() {
        p.fill_path(&path, &paint, rule(false), t, None)
    }
    Ok(())
}

/// Balanced distributes the remaining distance equally around the center.
/// Square keeps rectangular, fixed-length marks and trims the end gaps.
fn centered_marks(
    p: &mut Pixmap,
    b: Rounded,
    size: f32,
    dot: bool,
    c: Color,
    t: Transform,
    policy: BorderPattern,
) -> Result<()> {
    let [x, y, w, h] = b.rect;
    let mut path = PathBuilder::new();
    for side in 0..4 {
        let horizontal = side % 2 == 0;
        let (u, v, length) = match side {
            0 => (x, y, w),
            1 => (y, x + w - size, h),
            2 => (x, y + h - size, w),
            _ => (y, x, h),
        };
        let unit = if dot { size } else { 3. * size };
        let n = (length / (2. * unit) - 0.5).ceil().max(1.);
        if n > 32768. {
            return fail("too many border marks");
        }
        let mut mark = |start: f32, end: f32| {
            let (x, y, w, h) = if horizontal {
                (u + start, v, end - start, size)
            } else {
                (v, u + start, size, end - start)
            };
            if let Some(r) = tiny_skia::Rect::from_xywh(x, y, w, h) {
                path.push_rect(r)
            }
        };
        if policy == BorderPattern::Balanced && dot {
            for i in 0..n as u32 {
                let start = 2. * i as f32 * size;
                if side == 1 || side == 2 {
                    mark((length - start - size).max(0.), length - start);
                } else {
                    mark(start, (start + size).min(length));
                }
            }
            continue;
        }
        let cap = if dot { size } else { 2. * size };
        let (dash, edge) = if policy == BorderPattern::Balanced {
            let dash = (length - 2. * size) / (2. * n);
            (dash, size + dash * 0.5)
        } else if dot {
            (size, size)
        } else {
            let dash = unit.min((length - 2. * cap) / (2. * n - 1.));
            (dash, ((length - (2. * n - 1.) * dash) * 0.5).max(cap))
        };
        mark(0., edge);
        mark(length - edge, length);
        for i in 1..n as u32 {
            let center = length / 2. + (2. * i as f32 - n) * dash;
            mark(center - dash * 0.5, center + dash * 0.5);
        }
    }
    let mut paint = solid(c);
    paint.anti_alias = policy == BorderPattern::Balanced || t.kx != 0. || t.ky != 0.;
    if let Some(path) = path.finish() {
        p.fill_path(&path, &paint, rule(false), t, None)
    }
    Ok(())
}
