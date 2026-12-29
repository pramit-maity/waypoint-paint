use crate::*;
pub(crate) fn blend(s: &str) -> Result<B> {
    Ok(match s {
        "normal" => B::SourceOver,
        "multiply" => B::Multiply,
        "screen" => B::Screen,
        "overlay" => B::Overlay,
        "darken" => B::Darken,
        "lighten" => B::Lighten,
        "color-dodge" => B::ColorDodge,
        "color-burn" => B::ColorBurn,
        "hard-light" => B::HardLight,
        "soft-light" => B::SoftLight,
        "difference" => B::Difference,
        "exclusion" => B::Exclusion,
        "hue" => B::Hue,
        "saturation" => B::Saturation,
        "color" => B::Color,
        "luminosity" => B::Luminosity,
        "plus-lighter" => B::Plus,
        _ => return fail("unknown blend mode"),
    })
}
/// Approximate a Gaussian with three sliding-window box convolutions.
pub(crate) fn blur(data: &mut [u8], w: usize, h: usize, sigma: f32, clamp: bool) -> Result<()> {
    if !(0.0..=256.).contains(&sigma) {
        return fail("blur sigma outside 0 to 256 device pixels");
    }
    if sigma < 0.3 {
        return Ok(());
    }
    let small = ((4. * sigma * sigma + 1.).sqrt().floor() as usize - 1) / 2;
    let n = 2 * small + 1;
    let m = ((3. * (n as f32 + 2.).powi(2) - 3. - 12. * sigma * sigma) / (4. * n as f32 + 4.))
        .round() as usize;
    let mut tmp = vec![0; data.len()];
    for i in 0..3 {
        let r = small + usize::from(i >= m);
        if r != 0 {
            pass(data, &mut tmp, w, h, r, clamp);
            pass(&tmp, data, h, w, r, clamp)
        }
    }
    Ok(())
}
fn pass(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize, clamp: bool) {
    let channels = src.len() / (w * h);
    let count = (2 * r + 1) as i32;
    for y in 0..h {
        for c in 0..channels {
            let read = |x: isize| -> i32 {
                if !clamp && !(0..w as isize).contains(&x) {
                    return 0;
                }
                src[(y * w + x.clamp(0, w as isize - 1) as usize) * channels + c] as i32
            };
            let mut sum = (-(r as isize)..=r as isize).map(read).sum::<i32>();
            for x in 0..w {
                dst[(x * h + y) * channels + c] = ((sum + count / 2) / count) as u8;
                sum += read((x + r + 1) as isize) - read(x as isize - r as isize);
            }
        }
    }
}
fn colors(p: &mut Pixmap, f: &Filter) -> Result<()> {
    use Filter::*;
    let strength = match f {
        Brightness(s) | Contrast(s) | Grayscale(s) | Invert(s) | Opacity(s) | Saturate(s)
        | Sepia(s) | HueRotate(s) => *s,
        ColorMatrix(m) => {
            check(m)?;
            1.
        }
        _ => unreachable!(),
    };
    check(&[strength])?;
    if strength < 0. && !matches!(f, HueRotate(_)) {
        return fail("negative filter amount");
    }
    let k = strength.min(1.);
    let (s, c) = strength.to_radians().sin_cos();
    for px in p.data_mut().as_chunks_mut::<4>().0.iter_mut() {
        let alpha = px[3] as f32;
        let [r, g, b] = [0, 1, 2].map(|i| px[i] as f32 / alpha.max(1.));
        let a = alpha / 255.;
        let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let l = 0.213 * r + 0.715 * g + 0.072 * b;
        let mut v = [r, g, b, a];
        match f {
            Brightness(_) => {
                for x in &mut v[..3] {
                    *x *= strength
                }
            }
            Contrast(_) => {
                for x in &mut v[..3] {
                    *x = (*x - 0.5) * strength + 0.5
                }
            }
            Grayscale(_) => {
                for x in &mut v[..3] {
                    *x += k * (y - *x)
                }
            }
            Saturate(_) => {
                for x in &mut v[..3] {
                    *x = l + strength * (*x - l)
                }
            }
            Invert(_) => {
                for x in &mut v[..3] {
                    *x += k * (1. - 2. * *x)
                }
            }
            Opacity(_) => v[3] *= k,
            Sepia(_) => {
                let target = [
                    0.393 * r + 0.769 * g + 0.189 * b,
                    0.349 * r + 0.686 * g + 0.168 * b,
                    0.272 * r + 0.534 * g + 0.131 * b,
                ];
                for i in 0..3 {
                    v[i] += k * (target[i] - v[i])
                }
            }
            HueRotate(_) => {
                v[0] = l + c * (r - l) + s * (b - l);
                v[1] = l + c * (g - l) + s * (0.143 * r + 0.140 * g - 0.283 * b);
                v[2] = l + c * (b - l) + s * (l - r);
            }
            ColorMatrix(m) => {
                for (row, n) in m.as_chunks::<5>().0.iter().zip(&mut v) {
                    *n = row[0] * r + row[1] * g + row[2] * b + row[3] * a + row[4]
                }
            }
            _ => unreachable!(),
        }
        px[3] = (v[3].clamp(0., 1.) * 255.).round() as u8;
        for i in 0..3 {
            px[i] = (v[i].clamp(0., 1.) * px[3] as f32).round() as u8
        }
    }
    Ok(())
}
pub(crate) fn apply(p: &mut Pixmap, filters: &[Filter], t: Transform, clamp: bool) -> Result<()> {
    if filters.len() > 32 {
        return fail("too many filters");
    }
    let (w, h) = (p.width() as usize, p.height() as usize);
    for f in filters {
        match f {
            Filter::Blur(s) => blur(p.data_mut(), w, h, s * scale(t), clamp)?,
            Filter::DropShadow {
                offset: [x, y],
                blur: s,
                color: name,
            } => {
                check(&[*x, *y])?;
                let mut a = Mask::from_pixmap(p.as_ref(), MaskType::Alpha);
                blur(a.data_mut(), w, h, s * scale(t), false)?;
                let mut q = surface(p.width(), p.height())?;
                q.fill(color(name)?);
                q.apply_mask(&a);
                let tr = Transform::from_translate(x * t.sx + y * t.kx, x * t.ky + y * t.sy);
                p.draw_pixmap(
                    0,
                    0,
                    q.as_ref(),
                    &PixmapPaint {
                        blend_mode: B::DestinationOver,
                        quality: tiny_skia::FilterQuality::Bilinear,
                        ..Default::default()
                    },
                    tr,
                    None,
                );
            }
            _ => colors(p, f)?,
        }
    }
    Ok(())
}
/// Preserve luminance when either end of a channel range needs clipping.
pub(crate) fn nonseparable(dst: &mut Pixmap, src: &Pixmap, opacity: f32, mode: B) {
    fn lum([r, g, b]: [f32; 3]) -> f32 {
        0.3 * r + 0.59 * g + 0.11 * b
    }
    fn min(c: [f32; 3]) -> f32 {
        c[0].min(c[1]).min(c[2])
    }
    fn max(c: [f32; 3]) -> f32 {
        c[0].max(c[1]).max(c[2])
    }
    fn sat(c: [f32; 3]) -> f32 {
        max(c) - min(c)
    }
    fn tint(c: [f32; 3], s: f32) -> [f32; 3] {
        if sat(c) == 0. {
            return [0.; 3];
        }
        c.map(|v| (v - min(c)) * s / sat(c))
    }
    for (d, s) in dst
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(src.data().as_chunks::<4>().0.iter())
    {
        if s[3] == 0 {
            continue;
        }
        let sa = s[3] as f32 * opacity / 255.;
        let da = d[3] as f32 / 255.;
        let a = [0, 1, 2].map(|k| s[k] as f32 / s[3] as f32);
        let b = [0, 1, 2].map(|k| d[k] as f32 / d[3].max(1) as f32);
        let (c, l) = match mode {
            B::Hue => (tint(a, sat(b)), lum(b)),
            B::Saturation => (tint(b, sat(a)), lum(b)),
            B::Color => (a, lum(b)),
            B::Luminosity => (b, lum(a)),
            _ => unreachable!(),
        };
        let v = c.map(|x| x + l - lum(c));
        let gain = if min(v) < 0. {
            l / (l - min(v))
        } else if max(v) > 1. {
            (1. - l) / (max(v) - l)
        } else {
            1.
        };
        let alpha = sa + da - sa * da;
        for i in 0..3 {
            let mixed = l + (v[i] - l) * gain;
            d[i] = ((a[i] * sa * (1. - da) + b[i] * da * (1. - sa) + mixed * sa * da)
                .clamp(0., alpha)
                * 255.)
                .round() as u8;
        }
        d[3] = (alpha * 255.).round() as u8;
    }
}

/// Expand the input region backwards through each effect. A displaced
/// shadow can reach the viewport even when the source is entirely outside.
pub(crate) fn padding(filters: &[Filter], t: Transform) -> Result<[u32; 4]> {
    if filters.len() > 32 {
        return fail("too many filters");
    }
    let mut edges = [0u32; 4];
    for f in filters.iter().rev() {
        let (sigma, dx, dy) = match f {
            Filter::Blur(v) => (*v * scale(t), 0., 0.),
            Filter::DropShadow {
                offset: [x, y],
                blur,
                ..
            } => {
                check(&[*x, *y])?;
                (*blur * scale(t), x * t.sx + y * t.kx, x * t.ky + y * t.sy)
            }
            _ => continue,
        };
        let r = blur_pad(sigma)? as f32;
        for (edge, shift) in edges.iter_mut().zip([dx, dy, -dx, -dy]) {
            if !shift.is_finite() || shift.abs() > 16384. {
                return fail("shadow displacement exceeds layer limit");
            }
            *edge += (r + shift).max(0.).ceil() as u32;
            if *edge > 16384 {
                return fail("filter padding exceeds layer limit");
            }
        }
    }
    Ok(edges)
}
pub(crate) fn blur_pad(sigma: f32) -> Result<u32> {
    if !(0.0..=256.).contains(&sigma) {
        return fail("invalid device blur radius");
    }
    Ok(if sigma < 0.3 {
        0
    } else {
        (3. * sigma).ceil() as u32 + 3
    })
}
