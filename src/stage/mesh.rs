use super::*;
use std::f32::consts::{PI, TAU};
#[derive(Default)]
struct Mesh {
    v: Vec<Vertex>,
    i: Vec<u32>,
}
impl Mesh {
    fn grid(&mut self, nu: u32, nv: u32, point: impl Fn(f32, f32) -> (Vec3, Vec3)) {
        let base = self.v.len() as u32;
        for j in 0..=nv {
            for i in 0..=nu {
                let u = i as f32 / nu as f32;
                let v = j as f32 / nv as f32;
                let (p, n) = point(u, v);
                self.v.push(Vertex {
                    p: p.extend(1.).to_array(),
                    n: n.extend(0.).to_array(),
                    uv: [u, 1. - v],
                    color: [1.; 4],
                });
                if j < nv && i < nu {
                    let a = base + j * (nu + 1) + i;
                    let b = a + nu + 1;
                    self.i.extend_from_slice(&[a, a + 1, b, b, a + 1, b + 1]);
                }
            }
        }
    }
    fn build(g: &Geometry) -> Result<Self> {
        let mut m = Mesh::default();
        match g {
            Geometry::Plane => m.grid(1, 1, |u, v| (Vec3::new(u - 0.5, v - 0.5, 0.), Vec3::Z)),
            Geometry::Cube => {
                for n in [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, Vec3::Z, -Vec3::Z] {
                    let up = if n.y.abs() > 0.5 { Vec3::Z } else { Vec3::Y };
                    m.grid(1, 1, |u, v| {
                        (n * 0.5 + up.cross(n) * (u - 0.5) + up * (v - 0.5), n)
                    })
                }
            }
            Geometry::Sphere => m.grid(96, 48, |u, v| {
                let (s, c) = (u * TAU).sin_cos();
                let (y, r) = ((v - 0.5) * PI).sin_cos();
                let p = Vec3::new(c * r, y, -s * r);
                (p, p)
            }),
            Geometry::Torus { tube } => {
                if !(0.001..1.).contains(tube) {
                    return fail("torus tube must be in [0.001,1)");
                }
                m.grid(128, 48, |u, v| {
                    let (s, c) = (u * TAU).sin_cos();
                    let (z, r) = (v * TAU).sin_cos();
                    let d = Vec3::new(c, s, 0.);
                    let n = d * r + Vec3::Z * z;
                    (d + n * *tube, n)
                })
            }
            Geometry::Cylinder => {
                let dir = |u: f32| {
                    let (s, c) = (TAU * u).sin_cos();
                    Vec3::new(c, 0., -s)
                };
                m.grid(96, 1, |u, v| (dir(u) + Vec3::Y * (v - 0.5), dir(u)));
                for side in [-1., 1.] {
                    m.grid(96, 1, |u, v| {
                        (
                            dir(u) * (0.5 + side * (0.5 - v)) + Vec3::Y * side * 0.5,
                            Vec3::Y * side,
                        )
                    })
                }
            }
            Geometry::Mesh {
                positions,
                indices,
                normals,
                uv,
                colors,
            } => {
                let len = positions.len();
                if !(3..=1_000_000).contains(&len)
                    || indices.is_empty()
                    || indices.len() > 3_000_000
                    || !indices.len().is_multiple_of(3)
                    || indices.iter().any(|&i| i as usize >= len)
                    || [normals.len(), uv.len(), colors.len()]
                        .into_iter()
                        .any(|n| n != 0 && n != len)
                {
                    return fail("invalid indexed mesh or attributes");
                }
                let mut smooth = vec![Vec3::ZERO; len];
                if normals.is_empty() {
                    for tri in indices.as_chunks::<3>().0 {
                        let [a, b, c] = tri.map(|i| Vec3::from(positions[i as usize]));
                        for &i in tri {
                            smooth[i as usize] += (b - a).cross(c - a)
                        }
                    }
                }
                for (i, &p) in positions.iter().enumerate() {
                    let n = normals
                        .get(i)
                        .copied()
                        .map(Vec3::from)
                        .unwrap_or_else(|| smooth[i].try_normalize().unwrap_or(Vec3::Z));
                    m.v.push(Vertex {
                        p: Vec3::from(p).extend(1.).to_array(),
                        n: n.extend(0.).to_array(),
                        uv: uv.get(i).copied().unwrap_or([0.; 2]),
                        color: colors.get(i).copied().unwrap_or([1.; 4]),
                    })
                }
                m.i = indices.clone()
            }
        }
        Ok(m)
    }
}
impl Prepared {
    pub(super) fn make_draw(
        &mut self,
        node: &Node,
        g: &Geometry,
        world: Mat4,
        mut params: Params,
        tex: usize,
    ) -> Result<Draw> {
        if !valid_color(node.color)
            || !(0.0..=1.).contains(&node.roughness)
            || !(0.0..=256.).contains(&node.specular)
        {
            return fail("invalid material");
        }
        let mut m = Mesh::build(g)?;
        self.vertices += m.v.len();
        self.indices += m.i.len();
        if self.vertices > 1_000_000 || self.indices > 3_000_000 || self.draws.len() >= 4096 {
            return fail("geometry budget exceeded");
        }
        let normal = world.inverse().transpose();
        let mut gain = 0.0f32;
        let mut blend = node.color[3] < 1. || self.translucent[tex];
        for v in &mut m.v {
            let p = world * Vec4::from(v.p);
            let n = (normal * Vec4::from(v.n))
                .truncate()
                .try_normalize()
                .ok_or("zero or invalid normal")?;
            if !bounded(p.truncate())
                || !valid_color(v.color)
                || !v.uv.iter().all(|u| u.abs() <= 1e6)
            {
                return fail("invalid vertex");
            }
            let color = Vec4::from(node.color) * Vec4::from(v.color);
            gain = gain.max(color.truncate().abs().max_element());
            if gain > 256. {
                return fail("excessive material gain");
            }
            v.p = p.to_array();
            v.n = n.extend(0.).to_array();
            v.color = premul(color.to_array()).to_array();
            blend |= color.w < 1.;
        }
        if world.determinant() < 0. {
            for t in m.i.as_chunks_mut::<3>().0 {
                t.swap(0, 1)
            }
        }
        params.material[0] = 2. + 254. * (1. - node.roughness).powi(3);
        params.eye[3] = node.specular;
        if node.unlit {
            params.sun[3] = 1.;
            params.material[1] = 0.;
            params.eye[3] = 0.;
        }
        if gain * self.peak[tex] * (params.sun[3] + params.material[1])
            + params.eye[3] * params.material[1]
            > 65000.
        {
            return fail("lighting or texture gain exceeds RGBA16F range");
        }
        Ok(Draw {
            v: m.v,
            i: m.i,
            params,
            tex,
            blend,
            two: node.double_sided,
            depth: 0.,
        })
    }
}
