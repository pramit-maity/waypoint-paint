//! Resolved CSS lengths in px. The host supplies one preserve-3d context.
//! A flattened subtree can be supplied as a regular 2D display list.
use super::*;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayerStack {
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub background: [f32; 4],
    pub perspective: Option<f32>,
    pub perspective_origin: Option<[f32; 2]>,
    pub layers: Vec<Layer>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Layer {
    pub rect: [f32; 4],
    pub origin: Option<[f32; 3]>,
    pub translate: [f32; 3],
    pub rotate: [f32; 3],
    pub scale: [f32; 3],
    pub matrix3d: Option<[f32; 16]>,
    pub backface_hidden: bool,
    pub panel: Option<Scene>,
    pub image: Option<String>,
    pub color: Option<[f32; 4]>,
    pub children: Vec<Layer>,
}
impl Default for Layer {
    fn default() -> Self {
        Self {
            rect: [0.; 4],
            origin: None,
            translate: [0.; 3],
            rotate: [0.; 3],
            scale: [1.; 3],
            matrix3d: None,
            backface_hidden: false,
            panel: None,
            image: None,
            color: None,
            children: vec![],
        }
    }
}
impl Layer {
    fn node(&self, depth: u32) -> Result<Node> {
        if depth > 30 {
            return fail("too many nested layers");
        }
        crate::geometry::valid_rect(self.rect)?;
        let [x, y, w, h] = self.rect;
        let origin = Vec3::from(self.origin.unwrap_or([w / 2., h / 2., 0.]));
        let [rx, ry, rz] = self.rotate.map(f32::to_radians);
        let flip = Mat4::from_scale(Vec3::new(1., -1., 1.));
        let mut css =
            Mat4::from_translation(Vec3::new(x, y, 0.) + origin + Vec3::from(self.translate))
                * Mat4::from_euler(EulerRot::XYZ, rx, ry, rz)
                * Mat4::from_scale(self.scale.into());
        if let Some(m) = self.matrix3d {
            css *= Mat4::from_cols_array(&m)
        }
        css *= Mat4::from_translation(-origin);
        let transform = flip * css * flip;
        let mut children = vec![];
        if w > 0.
            && h > 0.
            && (self.image.is_some() || self.panel.is_some() || self.color.is_some())
        {
            children.push(Node {
                geometry: Some(Geometry::Plane),
                translate: [w / 2., -h / 2., 0.],
                scale: [w, h, 1.],
                unlit: true,
                double_sided: !self.backface_hidden,
                image: self.image.clone(),
                panel: self.panel.clone(),
                color: self.color.unwrap_or([1.; 4]),
                ..Default::default()
            });
        }
        for layer in &self.children {
            children.push(layer.node(depth + 1)?)
        }
        Ok(Node {
            matrix: Some(transform.to_cols_array()),
            children,
            ..Default::default()
        })
    }
}
impl LayerStack {
    pub fn read(data: &[u8]) -> Result<Self> {
        if data.len() > 16 * 1024 * 1024 {
            return fail("layers exceed 16 MiB");
        }
        serde_json::from_slice(data).map_err(|e| e.to_string())
    }
    pub fn stage(&self) -> Result<Stage> {
        dimensions(self.width, self.height)?;
        let (w, h) = (self.width as f32, self.height as f32);
        let [ox, oy] = self.perspective_origin.unwrap_or([w / 2., h / 2.]);
        let d = self.perspective.unwrap_or(500_000.);
        if !(1.0..=500_000.).contains(&d) {
            return fail("perspective must be between 1 and 500000 px");
        }
        let eye = Vec3::new(ox, -oy, d);
        let target = Vec3::new(ox, -oy, 0.);
        let near = (d * 0.001).clamp(0.01, 1.);
        let vp = if self.perspective.is_some() {
            let mut p = Mat4::perspective_rh(2. * (h / (2. * d)).atan(), w / h, near, 1e6);
            p.z_axis.x = 1. - 2. * ox / w;
            p.z_axis.y = 2. * oy / h - 1.;
            p * Mat4::from_translation(-eye)
        } else {
            Mat4::orthographic_rh(0., w, -h, 0., -500_000., 500_000.)
        };
        Ok(Stage {
            width: self.width,
            height: self.height,
            clear: self.background,
            camera: Camera {
                eye: eye.into(),
                target: target.into(),
                near,
                far: 1e6,
                view_projection: Some(vp.to_cols_array()),
                ..Default::default()
            },
            nodes: self
                .layers
                .iter()
                .map(|n| n.node(0))
                .collect::<Result<_>>()?,
            ..Default::default()
        })
    }
}
