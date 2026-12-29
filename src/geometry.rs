use crate::*;
use svgtypes::{SimplePathSegment as Seg, SimplifyingPathParser};
pub(crate) fn scale(t: Transform) -> f32 {
    t.sx.hypot(t.ky).max(t.sy.hypot(t.kx))
}
pub(crate) fn check(ns: &[f32]) -> Result<()> {
    if ns.iter().all(|x| x.is_finite() && x.abs() <= 1_000_000.) {
        Ok(())
    } else {
        fail("invalid geometry")
    }
}
pub(crate) fn valid_rect(r: Rect) -> Result<()> {
    check(&r)?;
    if r[2] < 0. || r[3] < 0. {
        return fail("negative rectangle size");
    }
    Ok(())
}
pub(crate) fn rule(even: bool) -> FillRule {
    if even {
        FillRule::EvenOdd
    } else {
        FillRule::Winding
    }
}
pub(crate) fn parse_path(s: &str) -> Result<Path> {
    let mut b = PathBuilder::new();
    for (num, seg) in SimplifyingPathParser::from(s).enumerate() {
        if num >= 32_768 {
            return fail("too many path segments");
        }
        match seg.map_err(|e| format!("SVG path: {e}"))? {
            Seg::MoveTo { x, y } => b.move_to(x as f32, y as f32),
            Seg::LineTo { x, y } => b.line_to(x as f32, y as f32),
            Seg::Quadratic { x1, y1, x, y } => b.quad_to(x1 as f32, y1 as f32, x as f32, y as f32),
            Seg::CurveTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => b.cubic_to(
                x1 as f32, y1 as f32, x2 as f32, y2 as f32, x as f32, y as f32,
            ),
            Seg::ClosePath => b.close(),
        }
    }
    let path = b.finish().ok_or("empty path")?;
    let r = path.bounds();
    check(&[r.left(), r.top(), r.right(), r.bottom()])?;
    Ok(path)
}
#[derive(Clone, Copy)]
pub(crate) struct Rounded {
    pub rect: Rect,
    pub radii: [Point; 4],
}
impl Rounded {
    pub fn new(r: Rect, radius: &Radius) -> Result<Self> {
        valid_rect(r)?;
        let mut corners = match radius {
            Radius::All(v) => [[*v; 2]; 4],
            Radius::Corners(a) => a.map(|v| [v; 2]),
            Radius::Elliptic(a) => *a,
        };
        for c in &mut corners {
            check(c)?;
            if c[0] < 0. || c[1] < 0. {
                return fail("negative radius");
            }
            if c.contains(&0.) {
                *c = [0.; 2]
            }
        }
        Ok(Self {
            rect: r,
            radii: corners,
        }
        .normalize())
    }
    fn normalize(mut self) -> Self {
        let [a, b, c, d] = self.radii;
        let [_, _, w, h] = self.rect;
        let mut factor = 1f32;
        for (len, sum) in [
            (w, a[0] + b[0]),
            (h, b[1] + c[1]),
            (w, c[0] + d[0]),
            (h, d[1] + a[1]),
        ] {
            if sum > len && sum > 0. {
                factor = factor.min(len / sum)
            }
        }
        for pair in &mut self.radii {
            for r in pair {
                *r *= factor
            }
        }
        self
    }
    pub fn inset(self, [t, r, b, l]: [f32; 4]) -> Self {
        let [x, y, w, h] = self.rect;
        let mut a = self.radii;
        for (rad, [dx, dy]) in a.iter_mut().zip([[l, t], [r, t], [r, b], [l, b]]) {
            if !rad.contains(&0.) {
                rad[0] = (rad[0] - dx).max(0.);
                rad[1] = (rad[1] - dy).max(0.);
                if rad.contains(&0.) {
                    *rad = [0.; 2]
                }
            }
        }
        Self {
            rect: [x + l, y + t, (w - l - r).max(0.), (h - t - b).max(0.)],
            radii: a,
        }
        .normalize()
    }
    pub fn path(&self) -> Option<Path> {
        let [x, y, w, h] = self.rect;
        if w <= 0. || h <= 0. {
            return None;
        }
        let [a, b, c, d] = self.radii;
        let (r, bt) = (x + w, y + h);
        let k = 0.44771525;
        let mut p = PathBuilder::new();
        p.move_to(x + a[0], y);
        p.line_to(r - b[0], y);
        if b[0] > 0. {
            p.cubic_to(r - b[0] * k, y, r, y + b[1] * k, r, y + b[1]);
        }
        p.line_to(r, bt - c[1]);
        if c[0] > 0. {
            p.cubic_to(r, bt - c[1] * k, r - c[0] * k, bt, r - c[0], bt);
        }
        p.line_to(x + d[0], bt);
        if d[0] > 0. {
            p.cubic_to(x + d[0] * k, bt, x, bt - d[1] * k, x, bt - d[1]);
        }
        p.line_to(x, y + a[1]);
        if a[0] > 0. {
            p.cubic_to(x, y + a[1] * k, x + a[0] * k, y, x + a[0], y);
        }
        p.close();
        p.finish()
    }
}
impl Clip {
    pub(crate) fn raster(&self, w: u32, h: u32, t: Transform) -> Result<Mask> {
        let mut m = mask(w, h)?;
        match self {
            Clip::Box { rect, radius } => {
                if let Some(path) = Rounded::new(*rect, radius)?.path() {
                    m.fill_path(&path, rule(false), true, t)
                }
            }
            Clip::Path { d, evenodd } => m.fill_path(&parse_path(d)?, rule(*evenodd), true, t),
        }
        Ok(m)
    }
}
