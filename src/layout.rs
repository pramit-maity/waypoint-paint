//! Component 6 v2 snapshot adapter. Paint entries are in back-to-front order.
use super::*;
use serde::Deserialize;
#[derive(Deserialize)]
struct Snapshot {
    view: View,
    boxes: Vec<LayoutBox>,
}
#[derive(Deserialize)]
struct View {
    width: u32,
    height: u32,
}
#[derive(Deserialize)]
struct Bounds {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}
impl Bounds {
    fn rect(&self) -> Rect {
        [self.x, self.y, self.width, self.height]
    }
}
#[derive(Deserialize)]
struct Edges {
    top: f32,
    right: f32,
    bottom: f32,
    left: f32,
}
#[derive(Deserialize)]
struct LayoutBox {
    key: u64,
    id: Option<String>,
    border_box: Bounds,
    content_box: Bounds,
    border: Edges,
    visibility: String,
    transform: Matrix,
    writing_mode: String,
    direction: String,
    lines: Vec<Line>,
}
#[derive(Deserialize)]
struct Line {
    text: String,
    bounds: Bounds,
    baseline: f32,
    runs: Vec<Run>,
}
#[derive(Deserialize)]
struct Run {
    font_size: f32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    #[serde(default = "model::clear")]
    background: String,
    entries: Vec<Entry>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: Option<String>,
    key: Option<u64>,
    fill: Option<Fill>,
    border_color: Option<Colors>,
    text_color: Option<String>,
    font: Option<String>,
    #[serde(default)]
    radius: Radius,
    #[serde(default)]
    shadows: Vec<Shadow>,
    image: Option<String>,
    #[serde(default)]
    fit: Fit,
    #[serde(default = "model::one")]
    opacity: f32,
    #[serde(default)]
    clip_content: bool,
}
pub fn from_snapshot(snapshot: &[u8], plan: &[u8]) -> Result<Scene> {
    if snapshot.len() > 32 * 1024 * 1024 || plan.len() > 8 * 1024 * 1024 {
        return fail("layout input too large");
    }
    let snap: Snapshot = serde_json::from_slice(snapshot).map_err(|e| e.to_string())?;
    let plan: Plan = serde_json::from_slice(plan).map_err(|e| e.to_string())?;
    if plan.entries.len() > 10000 {
        return fail("too many plan entries");
    }
    let mut ids = HashMap::new();
    let mut keys = HashMap::new();
    for b in &snap.boxes {
        if keys.insert(b.key, b).is_some() {
            return fail("duplicate layout key");
        }
        if let Some(id) = &b.id {
            ids.entry(id).and_modify(|v| *v = None).or_insert(Some(b));
        }
    }
    let mut items = Vec::new();
    let mut line_bytes = 0usize;
    let mut count = 0usize;
    for e in plan.entries {
        let b = match (&e.id, e.key) {
            (Some(id), None) => ids
                .get(id)
                .copied()
                .flatten()
                .ok_or_else(|| format!("unknown or ambiguous layout id {id:?}"))?,
            (None, Some(key)) => *keys
                .get(&key)
                .ok_or_else(|| format!("missing layout key {key}"))?,
            _ => return fail("specify exactly one id or key per plan entry"),
        };
        if b.visibility != "visible" {
            continue;
        }
        let border = e.border_color.map(|color| Border {
            width: Widths::Sides([b.border.top, b.border.right, b.border.bottom, b.border.left]),
            color,
            style: Style::Solid,
        });
        let rect = b.border_box.rect();
        let mut group = Group::new(vec![Item::Box(BoxStyle {
            rect,
            radius: e.radius.clone(),
            fill: e.fill,
            border,
            shadows: e.shadows,
            ..Default::default()
        })]);
        group.transform = b.transform;
        group.opacity = e.opacity;
        let mut inner = Vec::new();
        if let Some(image) = e.image {
            inner.push(Item::Image(Image {
                rect: b.content_box.rect(),
                radius: Radius::default(),
                fit: e.fit,
                image,
                position: [0.5; 2],
                pixelated: false,
            }));
        }
        if let Some(color) = e.text_color {
            if b.writing_mode != "horizontal-tb" {
                return fail("vertical text needs supplied glyph positions");
            }
            for line in &b.lines {
                let Some(run) = line.runs.first() else {
                    continue;
                };
                if line.runs.iter().any(|r| r.font_size != run.font_size) {
                    return fail("multiple font sizes in one line require explicit glyph runs");
                }
                line_bytes += line.text.len();
                count += 1;
                if line_bytes > 8 * 1024 * 1024 || count > 25000 {
                    return fail("too many imported lines");
                }
                inner.push(Item::Text(Text {
                    text: line.text.trim_end_matches(['\n', '\r']).to_owned(),
                    at: [line.bounds.x, line.baseline],
                    size: run.font_size,
                    color: color.clone(),
                    font: e.font.clone().unwrap_or_else(|| "sans".into()),
                    rtl: Some(b.direction == "rtl"),
                    align: "left".into(),
                    spacing: 0.,
                    word_spacing: 0.,
                    decoration: vec![],
                }))
            }
        }
        if e.clip_content {
            let mut content = Group::new(inner);
            content.clip = Some(Clip::Box {
                rect,
                radius: e.radius,
            });
            group.items.push(Item::Group(content));
        } else {
            group.items.extend(inner)
        }
        items.push(Item::Group(group));
    }
    Ok(Scene {
        width: snap.view.width,
        height: snap.view.height,
        background: plan.background,
        items,
    })
}
