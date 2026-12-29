use crate::*;
use rustybuzz::{
    Direction, Face, UnicodeBuffer,
    ttf_parser::{GlyphId, OutlineBuilder},
};
use unicode_bidi::{BidiInfo, Level};
use unicode_script::{Script, UnicodeScript};

struct Outline(PathBuilder);
impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y)
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y)
    }
    fn quad_to(&mut self, x: f32, y: f32, a: f32, b: f32) {
        self.0.quad_to(x, y, a, b)
    }
    fn curve_to(&mut self, x: f32, y: f32, a: f32, b: f32, c: f32, d: f32) {
        self.0.cubic_to(x, y, a, b, c, d)
    }
    fn close(&mut self) {
        self.0.close()
    }
}
impl Resources {
    fn face(&self, key: &str) -> Result<Face<'_>> {
        let data: &[u8] = if let Some(f) = self.fonts.get(key) {
            f.as_slice()
        } else {
            match key {
                "sans" => include_bytes!("../fonts/LiberationSans-Regular.ttf"),
                "sans-bold" => include_bytes!("../fonts/LiberationSans-Bold.ttf"),
                "sans-italic" => include_bytes!("../fonts/LiberationSans-Italic.ttf"),
                "sans-bold-italic" => include_bytes!("../fonts/LiberationSans-BoldItalic.ttf"),
                "serif" => include_bytes!("../fonts/LiberationSerif-Regular.ttf"),
                "serif-bold" => include_bytes!("../fonts/LiberationSerif-Bold.ttf"),
                "serif-italic" => include_bytes!("../fonts/LiberationSerif-Italic.ttf"),
                "serif-bold-italic" => include_bytes!("../fonts/LiberationSerif-BoldItalic.ttf"),
                "mono" => include_bytes!("../fonts/LiberationMono-Regular.ttf"),
                "mono-bold" => include_bytes!("../fonts/LiberationMono-Bold.ttf"),
                "mono-italic" => include_bytes!("../fonts/LiberationMono-Italic.ttf"),
                "mono-bold-italic" => include_bytes!("../fonts/LiberationMono-BoldItalic.ttf"),
                "arabic" => include_bytes!("../fonts/NotoSansArabic-Regular.ttf"),
                "bengali" => include_bytes!("../fonts/NotoSansBengali-Regular.ttf"),
                "devanagari" => include_bytes!("../fonts/NotoSansDevanagari-Regular.ttf"),
                "thai" => include_bytes!("../fonts/NotoSansThai-Regular.ttf"),
                "hebrew" => include_bytes!("../fonts/NotoSansHebrew-Regular.ttf"),
                _ => return Err(format!("unknown font {key:?}")),
            }
        };
        Face::from_slice(data, 0).ok_or("invalid font".into())
    }
}
fn size_ok(s: f32) -> Result<()> {
    if !(0.01..=4096.).contains(&s) {
        return fail("invalid font size");
    }
    Ok(())
}
fn draw_run(p: &mut Pixmap, t: Transform, r: &Resources, g: &Glyphs) -> Result<()> {
    size_ok(g.size)?;
    let font = r.face(&g.font)?;
    let factor = g.size / font.units_per_em() as f32;
    let paint = solid(color(&g.color)?);
    let mut paths = HashMap::new();
    for &(id, x, y) in &g.glyphs {
        check(&[x, y])?;
        if id >= font.number_of_glyphs() {
            return fail("glyph index out of range");
        }
        let path = paths.entry(id).or_insert_with(|| {
            let mut b = Outline(PathBuilder::new());
            font.outline_glyph(GlyphId(id), &mut b)?;
            b.0.finish()
        });
        if let Some(path) = path {
            p.fill_path(
                path,
                &paint,
                rule(false),
                t.pre_translate(x, y).pre_scale(factor, -factor),
                None,
            )
        }
    }
    Ok(())
}
/// Reorder runs and choose fallback faces before shaping.
fn shape(s: &Text, resources: &Resources) -> Result<(Vec<Glyphs>, f32)> {
    size_ok(s.size)?;
    check(&[s.spacing, s.word_spacing, s.at[0], s.at[1]])?;
    if s.text.len() > 131072 || s.text.contains(['\r', '\n', '\t']) {
        return fail("text expects one resolved line without tabs");
    }
    let base = resources.face(&s.font)?;
    let bidi = BidiInfo::new(
        &s.text,
        s.rtl.map(|r| if r { Level::rtl() } else { Level::ltr() }),
    );
    let mut x = 0.;
    let mut result = Vec::new();
    for para in &bidi.paragraphs {
        let (levels, runs) = bidi.visual_runs(para, para.range.clone());
        for range in runs {
            let rtl = levels[range.start].is_rtl();
            let line = &s.text[range];
            let mut chunks: Vec<(usize, &str)> = Vec::new();
            for (i, ch) in line.char_indices() {
                let key = if matches!(ch.script(), Script::Inherited)
                    || matches!(ch, '\u{200c}' | '\u{200d}')
                {
                    chunks.last().map(|s| s.1).unwrap_or(&s.font)
                } else if base.glyph_index(ch).is_some() {
                    s.font.as_str()
                } else {
                    match ch.script() {
                        Script::Arabic => "arabic",
                        Script::Hebrew => "hebrew",
                        Script::Bengali => "bengali",
                        Script::Devanagari => "devanagari",
                        Script::Thai => "thai",
                        _ => s.font.as_str(),
                    }
                };
                if chunks.last().is_none_or(|prev| prev.1 != key) {
                    chunks.push((i, key))
                }
            }
            chunks.push((line.len(), ""));
            let mut slices: Vec<_> = chunks.windows(2).collect();
            if rtl {
                slices.reverse()
            }
            for pair in slices {
                let (start, key) = pair[0];
                let text = &line[start..pair[1].0];
                let face = resources.face(key)?;
                let mut buf = UnicodeBuffer::new();
                buf.push_str(text);
                buf.set_direction(if rtl {
                    Direction::RightToLeft
                } else {
                    Direction::LeftToRight
                });
                buf.guess_segment_properties();
                let shaped = rustybuzz::shape(&face, &[], buf);
                let k = s.size / face.units_per_em() as f32;
                let mut glyphs = Vec::with_capacity(shaped.len());
                let infos = shaped.glyph_infos();
                for (index, (info, pos)) in infos.iter().zip(shaped.glyph_positions()).enumerate() {
                    glyphs.push((
                        info.glyph_id as u16,
                        x + pos.x_offset as f32 * k,
                        -(pos.y_offset as f32) * k,
                    ));
                    x += pos.x_advance as f32 * k;
                    if infos
                        .get(index + 1)
                        .is_none_or(|n| n.cluster != info.cluster)
                    {
                        x += s.spacing;
                        if text.as_bytes().get(info.cluster as usize) == Some(&b' ') {
                            x += s.word_spacing
                        }
                    }
                }
                result.push(Glyphs {
                    font: key.into(),
                    size: s.size,
                    color: s.color.clone(),
                    glyphs,
                });
                if result.len() > 4096 {
                    return fail("too many text runs");
                }
            }
        }
    }
    Ok((result, x))
}
impl Resources {
    pub fn measure(&self, line: &Text) -> Result<f32> {
        shape(line, self).map(|(_, w)| w)
    }
}
impl Renderer<'_> {
    pub(crate) fn glyphs(&mut self, p: &mut Pixmap, g: &Glyphs, t: Transform) -> Result<()> {
        self.glyphs += g.glyphs.len();
        if self.glyphs > 250_000 {
            return fail("glyph budget exceeded");
        }
        draw_run(p, t, self.resources, g)
    }
    pub(crate) fn text(&mut self, p: &mut Pixmap, s: &Text, t: Transform) -> Result<()> {
        let (runs, width) = shape(s, self.resources)?;
        let x = s.at[0]
            - match s.align.as_str() {
                "right" => width,
                "left" => 0.,
                "center" => width / 2.,
                _ => return fail("invalid text alignment"),
            };
        let t = t.pre_translate(x, s.at[1]);
        for run in &runs {
            self.glyphs(p, run, t)?
        }
        for name in &s.decoration {
            let dy = match name.as_str() {
                "underline" => 0.11,
                "line-through" => -0.28,
                "overline" => -0.81,
                _ => return fail("invalid decoration"),
            };
            if let Some(r) =
                tiny_skia::Rect::from_xywh(0., dy * s.size, width, (s.size / 16.).max(1.))
            {
                p.fill_rect(r, &solid(color(&s.color)?), t, None)
            }
        }
        Ok(())
    }
}
