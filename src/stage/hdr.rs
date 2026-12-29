use super::*;
use half::f16;
use png::{BitDepth, ColorType};
const WHITE: f32 = 203.;
const M1: f64 = 2610. / 16384.;
const M2: f64 = 2523. / 32.;
const C1: f64 = 3424. / 4096.;
const C2: f64 = 2413. / 128.;
const C3: f64 = 2392. / 128.;
/// Absolute luminance in cd/m² to normalized full-range ST 2084 code.
pub fn pq_encode(nits: f32) -> f32 {
    let p = (nits.clamp(0., 10000.) as f64 / 10000.).powf(M1);
    ((C1 + C2 * p) / (1. + C3 * p)).powf(M2) as f32
}
pub fn pq_decode(code: f32) -> f32 {
    let p = (code.clamp(0., 1.) as f64).powf(1. / M2);
    (10000. * ((p - C1).max(0.) / (C2 - C3 * p)).powf(1. / M1)) as f32
}
fn bt2020(v: Vec3) -> Vec3 {
    Vec3::new(
        v.dot(Vec3::new(0.627404, 0.329283, 0.043313)),
        v.dot(Vec3::new(0.069097, 0.91954, 0.011363)),
        v.dot(Vec3::new(0.016392, 0.088013, 0.895595)),
    )
}
fn from2020(v: Vec3) -> Vec3 {
    Vec3::new(
        v.dot(Vec3::new(1.660491, -0.587641, -0.07285)),
        v.dot(Vec3::new(-0.12455, 1.1329, -0.00835)),
        v.dot(Vec3::new(-0.018151, -0.100579, 1.11873)),
    )
}
pub(super) fn linear(x: f32) -> f32 {
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}
pub(super) fn srgb(x: f32) -> f32 {
    if x <= 0.0031308 {
        x * 12.92
    } else {
        1.055 * x.powf(1. / 2.4) - 0.055
    }
}
fn straight(v: Vec4) -> Vec3 {
    if v.w > 0. {
        v.truncate() / v.w
    } else {
        Vec3::ZERO
    }
}
/// Linear extended sRGB, premultiplied alpha. 1.0 is 203 cd/m² diffuse white.
#[derive(Clone, Debug)]
pub struct Frame {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) pixels: Vec<Vec4>,
}
impl Frame {
    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn height(&self) -> u32 {
        self.height
    }
    pub fn pixels(&self) -> &[Vec4] {
        &self.pixels
    }
    pub fn pixel(&self, x: u32, y: u32) -> Option<Vec4> {
        (x < self.width && y < self.height).then(|| self.pixels[(x + y * self.width) as usize])
    }
    /// Straight, transfer-encoded Display P3 samples in 0..1. Keep negative
    /// linear sRGB coordinates that are necessary for wide-gamut primaries.
    pub fn from_display_p3(width: u32, height: u32, rgba: &[[f32; 4]]) -> Result<Self> {
        if dimensions(width, height)? != rgba.len()
            || rgba.iter().flatten().any(|x| !(0.0..=1.).contains(x))
        {
            return fail("invalid Display P3 image");
        }
        let pixels = rgba
            .iter()
            .map(|&[r, g, b, a]| {
                let v = Vec3::from([r, g, b].map(linear));
                let rgb = Vec3::new(
                    v.dot(Vec3::new(1.22494, -0.22494, 0.)),
                    v.dot(Vec3::new(-0.042057, 1.042057, 0.)),
                    v.dot(Vec3::new(-0.019638, -0.078636, 1.098274)),
                );
                (rgb * a).extend(a)
            })
            .collect();
        Self::from_linear(width, height, pixels)
    }
    pub fn from_linear(width: u32, height: u32, pixels: Vec<Vec4>) -> Result<Self> {
        if dimensions(width, height)? != pixels.len()
            || pixels.iter().any(|p| {
                !p.is_finite()
                    || !(0.0..=1.).contains(&p.w)
                    || p.truncate().abs().max_element() > 256. * p.w
            })
        {
            return fail("invalid linear premultiplied image");
        }
        Ok(Self {
            width,
            height,
            pixels,
        })
    }
    pub(super) fn pixmap(p: &crate::Pixmap) -> Self {
        Self::from_pixmap(p, false)
    }
    pub(super) fn from_pixmap(p: &crate::Pixmap, encoded: bool) -> Self {
        let pixels = p
            .pixels()
            .iter()
            .map(|px| {
                if encoded {
                    return Vec4::new(
                        px.red() as f32,
                        px.green() as f32,
                        px.blue() as f32,
                        px.alpha() as f32,
                    ) / 255.;
                }
                let c = px.demultiply();
                let decode = |b: u8| linear(b as f32 / 255.);
                premul([
                    decode(c.red()),
                    decode(c.green()),
                    decode(c.blue()),
                    c.alpha() as f32 / 255.,
                ])
            })
            .collect();
        Self {
            width: p.width(),
            height: p.height(),
            pixels,
        }
    }
    pub fn downsample(self, ss: u32) -> Result<Self> {
        if !(1..=3).contains(&ss)
            || !self.width.is_multiple_of(ss)
            || !self.height.is_multiple_of(ss)
        {
            return fail("invalid downsample factor");
        }
        Ok(self.resolve(ss))
    }
    pub(super) fn resolve(self, ss: u32) -> Self {
        if ss == 1 {
            return self;
        }
        let width = self.width / ss;
        let height = self.height / ss;
        let mut pixels = vec![Vec4::ZERO; (width * height) as usize];
        for (i, v) in self.pixels.iter().enumerate() {
            let i = i as u32;
            pixels[((i / self.width / ss) * width + i % self.width / ss) as usize] +=
                *v / (ss * ss) as f32
        }
        Self {
            width,
            height,
            pixels,
        }
    }
    /// Half-float RGBA scRGB, 80 cd/m² per RGB unit. Alpha remains premultiplied.
    pub fn scrgb16(&self) -> Vec<[u16; 4]> {
        self.pixels
            .iter()
            .map(|p| {
                (*p * Vec4::new(WHITE / 80., WHITE / 80., WHITE / 80., 1.))
                    .to_array()
                    .map(|x| f16::from_f32(x.clamp(-65504., 65504.)).to_bits())
            })
            .collect()
    }
    /// SDR PNG with optional highlight shoulder starting at 0.75.
    pub fn sdr_png(&self, exposure_ev: f32, shoulder: bool) -> Result<Vec<u8>> {
        if !(-16.0..=16.).contains(&exposure_ev) {
            return fail("exposure must be between -16 and 16 EV");
        }
        let gain = exposure_ev.exp2();
        let mut bytes = Vec::with_capacity(self.pixels.len() * 4);
        for &p in &self.pixels {
            let mut rgb = straight(p).max(Vec3::ZERO) * gain;
            let peak = rgb.max_element();
            if shoulder && peak > 0.75 {
                rgb *= (1. - 0.25 / (1. + 4. * (peak - 0.75))) / peak
            }
            bytes.extend(rgb.to_array().map(|v| (srgb(v) * 255.).round() as u8));
            bytes.push((p.w * 255.).round() as u8)
        }
        self.encode(&bytes, false)
    }
    /// Encode straight 16-bit BT.2020 PQ, full range, keeping alpha linear.
    pub fn hdr_png(&self) -> Result<Vec<u8>> {
        let mut bytes = Vec::with_capacity(self.pixels.len() * 8);
        for &p in &self.pixels {
            let c = (bt2020(straight(p)) * WHITE).to_array().map(pq_encode);
            for x in [c[0], c[1], c[2], p.w] {
                bytes.extend(((x * 65535.).round() as u16).to_be_bytes())
            }
        }
        self.encode(&bytes, true)
    }
    fn encode(&self, data: &[u8], hdr: bool) -> Result<Vec<u8>> {
        let mut b = vec![];
        {
            let mut e = png::Encoder::new(&mut b, self.width, self.height);
            e.set_color(ColorType::Rgba);
            if hdr {
                e.set_depth(BitDepth::Sixteen)
            } else {
                e.set_source_srgb(png::SrgbRenderingIntent::RelativeColorimetric)
            }
            let mut w = e.write_header().map_err(|e| e.to_string())?;
            if hdr {
                w.write_chunk(png::chunk::ChunkType(*b"cICP"), &[9, 16, 0, 1])
                    .map_err(|e| e.to_string())?
            }
            w.write_image_data(data).map_err(|e| e.to_string())?;
            w.finish().map_err(|e| e.to_string())?;
        }
        Ok(b)
    }
    /// Scene-linear, premultiplied 32-bit floating point OpenEXR.
    pub fn exr(&self) -> Result<Vec<u8>> {
        use exr::prelude::*;
        let channels = SpecificChannels::rgba(|Vec2(x, y): exr::prelude::Vec2<usize>| {
            let [r, g, b, a] = self.pixels[y * self.width as usize + x].to_array();
            (r, g, b, a)
        });
        let mut out = std::io::Cursor::new(vec![]);
        Image::from_channels((self.width as usize, self.height as usize), channels)
            .write()
            .to_buffered(&mut out)
            .map_err(|e| e.to_string())?;
        Ok(out.into_inner())
    }
    pub fn decode_pq(data: &[u8]) -> Result<Self> {
        if data.len() > 128 * 1024 * 1024 {
            return fail("HDR image too large");
        }
        let mut dec = png::Decoder::new(data);
        dec.set_limits(png::Limits {
            bytes: 160 * 1024 * 1024,
        });
        let mut r = dec.read_info().map_err(|e| e.to_string())?;
        let info = r.info();
        let (w, h) = (info.width, info.height);
        dimensions(w, h)?;
        let c = info
            .coding_independent_code_points
            .as_ref()
            .ok_or("missing cICP")?;
        if (
            c.color_primaries,
            c.transfer_function,
            c.matrix_coefficients,
            c.is_video_full_range_image,
        ) != (9, 16, 0, true)
            || info.bit_depth != BitDepth::Sixteen
            || !matches!(info.color_type, ColorType::Rgb | ColorType::Rgba)
            || info.animation_control.is_some()
        {
            return fail("expected still full-range BT.2020 PQ RGB(A)16 PNG");
        }
        let stride = info.color_type.samples() * 2;
        let mut buf = vec![0; r.output_buffer_size()];
        r.next_frame(&mut buf).map_err(|e| e.to_string())?;
        let pixels = buf
            .chunks_exact(stride)
            .map(|px| {
                let sample = |i: usize| u16::from_be_bytes([px[i], px[i + 1]]) as f32 / 65535.;
                let a = if stride == 8 { sample(6) } else { 1. };
                let v = Vec3::from([0, 2, 4].map(|i| pq_decode(sample(i)) / WHITE));
                (from2020(v) * a).extend(a)
            })
            .collect();
        Self::from_linear(w, h, pixels)
    }
}
impl Resources {
    pub fn add_hdr(&mut self, key: &str, frame: Frame) -> Result<()> {
        self.room(key, frame.pixels.len() * 16)?;
        self.images.remove(key);
        self.hdr.insert(key.into(), frame);
        Ok(())
    }
}
