//! Independent reference path. Clip before dividing by w and interpolate
//! attributes with reciprocal w. Device depth is already post-projection.
use super::*;
#[derive(Clone, Copy)]
struct V {
    clip: Vec4,
    p: Vec3,
    n: Vec3,
    uv: Vec2,
    color: Vec4,
}
impl V {
    fn new(v: Vertex, m: Mat4) -> Self {
        let p = Vec4::from(v.p);
        Self {
            clip: m * p,
            p: p.truncate(),
            n: Vec4::from(v.n).truncate(),
            uv: v.uv.into(),
            color: v.color.into(),
        }
    }
    fn lerp(self, b: Self, t: f32) -> Self {
        Self {
            clip: self.clip.lerp(b.clip, t),
            p: self.p.lerp(b.p, t),
            n: self.n.lerp(b.n, t),
            uv: self.uv.lerp(b.uv, t),
            color: self.color.lerp(b.color, t),
        }
    }
    fn distance(self, k: usize) -> f32 {
        let [x, y, z, w] = self.clip.to_array();
        [x + w, w - x, y + w, w - y, z, w - z][k]
    }
}
fn clip(mut poly: Vec<V>) -> Vec<V> {
    for plane in 0..6 {
        if poly.is_empty() {
            break;
        }
        if poly.iter().all(|p| p.distance(plane) >= 0.) {
            continue;
        }
        let mut out = Vec::with_capacity(10);
        let mut a = poly[poly.len() - 1];
        let mut da = a.distance(plane);
        for b in poly {
            let db = b.distance(plane);
            if (da < 0.) != (db < 0.) {
                out.push(a.lerp(b, da / (da - db)))
            }
            if db >= 0. {
                out.push(b)
            }
            a = b;
            da = db;
        }
        poly = out;
    }
    poly
}
fn sample(tex: &Frame, uv: Vec2, nearest: bool) -> Vec4 {
    if tex.pixels.len() == 1 {
        return tex.pixels[0];
    }
    let size = Vec2::new(tex.width as f32, tex.height as f32);
    let p = (uv * size - Vec2::splat(0.5)).clamp(Vec2::ZERO, size - Vec2::ONE);
    if nearest {
        return tex.pixels[(p.y.round() as u32 * tex.width + p.x.round() as u32) as usize];
    }
    let f = p - p.floor();
    let x = p.x as u32;
    let y = p.y as u32;
    let row = |j: u32| {
        let i = j * tex.width;
        tex.pixels[(i + x) as usize]
            .lerp(tex.pixels[(i + (x + 1).min(tex.width - 1)) as usize], f.x)
    };
    row(y).lerp(row((y + 1).min(tex.height - 1)), f.y)
}
fn unit(v: Vec3) -> Vec3 {
    v / v.length_squared().max(1e-16).sqrt()
}
fn shade(p: Vec3, n: Vec3, base: Vec4, params: &Params) -> Vec4 {
    let l = Vec4::from(params.sun);
    let e = Vec4::from(params.eye);
    let normal = unit(n);
    let diffuse = normal.dot(l.truncate()).clamp(0., 1.) * params.material[1];
    let h = unit(l.truncate() + unit(e.truncate() - p));
    let spec = normal.dot(h).clamp(0., 1.).powf(params.material[0]) * e.w * diffuse * base.w;
    (base.truncate() * (diffuse + l.w) + Vec3::splat(spec)).extend(base.w)
}
struct Target {
    frame: Frame,
    depth: Vec<f32>,
    work: u64,
}
impl Target {
    fn triangle(&mut self, mut v: [V; 3], d: &Draw, tex: &Frame, nearest: bool) -> Result<()> {
        if v.iter().any(|p| p.clip.w <= 0.) {
            return Ok(());
        }
        let width = self.frame.width;
        let height = self.frame.height;
        let size = Vec2::new(width as f32, height as f32);
        let xy = |a: V| {
            let p = a.clip.truncate() / a.clip.w;
            (Vec2::new(1. + p.x, 1. - p.y) * 0.5 * size * 256.).round() / 256.
        };
        let mut q = v.map(xy);
        let area = (q[1] - q[0]).perp_dot(q[2] - q[0]);
        if area == 0. || (!d.two && area > 0.) {
            return Ok(());
        }
        if area < 0. {
            v.swap(1, 2);
            q.swap(1, 2)
        }
        let [a, b, c] = q;
        let min = a.min(b).min(c).floor().max(Vec2::ZERO);
        let max = a.max(b).max(c).ceil().min(size);
        let w = v.map(|p| p.clip.w.recip());
        let z = Vec3::from(v.map(|p| p.clip.z / p.clip.w));
        let edges = [(b, c), (c, a), (a, b)];
        let inclusive = edges.map(|(a, b)| b.y < a.y || (a.y == b.y && b.x > a.x));
        self.work += (max.x - min.x).max(0.) as u64 * (max.y - min.y).max(0.) as u64;
        if self.work > 800_000_000 {
            return fail("CPU triangle overdraw budget exceeded");
        }
        for y in min.y as u32..max.y as u32 {
            for x in min.x as u32..max.x as u32 {
                let point = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let edge = edges.map(|(a, b)| (b - a).perp_dot(point - a));
                if (0..3).any(|i| edge[i] < 0. || (edge[i] == 0. && !inclusive[i])) {
                    continue;
                }
                let bary = Vec3::from(edge) / area.abs();
                let depth = bary.dot(z);
                let idx = (y * width + x) as usize;
                if depth > self.depth[idx] {
                    continue;
                }
                let weights = bary * Vec3::from(w);
                let [r, s, t] = (weights / weights.element_sum()).to_array();
                let [a, b, c] = v;
                let uv = a.uv * r + b.uv * s + c.uv * t;
                let base = (a.color * r + b.color * s + c.color * t) * sample(tex, uv, nearest);
                let src = shade(
                    a.p * r + b.p * s + c.p * t,
                    a.n * r + b.n * s + c.n * t,
                    base,
                    &d.params,
                );
                if d.blend {
                    self.frame.pixels[idx] = src + self.frame.pixels[idx] * (1. - src.w)
                } else {
                    self.frame.pixels[idx] = src;
                    self.depth[idx] = depth
                }
            }
        }
        Ok(())
    }
}
pub(super) fn render(s: &Prepared, width: u32, height: u32) -> Result<Frame> {
    let len = (width * height) as usize;
    let mut target = Target {
        frame: Frame {
            width,
            height,
            pixels: vec![s.clear; len],
        },
        depth: vec![1.; len],
        work: 0,
    };
    for d in &s.draws {
        let vp = Mat4::from_cols_array_2d(&d.params.vp);
        let vertices: Vec<_> = d.v.iter().map(|&v| V::new(v, vp)).collect();
        for ids in d.i.as_chunks::<3>().0 {
            let poly = clip(ids.map(|i| vertices[i as usize]).to_vec());
            for j in 2..poly.len() {
                target.triangle(
                    [poly[0], poly[j - 1], poly[j]],
                    d,
                    &s.textures[d.tex],
                    s.nearest[d.tex],
                )?
            }
        }
    }
    Ok(target.frame)
}
