use browser_paint::*;
use serde_json::{Value, json};
fn scene(items: Value) -> Scene {
    serde_json::from_value(json!({"width":32,"height":24,"items":items})).unwrap()
}
fn draw(items: Value) -> Pixmap {
    scene(items).render(&Resources::default(), 1.).unwrap()
}
fn red(x: i32, y: i32, w: i32, h: i32) -> Value {
    json!({"type":"box","rect":[x,y,w,h],"fill":"red"})
}
#[test]
fn blur_draws_from_outside_the_view() {
    let p = draw(
        json!([{"type":"group","items":[red(-20,0,20,24)],"filters":[{"kind":"blur","value":3}]}]),
    );
    assert!((70..=128).contains(&p.pixel(0, 12).unwrap().alpha()));
    assert_eq!(p.pixel(16, 12).unwrap().alpha(), 0)
}
#[test]
fn blurred_oversized_fill_has_no_faint_edge() {
    let p = draw(
        json!([{"type":"group","items":[red(-60,-60,160,160)],"filters":[{"kind":"blur","value":6}]}]),
    );
    assert!(p.pixels().iter().all(|px| px.alpha() == 255))
}
#[test]
fn drop_shadow_source_beyond_all_edges() {
    for (x, y) in [(-48, 0), (48, 0), (0, -40), (0, 40)] {
        let p = draw(
            json!([{"type":"group","items":[red(x,y,32,24)],"filters":[{"kind":"drop-shadow","value":{"offset":[-x,-y],"blur":1,"color":"blue"}}]}]),
        );
        let c = p.pixel(16, 12).unwrap();
        assert_eq!([c.red(), c.blue(), c.alpha()], [0, 255, 255]);
    }
}
#[test]
fn clipping_happens_after_the_filter_chain() {
    let p = draw(
        json!([{"type":"group","items":[red(-50,2,32,20)],"filters":[{"kind":"blur","value":2},{"kind":"drop-shadow","value":{"offset":[50,0],"blur":1,"color":"blue"}}],"clip":{"rect":[0,0,16,24]}}]),
    );
    assert!(p.pixel(12, 12).unwrap().alpha() > 245);
    assert_eq!(p.pixel(17, 12).unwrap().alpha(), 0);
}
#[test]
fn shadows_respect_parent_scale() {
    let p = draw(
        json!([{"type":"group","transform":[2,0,0,2,0,0],"items":[red(-20,0,16,12)],"filters":[{"kind":"drop-shadow","value":{"offset":[20,0],"blur":0,"color":"blue"}}]}]),
    );
    assert_eq!(p.pixel(31, 22).unwrap().blue(), 255);
}
#[test]
fn expansion_is_bounded() {
    let s = scene(
        json!([{"type":"group","items":[],"filters":[{"kind":"drop-shadow","value":{"offset":[100000,0],"blur":1,"color":"blue"}}]}]),
    );
    assert!(s.render(&Resources::default(), 1.).is_err());
}
#[test]
fn backdrop_blurs_only_the_clipped_area() {
    let p = draw(
        json!([red(0,0,16,24),{"type":"group","items":[],"clip":{"rect":[4,4,24,16]},"backdrop":[{"kind":"blur","value":2}]}]),
    );
    assert_eq!(p.pixel(16, 1).unwrap().alpha(), 0);
    let a = p.pixel(16, 12).unwrap().alpha();
    assert!(a > 0 && a < 255);
}
#[test]
fn doubled_border_uses_device_thirds() {
    let scene = scene(
        json!([{"type":"box","rect":[0,0,32,24],"border":{"width":4,"color":"blue","style":"double"}}]),
    );
    let p = scene.render(&Resources::default(), 2.).unwrap();
    let actual: Vec<_> = (0..8).map(|y| p.pixel(24, y).unwrap().alpha()).collect();
    assert_eq!(actual, vec![255, 255, 255, 0, 0, 255, 255, 255]);
}
#[test]
fn alternate_spacing_is_opt_in() {
    let s = scene(
        json!([{"type":"box","rect":[0,0,32,24],"border":{"width":4,"color":"blue","style":"dotted"}}]),
    );
    let r = Resources::default();
    let normal = s.render(&r, 1.).unwrap();
    assert_eq!(
        s.render_with_borders(&r, 1., BorderPattern::Compact)
            .unwrap(),
        normal
    );
    assert_ne!(
        normal,
        s.render_with_borders(&r, 1., BorderPattern::Square)
            .unwrap()
    );
    assert!("wrong".parse::<BorderPattern>().is_err());
}
#[test]
fn fractional_image_crop_keeps_bounds() {
    let mut r = Resources::default();
    r.add_rgba("i", 3, 2, &[255; 24]).unwrap();
    let s = scene(
        json!([{"type":"image","image":"i","rect":[-2,4,20,16],"fit":"cover","position":[0.25,0.5]}]),
    );
    let p = s.render(&r, 1.25).unwrap();
    assert_eq!(p.pixel(0, 12).unwrap().alpha(), 255);
    assert_eq!(p.pixel(24, 12).unwrap().alpha(), 0);
}
