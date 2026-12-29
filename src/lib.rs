//! Independent 2D and 3D paint engine. Scene data never initiates I/O.
#![forbid(unsafe_code)]
mod boxes;
mod brush;
mod effects;
mod geometry;
pub mod layout;
mod model;
pub mod stage;
mod text;
use geometry::*;
pub use model::*;
use std::collections::HashMap;
pub use tiny_skia::Pixmap;
use tiny_skia::{
    BlendMode as B, Color, FillRule, Mask, MaskType, Paint, Path, PathBuilder, PixmapPaint,
    Transform,
};

pub type Result<T> = std::result::Result<T, String>;
fn fail<T>(m: &str) -> Result<T> {
    Err(m.to_owned())
}
fn color(name: &str) -> Result<Color> {
    let [r, g, b, a] = name
        .parse::<csscolorparser::Color>()
        .map_err(|_| format!("invalid color {name:?}"))?
        .to_rgba8();
    Ok(Color::from_rgba8(r, g, b, a))
}
fn solid(c: Color) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(c);
    paint
}
fn dimensions(w: u32, h: u32) -> Result<usize> {
    if w == 0 || h == 0 || w > 16384 || h > 16384 || w as u64 * h as u64 > 16_777_216 {
        return fail("surface dimensions exceed limits");
    }
    Ok((w * h) as usize)
}
fn surface(w: u32, h: u32) -> Result<Pixmap> {
    dimensions(w, h)?;
    Pixmap::new(w, h).ok_or("invalid surface".into())
}
fn mask(w: u32, h: u32) -> Result<Mask> {
    Mask::new(w, h).ok_or("invalid mask".into())
}
/// Named resources owned by the host. Identifiers are never paths or URLs.
#[derive(Default)]
pub struct Resources {
    images: HashMap<String, Pixmap>,
    hdr: HashMap<String, stage::Frame>,
    fonts: HashMap<String, Vec<u8>>,
}
impl Resources {
    fn room(&self, n: &str, bytes: usize) -> Result<()> {
        if n.is_empty() || self.images.len() + self.fonts.len() + self.hdr.len() >= 512 {
            return fail("empty key or too many resources");
        }
        let total = self
            .hdr
            .values()
            .map(|p| p.pixels().len() * 16)
            .sum::<usize>()
            + self.images.values().map(|p| p.data().len()).sum::<usize>()
            + self.fonts.values().map(Vec::len).sum::<usize>();
        if total + bytes > 256 * 1024 * 1024 {
            return fail("resource budget exceeded");
        }
        Ok(())
    }
    pub fn add_png(&mut self, key: &str, source: &[u8]) -> Result<()> {
        if source.len() > 64 * 1024 * 1024 {
            return fail("PNG too large");
        }
        let reader = png::Decoder::new(source)
            .read_info()
            .map_err(|e| e.to_string())?;
        let info = reader.info();
        self.room(key, 4 * dimensions(info.width, info.height)?)?;
        let pixels = Pixmap::decode_png(source).map_err(|e| e.to_string())?;
        self.hdr.remove(key);
        self.images.insert(key.into(), pixels);
        Ok(())
    }
    /// Straight, tightly packed sRGB RGBA8. The engine premultiplies once.
    pub fn add_rgba(&mut self, key: &str, w: u32, h: u32, bytes: &[u8]) -> Result<()> {
        if dimensions(w, h)? * 4 != bytes.len() {
            return fail("incorrect RGBA length");
        }
        self.room(key, bytes.len())?;
        let mut p = surface(w, h)?;
        for (pixel, rgba) in p
            .pixels_mut()
            .iter_mut()
            .zip(bytes.as_chunks::<4>().0.iter())
        {
            *pixel =
                tiny_skia::ColorU8::from_rgba(rgba[0], rgba[1], rgba[2], rgba[3]).premultiply();
        }
        self.hdr.remove(key);
        self.images.insert(key.into(), p);
        Ok(())
    }
    pub fn add_font(&mut self, key: &str, bytes: Vec<u8>) -> Result<()> {
        if bytes.len() > 32 * 1024 * 1024 || rustybuzz::Face::from_slice(&bytes, 0).is_none() {
            return fail("invalid or oversized font");
        }
        self.room(key, bytes.len())?;
        self.fonts.insert(key.into(), bytes);
        Ok(())
    }
    fn image(&self, key: &str) -> Result<&Pixmap> {
        self.images
            .get(key)
            .ok_or_else(|| format!("missing image {key:?}"))
    }
}
pub fn read_scene(data: &[u8]) -> Result<Scene> {
    if data.len() > 8 * 1024 * 1024 {
        return fail("scene over 8 MiB");
    }
    serde_json::from_slice(data).map_err(|e| e.to_string())
}
/// User-selectable geometry for straight CSS borders. This affects the
/// drawing policy only. No reference engine is needed to render a scene.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum BorderPattern {
    #[default]
    Compact,
    Balanced,
    Square,
}
impl std::str::FromStr for BorderPattern {
    type Err = String;
    fn from_str(s: &str) -> Result<Self> {
        match s {
            "compact" => Ok(Self::Compact),
            "balanced" => Ok(Self::Balanced),
            "square" => Ok(Self::Square),
            _ => fail("expected compact, balanced or square"),
        }
    }
}
impl Scene {
    pub fn render(&self, resources: &Resources, dpr: f32) -> Result<Pixmap> {
        self.render_with_borders(resources, dpr, BorderPattern::default())
    }
    pub fn render_with_borders(
        &self,
        resources: &Resources,
        dpr: f32,
        borders: BorderPattern,
    ) -> Result<Pixmap> {
        if !(0.125..=8.).contains(&dpr) {
            return fail("scale outside 0.125 to 8");
        }
        let mut p = surface(
            (self.width as f32 * dpr).ceil() as u32,
            (self.height as f32 * dpr).ceil() as u32,
        )?;
        p.fill(color(&self.background)?);
        let mut renderer = Renderer {
            resources,
            borders,
            commands: 0,
            glyphs: 0,
            offscreen: 0,
        };
        renderer.draw(&mut p, &self.items, Transform::from_scale(dpr, dpr), 0)?;
        Ok(p)
    }
}
struct Renderer<'a> {
    resources: &'a Resources,
    borders: BorderPattern,
    commands: usize,
    glyphs: usize,
    offscreen: usize,
}
impl Renderer<'_> {
    fn draw(&mut self, p: &mut Pixmap, items: &[Item], t: Transform, depth: usize) -> Result<()> {
        if depth > 32 {
            return fail("group nesting exceeds 32");
        }
        self.commands += items.len();
        if self.commands > 25_000 {
            return fail("too many paint commands");
        }
        for it in items {
            match it {
                Item::Box(b) => self.paint_box(p, b, t)?,
                Item::Path(v) => self.vector(p, v, t)?,
                Item::Text(s) => self.text(p, s, t)?,
                Item::Glyphs(g) => self.glyphs(p, g, t)?,
                Item::Image(i) => self.image(p, i, t)?,
                Item::Group(g) => self.group(p, g, t, depth + 1)?,
            }
        }
        Ok(())
    }
    fn group(&mut self, p: &mut Pixmap, g: &Group, parent: Transform, depth: usize) -> Result<()> {
        check(&g.transform)?;
        if !(0.0..=1.).contains(&g.opacity) {
            return fail("invalid opacity");
        }
        let [a, b, c, d, x, y] = g.transform;
        let t = parent.pre_concat(Transform::from_row(a, b, c, d, x, y));
        check(&[t.sx, t.sy, t.kx, t.ky, t.tx, t.ty])?;
        if t.invert().is_none() || g.opacity == 0. {
            return Ok(());
        }
        let blend = effects::blend(&g.blend)?;
        let (w, h) = (p.width(), p.height());
        if g.opacity == 1.
            && g.blend == "normal"
            && g.mask.is_none()
            && g.clip.is_none()
            && g.filters.is_empty()
            && g.backdrop.is_empty()
        {
            return self.draw(p, &g.items, t, depth);
        }
        let [left, top, right, bottom] = effects::padding(&g.filters, t)?;
        let (lw, lh) = (w + left + right, h + top + bottom);
        let cost = dimensions(lw, lh)? + usize::from(g.mask.is_some()) * dimensions(w, h)?;
        self.offscreen += cost;
        if self.offscreen > 48 * 1024 * 1024 {
            return fail("too many simultaneous layer pixels");
        }
        let mut layer = surface(lw, lh)?;
        if !g.backdrop.is_empty() {
            if g.clip.is_none() {
                return fail("backdrop requires clip");
            }
            let mut back = p.clone();
            effects::apply(&mut back, &g.backdrop, t, true)?;
            layer.draw_pixmap(
                left as i32,
                top as i32,
                back.as_ref(),
                &Default::default(),
                Transform::identity(),
                None,
            );
        }
        self.draw(
            &mut layer,
            &g.items,
            t.post_translate(left as f32, top as f32),
            depth,
        )?;
        effects::apply(&mut layer, &g.filters, t, false)?;
        if (lw, lh) != (w, h) {
            let viewport =
                tiny_skia::IntRect::from_xywh(left as i32, top as i32, w, h).ok_or("bad crop")?;
            layer = layer.clone_rect(viewport).ok_or("bad filter bounds")?;
        }
        if let Some(c) = &g.clip {
            layer.apply_mask(&c.raster(w, h, t)?)
        }
        if let Some(items) = &g.mask {
            let mut q = surface(w, h)?;
            self.draw(&mut q, items, t, depth)?;
            let mode = if g.luminance {
                MaskType::Luminance
            } else {
                MaskType::Alpha
            };
            layer.apply_mask(&Mask::from_pixmap(q.as_ref(), mode));
        }
        if matches!(blend, B::Hue | B::Saturation | B::Color | B::Luminosity) {
            effects::nonseparable(p, &layer, g.opacity, blend)
        } else {
            p.draw_pixmap(
                0,
                0,
                layer.as_ref(),
                &PixmapPaint {
                    opacity: g.opacity,
                    blend_mode: blend,
                    ..Default::default()
                },
                Transform::identity(),
                None,
            );
        }
        self.offscreen -= cost;
        Ok(())
    }
}

/// Retain the Vello scratch surface between repaints. Use the original
/// display-list painter for the canvas and Blitz for the styled document.
#[cfg(feature = "desktop")]
pub mod desktop {
    use super::*;
    use anyrender::ImageRenderer;
    use anyrender_vello_cpu::VelloCpuImageRenderer;
    pub struct Painter(VelloCpuImageRenderer);
    impl Painter {
        pub fn new(w: u32, h: u32) -> Self {
            Self(VelloCpuImageRenderer::new(w, h))
        }
        pub fn resize(&mut self, w: u32, h: u32) {
            self.0.resize(w, h)
        }
        pub fn paint(&mut self, doc: &mut blitz_dom::BaseDocument, [w, h]: [u32; 2]) -> Vec<u8> {
            self.0.reset();
            let mut pixels = Vec::new();
            self.0.render_to_vec(
                |scene| blitz_paint::paint_scene(scene, doc, 1., w, h, 0, 0),
                &mut pixels,
            );
            pixels
        }
    }
    pub fn canvas(rgb: [u8; 4]) -> Result<[u8; 4]> {
        let sample = Scene {
            width: 1,
            height: 1,
            background: format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]),
            items: vec![],
        }
        .render(&Resources::default(), 1.)?;
        Ok(sample.data()[..4].try_into().unwrap())
    }
}
