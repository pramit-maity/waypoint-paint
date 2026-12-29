//! Standalone linear-light 3D and hybrid display-list renderer.
mod gpu;
mod layers;
pub use layers::{Layer, LayerStack};
mod hdr;
mod mesh;
mod panel;
mod program;
mod software;
use crate::{Resources, Result, Scene, dimensions, fail};
use bytemuck::{Pod, Zeroable};
use glam::{EulerRot, Mat4, Quat, Vec2, Vec3, Vec4};
pub use gpu::Gpu;
pub use hdr::{Frame, pq_decode, pq_encode};
use serde::{Deserialize, Serialize};
pub use wgpu;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Stage {
    pub width: u32,
    pub height: u32,
    pub clear: [f32; 4],
    pub camera: Camera,
    pub sun: [f32; 3],
    pub ambient: f32,
    pub intensity: f32,
    pub nodes: Vec<Node>,
}
impl Default for Stage {
    fn default() -> Self {
        Self {
            width: 960,
            height: 600,
            clear: [0.008, 0.014, 0.028, 1.],
            camera: Camera::default(),
            sun: [-0.5, 0.8, 0.6],
            ambient: 0.18,
            intensity: 1.25,
            nodes: vec![],
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Camera {
    pub eye: [f32; 3],
    pub target: [f32; 3],
    pub up: [f32; 3],
    pub near: f32,
    pub far: f32,
    pub fov: f32,
    pub ortho_height: Option<f32>,
    /// Optional column-major world-to-clip matrix, depth range 0..w.
    pub view_projection: Option<[f32; 16]>,
}
impl Default for Camera {
    fn default() -> Self {
        Self {
            eye: [0., 0., 5.],
            target: [0.; 3],
            up: [0., 1., 0.],
            near: 0.05,
            far: 1000.,
            fov: 45.,
            ortho_height: None,
            view_projection: None,
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Node {
    pub translate: [f32; 3],
    pub rotate: [f32; 3],
    pub scale: [f32; 3],
    pub matrix: Option<[f32; 16]>,
    pub geometry: Option<Geometry>,
    pub children: Vec<Node>,
    pub color: [f32; 4],
    pub specular: f32,
    pub roughness: f32,
    pub unlit: bool,
    pub double_sided: bool,
    pub image: Option<String>,
    pub panel: Option<Scene>,
}
impl Default for Node {
    fn default() -> Self {
        Self {
            translate: [0.; 3],
            rotate: [0.; 3],
            scale: [1.; 3],
            matrix: None,
            geometry: None,
            children: vec![],
            color: [1.; 4],
            specular: 0.45,
            roughness: 0.4,
            unlit: false,
            double_sided: false,
            image: None,
            panel: None,
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Geometry {
    Plane,
    Cube,
    Sphere,
    Torus {
        tube: f32,
    },
    Cylinder,
    Mesh {
        positions: Vec<[f32; 3]>,
        indices: Vec<u32>,
        #[serde(default)]
        normals: Vec<[f32; 3]>,
        #[serde(default)]
        uv: Vec<[f32; 2]>,
        #[serde(default)]
        colors: Vec<[f32; 4]>,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Backend {
    #[default]
    Auto,
    Cpu,
    Gpu,
    Hardware,
}
impl std::str::FromStr for Backend {
    type Err = String;
    fn from_str(s: &str) -> Result<Self> {
        match s {
            "auto" => Ok(Self::Auto),
            "cpu" => Ok(Self::Cpu),
            "gpu" => Ok(Self::Gpu),
            "hardware" => Ok(Self::Hardware),
            _ => fail("expected auto, hardware, gpu or cpu"),
        }
    }
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Vertex {
    p: [f32; 4],
    n: [f32; 4],
    uv: [f32; 2],
    color: [f32; 4],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    vp: [[f32; 4]; 4],
    sun: [f32; 4],
    eye: [f32; 4],
    material: [f32; 4],
}
struct Draw {
    v: Vec<Vertex>,
    i: Vec<u32>,
    params: Params,
    tex: usize,
    blend: bool,
    two: bool,
    depth: f32,
}
/// Immutable geometry, camera and textures, ready to render with either backend.
pub struct Prepared {
    w: u32,
    h: u32,
    clear: Vec4,
    draws: Vec<Draw>,
    textures: Vec<Frame>,
    nearest: Vec<bool>,
    translucent: Vec<bool>,
    peak: Vec<f32>,
    encoded: bool,
    vertices: usize,
    indices: usize,
    texels: usize,
    nodes: usize,
}
fn valid_color(c: [f32; 4]) -> bool {
    c[..3].iter().all(|v| v.abs() <= 256.) && (0.0..=1.).contains(&c[3])
}
fn premul(c: [f32; 4]) -> Vec4 {
    Vec4::from_array(c) * Vec4::new(c[3], c[3], c[3], 1.)
}
fn bounded(x: Vec3) -> bool {
    x.is_finite() && x.abs().max_element() <= 1e6
}
impl Stage {
    pub fn read(data: &[u8]) -> Result<Self> {
        if data.len() > 16 * 1024 * 1024 {
            return fail("stage exceeds 16 MiB");
        }
        serde_json::from_slice(data).map_err(|e| e.to_string())
    }
    pub fn prepare(&self, r: &Resources) -> Result<Prepared> {
        let mut out = Prepared::new(self.width, self.height, premul(self.clear))?;
        let c = &self.camera;
        let eye = Vec3::from(c.eye);
        let forward = Vec3::from(c.target) - eye;
        let up = Vec3::from(c.up);
        let sun = Vec3::from(self.sun);
        if !valid_color(self.clear)
            || !bounded(eye)
            || !bounded(forward)
            || !bounded(up)
            || !bounded(sun)
            || sun.try_normalize().is_none()
            || forward.cross(up).length_squared() < 1e-12
            || !(0.01..179.99).contains(&c.fov)
            || !(0.00001..c.far).contains(&c.near)
            || c.far > 1e7
            || c.ortho_height.is_some_and(|h| !(0.0001..=1e6).contains(&h))
            || !(0.0..=16.).contains(&self.ambient)
            || !(0.0..=16.).contains(&self.intensity)
        {
            return fail("invalid camera, lighting or clear color");
        }
        let aspect = self.width as f32 / self.height as f32;
        let view = Mat4::look_at_rh(eye, eye + forward, up);
        let vp = if let Some(m) = c.view_projection {
            Mat4::from_cols_array(&m)
        } else if let Some(h) = c.ortho_height {
            let y = h * 0.5;
            let x = y * aspect;
            Mat4::orthographic_rh(-x, x, -y, y, c.near, c.far) * view
        } else {
            Mat4::perspective_rh(c.fov.to_radians(), aspect, c.near, c.far) * view
        };
        if !vp.is_finite()
            || !vp.inverse().is_finite()
            || vp.to_cols_array().iter().any(|v| v.abs() > 1e12)
        {
            return fail("bad projection");
        }
        let params = Params {
            vp: vp.to_cols_array_2d(),
            sun: sun.normalize().extend(self.ambient).to_array(),
            eye: eye.extend(0.).to_array(),
            material: [0., self.intensity, 0., 0.],
        };
        let mut cache = std::collections::HashMap::new();
        let mut pending: Vec<_> = self
            .nodes
            .iter()
            .rev()
            .map(|n| (n, Mat4::IDENTITY, 0))
            .collect();
        while let Some((n, parent, depth)) = pending.pop() {
            out.nodes += 1;
            if depth > 32 || out.nodes > 4096 || n.children.len() > 4096 {
                return fail("node budget exceeded");
            }
            let [x, y, z] = n.rotate.map(f32::to_radians);
            let mut world = parent
                * Mat4::from_scale_rotation_translation(
                    n.scale.into(),
                    Quat::from_euler(EulerRot::ZYX, z, y, x),
                    n.translate.into(),
                );
            if let Some(m) = n.matrix {
                world *= Mat4::from_cols_array(&m)
            }
            if !world.inverse().is_finite()
                || !world.is_finite()
                || world.to_cols_array().iter().any(|x| x.abs() > 1e8)
            {
                return fail("invalid or singular transform");
            }
            pending.extend(
                n.children
                    .iter()
                    .rev()
                    .map(|child| (child, world, depth + 1)),
            );
            if let Some(shape) = &n.geometry {
                let tex = match (&n.image, &n.panel) {
                    (Some(key), None) => {
                        if let Some(id) = cache.get(key) {
                            *id
                        } else {
                            let id = if let Some(hdr) = r.hdr.get(key) {
                                out.add_texture(hdr.clone())?
                            } else {
                                out.add_texture(Frame::pixmap(r.image(key)?))?
                            };
                            cache.insert(key, id);
                            id
                        }
                    }
                    (None, Some(scene)) => out.add_texture(Frame::pixmap(&scene.render(r, 1.)?))?,
                    (Some(_), Some(_)) => return fail("choose a panel or image"),
                    _ => 0,
                };
                let projective = world.row(3) != Vec4::W;
                let mut d = if projective {
                    if !n.unlit {
                        return fail("projective local matrices need unlit material");
                    }
                    let projection = vp * world;
                    if !projection.is_finite() {
                        return fail("invalid projective matrix");
                    }
                    out.make_draw(
                        n,
                        shape,
                        Mat4::IDENTITY,
                        Params {
                            vp: projection.to_cols_array_2d(),
                            ..params
                        },
                        tex,
                    )?
                } else {
                    out.make_draw(n, shape, world, params, tex)?
                };
                let f = forward.normalize();
                d.depth =
                    d.v.iter()
                        .map(|v| (Vec4::from(v.p).truncate() - eye).dot(f))
                        .sum::<f32>()
                        / d.v.len() as f32;
                if projective {
                    let center = world.w_axis;
                    if center.w.abs() > 1e-6 {
                        d.depth = (center.truncate() / center.w - eye).dot(f);
                    }
                }
                out.draws.push(d);
            } else if n.image.is_some() || n.panel.is_some() {
                return fail("texture needs geometry");
            }
        }
        out.draws.sort_by(|a, b| {
            a.blend.cmp(&b.blend).then_with(|| {
                if a.blend {
                    b.depth.total_cmp(&a.depth)
                } else {
                    std::cmp::Ordering::Equal
                }
            })
        });
        Ok(out)
    }
}
impl Prepared {
    fn new(w: u32, h: u32, clear: Vec4) -> Result<Self> {
        dimensions(w, h)?;
        Ok(Self {
            w,
            h,
            clear,
            draws: vec![],
            nearest: vec![false],
            translucent: vec![false],
            peak: vec![1.],
            encoded: false,
            textures: vec![Frame {
                width: 1,
                height: 1,
                pixels: vec![Vec4::ONE],
            }],
            vertices: 0,
            indices: 0,
            texels: 0,
            nodes: 0,
        })
    }
    fn add_texture(&mut self, tex: Frame) -> Result<usize> {
        self.texels += tex.pixels.len();
        if self.texels > 16_777_216 || self.textures.len() >= 1024 {
            return fail("texture budget exceeded");
        }
        self.nearest.push(false);
        self.translucent.push(tex.pixels.iter().any(|p| p.w < 1.));
        let peak = tex
            .pixels
            .iter()
            .map(|p| {
                if p.w > 0. {
                    p.truncate().abs().max_element() / p.w
                } else {
                    0.
                }
            })
            .fold(0.0f32, f32::max);
        if peak > 65504. {
            return fail("texture exceeds RGBA16F range");
        }
        self.peak.push(peak);
        self.textures.push(tex);
        Ok(self.textures.len() - 1)
    }
    /// True for SDR display lists using encoded sRGB working-space blending.
    pub fn uses_srgb_blending(&self) -> bool {
        self.encoded
    }
    fn finish(&self, raw: Frame, ss: u32) -> Frame {
        let mut frame = raw.resolve(ss);
        if self.encoded {
            for p in &mut frame.pixels {
                let a = p.w.clamp(0., 1.);
                *p = if a > 0. {
                    let rgb = (p.truncate() / a).clamp(Vec3::ZERO, Vec3::ONE);
                    (Vec3::from(rgb.to_array().map(hdr::linear)) * a).extend(a)
                } else {
                    Vec4::ZERO
                };
            }
        }
        frame
    }
    pub fn render_on(&self, gpu: &Gpu, ss: u32) -> Result<Frame> {
        let texture = gpu.render_texture(self, ss)?;
        Ok(self.finish(gpu.readback(&texture)?, ss))
    }
    pub fn triangles(&self) -> usize {
        self.indices / 3
    }
    pub fn render(&self, backend: Backend, ss: u32) -> Result<(Frame, String)> {
        let (w, h) = self.size(ss)?;
        if backend != Backend::Cpu {
            match Gpu::new(backend == Backend::Hardware)
                .and_then(|g| Ok((self.render_on(&g, ss)?, g.description())))
            {
                Ok(done) => return Ok(done),
                Err(e) if backend == Backend::Auto => {
                    return Ok((
                        self.finish(software::render(self, w, h)?, ss),
                        format!("Rust CPU fallback ({e})"),
                    ));
                }
                Err(e) => return Err(e),
            }
        }
        Ok((
            self.finish(software::render(self, w, h)?, ss),
            "Rust CPU".into(),
        ))
    }
    fn size(&self, ss: u32) -> Result<(u32, u32)> {
        if !(1..=3).contains(&ss) {
            return fail("supersampling must be 1, 2 or 3");
        }
        dimensions(self.w * ss, self.h * ss)?;
        Ok((self.w * ss, self.h * ss))
    }
}
