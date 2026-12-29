//! Display list commands, expressed in local CSS pixels.
use serde::{Deserialize, Serialize};
pub type Rect = [f32; 4];
pub type Point = [f32; 2];
pub type Matrix = [f32; 6];
pub type Stops = Vec<(f32, String)>;
pub const IDENTITY: Matrix = [1., 0., 0., 1., 0., 0.];
pub(crate) fn identity() -> Matrix {
    IDENTITY
}
pub(crate) fn one() -> f32 {
    1.
}
pub(crate) fn center() -> Point {
    [0.5; 2]
}
pub(crate) fn black() -> String {
    "black".into()
}
pub(crate) fn clear() -> String {
    "transparent".into()
}
pub(crate) fn normal() -> String {
    "normal".into()
}
pub(crate) fn left() -> String {
    "left".into()
}
pub(crate) fn sixteen() -> f32 {
    16.
}
pub(crate) fn sans() -> String {
    "sans".into()
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Item {
    Box(BoxStyle),
    Path(Vector),
    Image(Image),
    Group(Group),
    Glyphs(Glyphs),
    Text(Text),
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Radius {
    All(f32),
    Corners([f32; 4]),
    Elliptic([Point; 4]),
}
impl Default for Radius {
    fn default() -> Self {
        Self::All(0.)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Widths {
    All(f32),
    Sides([f32; 4]),
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Colors {
    All(String),
    Sides([String; 4]),
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Fill {
    Color(String),
    Gradient(Gradient),
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Gradient {
    Linear {
        from: Point,
        to: Point,
        stops: Stops,
        #[serde(default)]
        repeat: bool,
    },
    Radial {
        center: Point,
        radius: Point,
        stops: Stops,
        #[serde(default)]
        repeat: bool,
    },
    Conic {
        center: Point,
        #[serde(default)]
        angle: f32,
        stops: Stops,
        #[serde(default)]
        repeat: bool,
    },
    Pattern {
        image: String,
        rect: Rect,
        #[serde(default)]
        pixelated: bool,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Style {
    #[default]
    Solid,
    Double,
    Dashed,
    Dotted,
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Fit {
    #[default]
    Fill,
    Contain,
    Cover,
    None,
    ScaleDown,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Clip {
    Box {
        rect: Rect,
        #[serde(default)]
        radius: Radius,
    },
    Path {
        d: String,
        #[serde(default)]
        evenodd: bool,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(
    rename_all = "kebab-case",
    tag = "kind",
    content = "value",
    deny_unknown_fields
)]
pub enum Filter {
    Blur(f32),
    Brightness(f32),
    Contrast(f32),
    Grayscale(f32),
    Invert(f32),
    Opacity(f32),
    Saturate(f32),
    Sepia(f32),
    HueRotate(f32),
    ColorMatrix([f32; 20]),
    DropShadow {
        offset: Point,
        blur: f32,
        color: String,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    pub width: u32,
    pub height: u32,
    #[serde(default = "clear")]
    pub background: String,
    pub items: Vec<Item>,
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct BoxStyle {
    pub rect: Rect,
    #[serde(default)]
    pub radius: Radius,
    pub fill: Option<Fill>,
    #[serde(default)]
    pub layers: Vec<Fill>,
    pub border: Option<Border>,
    #[serde(default)]
    pub shadows: Vec<Shadow>,
    pub outline: Option<Border>,
    #[serde(default)]
    pub outline_offset: f32,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Border {
    pub width: Widths,
    pub color: Colors,
    #[serde(default)]
    pub style: Style,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shadow {
    #[serde(default)]
    pub offset: Point,
    #[serde(default)]
    pub blur: f32,
    #[serde(default)]
    pub spread: f32,
    #[serde(default)]
    pub inset: bool,
    pub color: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stroke {
    pub color: String,
    #[serde(default = "one")]
    pub width: f32,
    #[serde(default)]
    pub dash: Vec<f32>,
    #[serde(default)]
    pub offset: f32,
    #[serde(default)]
    pub round: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vector {
    pub d: String,
    pub fill: Option<Fill>,
    pub stroke: Option<Stroke>,
    #[serde(default)]
    pub evenodd: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Image {
    pub image: String,
    pub rect: Rect,
    #[serde(default)]
    pub radius: Radius,
    #[serde(default)]
    pub fit: Fit,
    #[serde(default = "center")]
    pub position: Point,
    #[serde(default)]
    pub pixelated: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Text {
    pub text: String,
    pub at: Point,
    #[serde(default = "sixteen")]
    pub size: f32,
    #[serde(default = "sans")]
    pub font: String,
    #[serde(default = "black")]
    pub color: String,
    #[serde(default)]
    pub spacing: f32,
    #[serde(default)]
    pub word_spacing: f32,
    #[serde(default = "left")]
    pub align: String,
    pub rtl: Option<bool>,
    #[serde(default)]
    pub decoration: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Glyphs {
    pub font: String,
    pub size: f32,
    pub color: String,
    pub glyphs: Vec<(u16, f32, f32)>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub items: Vec<Item>,
    #[serde(default = "identity")]
    pub transform: Matrix,
    #[serde(default = "one")]
    pub opacity: f32,
    #[serde(default = "normal")]
    pub blend: String,
    pub clip: Option<Clip>,
    pub mask: Option<Vec<Item>>,
    #[serde(default)]
    pub luminance: bool,
    #[serde(default)]
    pub filters: Vec<Filter>,
    #[serde(default)]
    pub backdrop: Vec<Filter>,
}
impl Group {
    pub fn new(items: Vec<Item>) -> Self {
        Self {
            items,
            transform: IDENTITY,
            opacity: 1.,
            blend: normal(),
            clip: None,
            mask: None,
            luminance: false,
            filters: vec![],
            backdrop: vec![],
        }
    }
}
