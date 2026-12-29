//! Compile supported top-level display items into indexed geometry.
//! Other items are batched into CPU-painted textures, preserving painter order.
use super::*;
use crate::{
    BorderPattern, Fill, Fit, Item, Radius,
    geometry::{Rounded, parse_path, valid_rect},
};
use lyon_tessellation::{self as lyon, math::point};
fn rgba(s: &str) -> Result<[f32; 4]> {
    let c = crate::color(s)?;
    Ok([
        hdr::linear(c.red()),
        hdr::linear(c.green()),
        hdr::linear(c.blue()),
        c.alpha(),
    ])
}
fn tessellate(path: tiny_skia::Path, even: bool, dpr: f32) -> Result<Option<Geometry>> {
    use tiny_skia::PathSegment as P;
    let xy = |p: tiny_skia::Point| point(p.x * dpr, p.y * dpr);
    let mut b = lyon::path::Path::builder();
    let mut open = false;
    for seg in path.segments() {
        match seg {
            P::MoveTo(p) => {
                if open {
                    b.end(true)
                }
                b.begin(xy(p));
                open = true;
            }
            P::LineTo(p) if open => {
                b.line_to(xy(p));
            }
            P::QuadTo(a, z) if open => {
                b.quadratic_bezier_to(xy(a), xy(z));
            }
            P::CubicTo(a, c, z) if open => {
                b.cubic_bezier_to(xy(a), xy(c), xy(z));
            }
            P::Close if open => {
                b.end(true);
                open = false
            }
            _ => return fail("invalid path segment order"),
        }
    }
    if open {
        b.end(true)
    }
    let mut buffers = lyon::VertexBuffers::<[f32; 3], u32>::new();
    let options = lyon::FillOptions::default()
        .with_tolerance(0.12)
        .with_fill_rule(if even {
            lyon::FillRule::EvenOdd
        } else {
            lyon::FillRule::NonZero
        });
    lyon::FillTessellator::new()
        .tessellate_path(
            &b.build(),
            &options,
            &mut lyon::BuffersBuilder::new(&mut buffers, |p: lyon::FillVertex<'_>| {
                [p.position().x, -p.position().y, 0.]
            }),
        )
        .map_err(|e| format!("path tessellation: {e:?}"))?;
    if buffers.indices.is_empty() {
        return Ok(None);
    }
    Ok(Some(Geometry::Mesh {
        positions: buffers.vertices,
        indices: buffers.indices,
        normals: vec![],
        uv: vec![],
        colors: vec![],
    }))
}
enum Command {
    Native(Geometry, [f32; 4]),
    Image([f32; 4], String),
    Cpu,
    Skip,
}
fn command(item: &Item, dpr: f32) -> Result<Command> {
    let (path, even, col) = match item {
        Item::Box(b)
            if b.layers.is_empty()
                && b.shadows.is_empty()
                && b.border.is_none()
                && b.outline.is_none() =>
        {
            let Some(Fill::Color(c)) = &b.fill else {
                return Ok(Command::Cpu);
            };
            let Some(p) = Rounded::new(b.rect, &b.radius)?.path() else {
                return Ok(Command::Skip);
            };
            (p, false, c)
        }
        Item::Path(p) if p.stroke.is_none() => {
            let Some(Fill::Color(c)) = &p.fill else {
                return Ok(Command::Cpu);
            };
            (parse_path(&p.d)?, p.evenodd, c)
        }
        Item::Image(im)
            if matches!(im.fit, Fit::Fill)
                && matches!(im.radius, Radius::All(0.))
                && !im.pixelated =>
        {
            valid_rect(im.rect)?;
            if im.rect[2] == 0. || im.rect[3] == 0. {
                return Ok(Command::Skip);
            }
            return Ok(Command::Image(im.rect.map(|v| v * dpr), im.image.clone()));
        }
        _ => return Ok(Command::Cpu),
    };
    let color = rgba(col)?;
    Ok(match tessellate(path, even, dpr)? {
        Some(g) => Command::Native(g, color),
        None => Command::Skip,
    })
}
impl Prepared {
    fn layer(&mut self, g: &Geometry, world: Mat4, color: [f32; 4], tex: usize) -> Result<()> {
        let params = Params {
            vp: Mat4::orthographic_rh(0., self.w as f32, -(self.h as f32), 0., -1., 1.)
                .to_cols_array_2d(),
            sun: [0., 0., 1., 1.],
            eye: [0., 0., 1., 0.],
            material: [0.; 4],
        };
        let n = Node {
            unlit: true,
            double_sided: true,
            color,
            ..Default::default()
        };
        let draw = self.make_draw(&n, g, world, params, tex)?;
        self.draws.push(draw);
        Ok(())
    }
    fn quad(&mut self, [x, y, w, h]: [f32; 4], tex: usize) -> Result<()> {
        let transform = Mat4::from_translation(Vec3::new(x + w / 2., -y - h / 2., 0.))
            * Mat4::from_scale(Vec3::new(w, h, 1.));
        self.layer(&Geometry::Plane, transform, [1.; 4], tex)
    }
    fn overlay(&mut self, p: &crate::Pixmap) -> Result<()> {
        let (w, h) = (p.width(), p.height());
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
        for (y, line) in p.pixels().chunks_exact(w as usize).enumerate() {
            if let Some(x) = line.iter().position(|c| c.alpha() != 0) {
                x0 = x0.min(x as u32);
                x1 = x1.max(line.iter().rposition(|c| c.alpha() != 0).unwrap() as u32 + 1);
                y0 = y0.min(y as u32);
                y1 = y as u32 + 1;
            }
        }
        if x0 >= x1 {
            return Ok(());
        }
        let rect = tiny_skia::IntRect::from_xywh(x0 as i32, y0 as i32, x1 - x0, y1 - y0)
            .ok_or("invalid overlay")?;
        let crop = p.clone_rect(rect).ok_or("invalid crop")?;
        let tex = self.add_texture(Frame::from_pixmap(&crop, self.encoded))?;
        self.nearest[tex] = true;
        self.quad(
            [x0 as f32, y0 as f32, (x1 - x0) as f32, (y1 - y0) as f32],
            tex,
        )
    }
}
impl Scene {
    pub fn prepare_layers(
        &self,
        r: &Resources,
        dpr: f32,
        borders: BorderPattern,
    ) -> Result<Prepared> {
        if !(0.125..=8.).contains(&dpr) || self.items.len() > 25000 {
            return fail("invalid scale or too many commands");
        }
        let mut p = Prepared::new(
            (self.width as f32 * dpr).ceil() as u32,
            (self.height as f32 * dpr).ceil() as u32,
            premul(rgba(&self.background)?),
        )?;
        p.encoded = !self
            .items
            .iter()
            .any(|it| matches!(it,Item::Image(i) if r.hdr.contains_key(&i.image)));
        if p.encoded {
            let c = crate::color(&self.background)?;
            p.clear = premul([c.red(), c.green(), c.blue(), c.alpha()]);
        }
        let boundary = self
            .items
            .iter()
            .rposition(
                |it| matches!(it,Item::Group(g) if g.blend!="normal"||!g.backdrop.is_empty()),
            )
            .map(|i| i + 1)
            .unwrap_or(0);
        if boundary > 0 {
            let prefix = Scene {
                width: self.width,
                height: self.height,
                background: self.background.clone(),
                items: self.items[..boundary].to_vec(),
            };
            p.clear = Vec4::ZERO;
            p.overlay(&prefix.render_with_borders(r, dpr, borders)?)?;
        }
        let mut cache = std::collections::HashMap::new();
        let mut pending = vec![];
        let flush = |p: &mut Prepared, items: &mut Vec<Item>| -> Result<()> {
            if items.is_empty() {
                return Ok(());
            }
            let batch = Scene {
                width: self.width,
                height: self.height,
                background: "transparent".into(),
                items: std::mem::take(items),
            };
            p.overlay(&batch.render_with_borders(r, dpr, borders)?)
        };
        for item in &self.items[boundary..] {
            let cmd = command(item, dpr)?;
            match cmd {
                Command::Cpu => pending.push(item.clone()),
                Command::Skip => (),
                Command::Native(g, color) => {
                    flush(&mut p, &mut pending)?;
                    let [r, gc, b, a] = color;
                    let c = if p.encoded {
                        [hdr::srgb(r), hdr::srgb(gc), hdr::srgb(b), a]
                    } else {
                        color
                    };
                    p.layer(&g, Mat4::IDENTITY, c, 0)?
                }
                Command::Image(rect, key) => {
                    flush(&mut p, &mut pending)?;
                    let id = if let Some(&id) = cache.get(&key) {
                        id
                    } else {
                        let id = if let Some(f) = r.hdr.get(&key) {
                            p.add_texture(f.clone())?
                        } else {
                            p.add_texture(Frame::from_pixmap(r.image(&key)?, p.encoded))?
                        };
                        cache.insert(key, id);
                        id
                    };
                    p.quad(rect, id)?
                }
            }
        }
        flush(&mut p, &mut pending)?;
        Ok(p)
    }
}
