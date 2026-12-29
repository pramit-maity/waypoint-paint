use browser_paint::*;
use serde_json::{Value, json};
fn rect(c: &str) -> Value {
    json!({"type":"box","rect":[0,0,16,16],"fill":c})
}
fn page(items: Value) -> Scene {
    serde_json::from_value(json!({"width":16,"height":16,"items":items})).unwrap()
}
fn draw(items: Value) -> Pixmap {
    page(items).render(&Resources::default(), 1.).unwrap()
}
fn pixel(p: &Pixmap, x: u32, y: u32) -> [u8; 4] {
    let v = p.pixel(x, y).unwrap();
    [v.red(), v.green(), v.blue(), v.alpha()]
}
fn rejected(item: Value) {
    assert!(
        page(json!([item]))
            .render(&Resources::default(), 1.)
            .is_err()
    )
}
#[test]
fn rejects_unknown_command() {
    assert!(read_scene(br#"{"width":2,"height":2,"items":[{"type":"other"}]}"#).is_err())
}
#[test]
fn rejects_misspelled_property() {
    assert!(
        read_scene(
            br#"{"width":2,"height":2,"items":[{"type":"box","rect":[0,0,1,1],"fll":"red"}]}"#
        )
        .is_err()
    )
}
#[test]
fn scale_and_size_limits() {
    let mut s = page(json!([]));
    for v in [f32::NAN, 0., -1., 8.1] {
        assert!(s.render(&Resources::default(), v).is_err())
    }
    for (w, h) in [(1, 0), (0, 2), (16385, 1), (5000, 5000)] {
        s.width = w;
        s.height = h;
        assert!(s.render(&Resources::default(), 1.).is_err())
    }
}
#[test]
fn rejects_invalid_geometry() {
    rejected(json!({"type":"box","rect":[0,0,-2,1]}));
    rejected(json!({"type":"box","rect":[0,0,2,1],"radius":-1}))
}
#[test]
fn limits_depth() {
    let mut item = Item::Box(BoxStyle::default());
    for _ in 0..34 {
        item = Item::Group(Group::new(vec![item]))
    }
    let mut s = page(json!([]));
    s.items.push(item);
    assert!(s.render(&Resources::default(), 1.).is_err())
}
#[test]
fn unknown_colors() {
    rejected(rect("notacolor"))
}
#[test]
fn invalid_paths() {
    rejected(json!({"type":"path","d":"M0 1X","fill":"red"}));
    rejected(json!({"type":"path","d":"M1 1L4 4","stroke":{"color":"blue","dash":[0,0]}}))
}
#[test]
fn missing_image() {
    rejected(json!({"type":"image","image":"absent","rect":[0,0,12,12]}))
}
#[test]
fn malformed_assets() {
    let mut r = Resources::default();
    assert!(r.add_rgba("p", 1, 1, &[1, 2, 3]).is_err());
    assert!(r.add_png("p", b"bad").is_err());
    assert!(r.add_font("f", vec![0; 45]).is_err())
}
#[test]
fn bad_effects() {
    rejected(json!({"type":"group","items":[],"opacity":1.1}));
    rejected(json!({"type":"group","items":[],"filters":[{"kind":"blur","value":-1}]}));
    rejected(json!({"type":"group","items":[],"blend":"bogus"}))
}
#[test]
fn alpha_is_premultiplied() {
    assert_eq!(
        pixel(&draw(json!([rect("#ff000080")])), 0, 0),
        [128, 0, 0, 128]
    )
}
#[test]
fn opacity_is_applied_once() {
    let p = draw(json!([{"type":"group","opacity":0.5,"items":[rect("red"),rect("blue")]}]));
    assert_eq!(pixel(&p, 8, 8), [0, 0, 128, 128])
}
#[test]
fn nested_clip_and_transform() {
    let p = draw(
        json!([{"type":"group","transform":[1,0,0,1,3,2],"clip":{"rect":[0,0,8,8]},"items":[{"type":"group","transform":[2,0,0,2,1,0],"items":[rect("red")]}]}]),
    );
    for (x, y, alpha) in [
        (3, 4, 0),
        (4, 2, 255),
        (10, 9, 255),
        (11, 9, 0),
        (10, 10, 0),
    ] {
        assert_eq!(pixel(&p, x, y)[3], alpha)
    }
}
#[test]
fn collapsed_transform() {
    assert_eq!(
        pixel(
            &draw(json!([{"type":"group","transform":[0,0,0,1,0,0],"items":[rect("red")]}])),
            1,
            1
        ),
        [0; 4]
    )
}
#[test]
fn luminance_not_just_alpha() {
    for (color, alpha) in [("black", 0), ("white", 255), ("#ffffff80", 128)] {
        let p = draw(
            json!([{"type":"group","mask":[rect(color)],"luminance":true,"items":[rect("blue")]}]),
        );
        assert_eq!(pixel(&p, 1, 1)[3], alpha)
    }
}
#[test]
fn dark_blend_preserves_luminosity() {
    let p =
        draw(json!([rect("#172952"),{"type":"group","blend":"color","items":[rect("#148dc9")]}]));
    assert_eq!(pixel(&p, 2, 2), [0, 53, 80, 255])
}
#[test]
fn bright_blend_stays_in_gamut() {
    let p = draw(json!([rect("white"),{"type":"group","blend":"color","items":[rect("red")]}]));
    assert_eq!(pixel(&p, 1, 1), [255; 4])
}
#[test]
fn matrix_can_swap_red_and_blue() {
    let p = draw(
        json!([{"type":"group","items":[rect("red")],"filters":[{"kind":"color-matrix","value":[0,0,1,0,0,0,1,0,0,0,1,0,0,0,0,0,0,0,1,0]}]}]),
    );
    assert_eq!(pixel(&p, 2, 2), [0, 0, 255, 255])
}
#[test]
fn gradient_transparent_stop_keeps_hue() {
    let p = draw(
        json!([{"type":"box","rect":[0,0,16,16],"fill":{"kind":"linear","from":[0,0],"to":[16,0],"stops":[[0,"red"],[1,"transparent"]]}}]),
    );
    for x in 0..16 {
        let [r, g, b, a] = pixel(&p, x, 2);
        assert_eq!([r, g, b], [a, 0, 0]);
        assert!(a > 0)
    }
}
#[test]
fn layered_background_order() {
    let p = draw(json!([{"type":"box","rect":[0,0,16,16],"fill":"green","layers":["red","blue"]}]));
    assert_eq!(pixel(&p, 7, 7), [255, 0, 0, 255])
}
#[test]
fn border_separate_edges() {
    let p = draw(
        json!([{"type":"box","rect":[0,0,16,16],"border":{"width":[1,2,3,4],"color":["red","lime","blue","white"]}}]),
    );
    for (x, y, px) in [
        (8, 0, [255, 0, 0, 255]),
        (14, 8, [0, 255, 0, 255]),
        (8, 13, [0, 0, 255, 255]),
        (3, 8, [255; 4]),
        (4, 8, [0; 4]),
    ] {
        assert_eq!(pixel(&p, x, y), px)
    }
}
#[test]
fn prepositioned_glyphs() {
    let p = draw(
        json!([{"type":"glyphs","font":"sans","size":14,"glyphs":[[36,2,14]],"color":"black"}]),
    );
    assert!(p.pixels().iter().filter(|x| x.alpha() > 0).count() > 20)
}
#[test]
fn invalid_glyph_index() {
    rejected(
        json!({"type":"glyphs","font":"sans","size":14,"glyphs":[[65535,2,14]],"color":"black"}),
    )
}
#[test]
fn mixed_script_and_decoration() {
    let line:Text=serde_json::from_value(json!({"text":"ABC বাংলা مرحبا नमस्ते שלום ไทย","size":20,"at":[4,32],"decoration":["underline"]})).unwrap();
    let r = Resources::default();
    let w = r.measure(&line).unwrap();
    assert!(w > 120. && w < 450.);
    let s = Scene {
        width: 500,
        height: 52,
        background: "transparent".into(),
        items: vec![Item::Text(line)],
    };
    let p = s.render(&r, 1.).unwrap();
    assert!(p.pixels().iter().filter(|px| px.alpha() > 0).count() > 500)
}
#[test]
fn layout_snapshot_round_trip() {
    let scene = layout::from_snapshot(
        include_bytes!("../examples/snapshot.json"),
        include_bytes!("../examples/plan.json"),
    )
    .unwrap();
    let p = scene.render(&Resources::default(), 1.).unwrap();
    assert_eq!(
        p,
        Pixmap::decode_png(include_bytes!("../examples/handoff.png")).unwrap()
    );
    let q = read_scene(&serde_json::to_vec(&scene).unwrap())
        .unwrap()
        .render(&Resources::default(), 1.)
        .unwrap();
    assert_eq!(p, q);
}
#[test]
fn missing_layout_target() {
    assert!(
        layout::from_snapshot(
            include_bytes!("../examples/snapshot.json"),
            br#"{"entries":[{"id":"unknown"}]}"#
        )
        .is_err()
    )
}
#[test]
fn png_and_rgba_match() {
    let mut r = Resources::default();
    let image = draw(json!([rect("#ff000080")]));
    r.add_png("file", &image.encode_png().unwrap()).unwrap();
    r.add_rgba("raw", 1, 1, &[255, 0, 0, 128]).unwrap();
    for key in ["raw", "file"] {
        let s = page(json!([{"type":"image","image":key,"rect":[0,0,16,16]}]));
        assert_eq!(s.render(&r, 1.).unwrap(), image)
    }
}
#[test]
fn compare_all_cases_with_serialized_commands() {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("../examples/support/cases.json")).unwrap();
    let mut r = Resources::default();
    r.add_rgba(
        "tile",
        3,
        2,
        &[
            255, 64, 64, 255, 16, 136, 96, 255, 32, 48, 252, 255, 255, 200, 20, 255, 0, 12, 34,
            255, 200, 50, 130, 255,
        ],
    )
    .unwrap();
    assert!(cases.len() >= 83);
    for case in cases {
        let mut scene = page(case["items"].clone());
        scene.width = 144;
        scene.height = 112;
        let bytes = serde_json::to_vec(&scene).unwrap();
        let a = scene.render(&r, 1.).unwrap();
        let b = read_scene(&bytes).unwrap().render(&r, 1.).unwrap();
        assert_eq!(a, b, "{}", case["name"]);
        assert!(a.pixels().iter().any(|p| p.alpha() > 0));
        assert!(
            a.pixels()
                .iter()
                .all(|p| p.red().max(p.green()).max(p.blue()) <= p.alpha())
        );
    }
}

#[test]
fn intrinsic_image_matches_integer_tie_rule() {
    let mut r = Resources::default();
    let data = [
        255, 64, 64, 255, 16, 136, 96, 255, 32, 48, 252, 255, 255, 200, 20, 255, 0, 12, 34, 255,
        200, 50, 130, 255,
    ];
    r.add_rgba("icon", 3, 2, &data).unwrap();
    for fit in ["scale-down", "none"] {
        let s = page(
            json!([{"type":"image","rect":[0,0,16,16],"image":"icon","fit":fit,"pixelated":true}]),
        );
        let p = s.render(&r, 1.).unwrap();
        assert_eq!(pixel(&p, 6, 7), [0; 4]);
        assert_eq!(pixel(&p, 7, 7), [255, 64, 64, 255]);
        let p = s.render(&r, 1.5).unwrap();
        assert_eq!(pixel(&p, 10, 12), [255, 64, 64, 255]);
        assert_eq!(pixel(&p, 10, 13), [255, 200, 20, 255]);
    }
}
