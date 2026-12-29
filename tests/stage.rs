use browser_paint::{Resources, stage::*};
use glam::Vec4;
fn parse(s: &str) -> Prepared {
    Stage::read(s.as_bytes())
        .unwrap()
        .prepare(&Resources::default())
        .unwrap()
}
fn cpu(p: &Prepared) -> Frame {
    p.render(Backend::Cpu, 1).unwrap().0
}
fn close(v: Vec4, w: Vec4, t: f32) {
    assert!((v - w).abs().max_element() <= t, "{v:?} vs {w:?}")
}
const DEPTH: &str = r#"{"width":67,"height":65,"clear":[0,0,0,0],"nodes":[
{"translate":[0,0,1],"geometry":{"kind":"cube"},"color":[4,0.5,0,1],"unlit":true},
{"geometry":{"kind":"plane"},"scale":[4,4,1],"color":[0,0,1,1],"unlit":true}]}"#;
const CLIPPED: &str = r#"{"width":97,"height":83,"clear":[0,0,0,0],"camera":{"near":1,"far":6},
"nodes":[{"geometry":{"kind":"mesh","positions":[[-1,-1,2],[1,-1,2],[0,0.5,4.8]],"indices":[0,1,2],
"colors":[[1,0,0,1],[0,1,0,1],[0,0,1,1]]},"unlit":true}]}"#;
const ALPHA: &str = r#"{"width":65,"height":65,"clear":[0,0,0,0],"nodes":[
{"geometry":{"kind":"plane"},"color":[1,0,0,0.5],"unlit":true,"translate":[0,0,1]},
{"geometry":{"kind":"plane"},"color":[0,0,1,0.5],"unlit":true}]}"#;
#[test]
fn occlusion_and_outside() {
    let f = cpu(&parse(DEPTH));
    close(f.pixel(33, 32).unwrap(), Vec4::new(4., 0.5, 0., 1.), 1e-5);
    assert!(f.pixel(67, 0).is_none());
}
#[test]
fn near_clip_and_perspective_colors() {
    let f = cpu(&parse(CLIPPED));
    let center = f.pixel(48, 41).unwrap();
    // The center ray intersects the triangle at object-space weights (1,1,4)/6.
    close(center, Vec4::new(1. / 6., 1. / 6., 2. / 3., 1.), 0.001);
    assert_eq!(f.pixel(48, 0).unwrap(), Vec4::ZERO);
}
#[test]
fn alpha_order_and_no_double_hit_on_diagonal() {
    let f = cpu(&parse(ALPHA));
    for i in 30..=34 {
        close(
            f.pixel(i, 64 - i).unwrap(),
            Vec4::new(0.5, 0., 0.25, 0.75),
            1e-5,
        )
    }
}
#[test]
fn transparent_edge_and_nonzero_origin() {
    let s=LayerStack::read(br#"{"width":79,"height":51,"perspective":240,"perspective_origin":[23,8],"layers":[{"rect":[3,7,30,24],"color":[2,0.5,0,1]}]}"#).unwrap();
    let f = cpu(&s.stage().unwrap().prepare(&Resources::default()).unwrap());
    for y in 0..51 {
        for x in 0..79 {
            let want = (3..33).contains(&x) && (7..31).contains(&y);
            assert_eq!(f.pixel(x, y).unwrap().w > 0.5, want, "{x},{y}")
        }
    }
}
#[test]
fn pq_known_values() {
    for (n, c) in [
        (0., 0.),
        (100., 0.5080784),
        (1000., 0.7518271),
        (10000., 1.),
    ] {
        assert!((pq_encode(n) - c).abs() < 0.000002);
        assert!((pq_decode(c) - n).abs() < 0.002)
    }
}
fn highlights() -> Frame {
    Frame::from_linear(
        3,
        1,
        vec![
            Vec4::new(4.5, 0.75, 0.01, 1.),
            Vec4::new(1., 0., 0.2, 0.5),
            Vec4::ZERO,
        ],
    )
    .unwrap()
}
#[test]
fn hdr_png_roundtrip() {
    let orig = highlights();
    let png = orig.hdr_png().unwrap();
    let info = png::Decoder::new(png.as_slice()).read_info().unwrap();
    assert_eq!(info.info().bit_depth, png::BitDepth::Sixteen);
    let f = Frame::decode_pq(&png).unwrap();
    for (p, q) in orig.pixels().iter().zip(f.pixels()) {
        close(*p, *q, 0.0007)
    }
    assert!(Frame::decode_pq(&orig.sdr_png(0., true).unwrap()).is_err());
    assert!(Frame::decode_pq(&png[..40]).is_err());
}
#[test]
fn scrgb_units_and_alpha() {
    let enc = highlights().scrgb16();
    assert!((half::f16::from_bits(enc[1][0]).to_f32() - 203. / 80.).abs() < 0.001);
    assert_eq!(half::f16::from_bits(enc[1][3]).to_f32(), 0.5)
}
#[test]
fn linear_exr_roundtrip() {
    use exr::prelude::*;
    let f = highlights();
    let bytes = f.exr().unwrap();
    let image = read()
        .no_deep_data()
        .largest_resolution_level()
        .rgba_channels(
            |size, _| vec![[0f32; 4]; size.area()],
            |v: &mut Vec<[f32; 4]>, pos, (r, g, b, a): (f32, f32, f32, f32)| {
                v[pos.x()] = [r, g, b, a]
            },
        )
        .first_valid_layer()
        .all_attributes()
        .from_buffered(std::io::Cursor::new(bytes))
        .unwrap();
    assert_eq!(
        image.layer_data.channel_data.pixels,
        f.pixels().iter().map(|x| x.to_array()).collect::<Vec<_>>()
    );
}
#[test]
fn hdr_texel_and_mapping() {
    let mut r = Resources::default();
    r.add_hdr("light", highlights()).unwrap();
    let s=Stage::read(br#"{"width":65,"height":65,"nodes":[{"geometry":{"kind":"plane"},"unlit":true,"image":"light","scale":[3,1,1]}]}"#).unwrap();
    let f = cpu(&s.prepare(&r).unwrap());
    assert!(f.pixel(15, 32).unwrap().x > 4.);
    let data = f.sdr_png(0., true).unwrap();
    let p = browser_paint::Pixmap::decode_png(&data).unwrap();
    let c = p.pixel(15, 32).unwrap();
    assert!(c.red() > 240 && c.green() < 135);
}
#[test]
fn invalid_geometry_and_limits() {
    let bad = [
        r#"{"width":0}"#,
        r#"{"width":8192,"height":8192}"#,
        r#"{"sun":[0,0,0]}"#,
        r#"{"camera":{"near":1,"far":1}}"#,
        r#"{"camera":{"up":[0,0,1]}}"#,
        r#"{"nodes":[{"image":"x"}]}"#,
        r#"{"nodes":[{"geometry":{"kind":"mesh","positions":[[0,0,0],[1,0,0],[0,1,0]],"indices":[0,1,9]}}]}"#,
        r#"{"nodes":[{"scale":[1,0,1]}]}"#,
    ];
    for s in bad {
        assert!(
            Stage::read(s.as_bytes())
                .and_then(|s| s.prepare(&Resources::default()))
                .is_err(),
            "{s}"
        )
    }
    assert!(Frame::from_linear(1, 1, vec![Vec4::NAN]).is_err());
    assert!(highlights().downsample(2).is_err());
    assert!(parse(DEPTH).render(Backend::Cpu, 4).is_err());
}
#[test]
#[ignore = "requires Vulkan or DX12. Run with --include-ignored"]
fn gpu_vs_reference() {
    let g = Gpu::new(false).unwrap();
    println!("Adapter {}", g.description());
    let mut demo = Stage::read(include_bytes!("../examples/orbit.json")).unwrap();
    demo.width = 400;
    demo.height = 240;
    let orbit = demo.prepare(&Resources::default()).unwrap();
    let spin = parse(
        r#"{"width":143,"height":125,"nodes":[{"rotate":[13,36,26],"scale":[1.2,0.7,0.9],"children":[{"geometry":{"kind":"cylinder"},"color":[0.8,0.2,2,1]},{"geometry":{"kind":"cube"},"translate":[0.8,0.7,-0.3]}]}]}"#,
    );
    for (name, p) in [
        ("depth", parse(DEPTH)),
        ("alpha", parse(ALPHA)),
        ("clip", parse(CLIPPED)),
        ("normal", spin),
        ("orbit", orbit),
    ] {
        for ss in [1, 2] {
            let a = p.render(Backend::Cpu, ss).unwrap().0;
            let b = p.render_on(&g, ss).unwrap();
            let errors: Vec<_> = a
                .pixels()
                .iter()
                .zip(b.pixels())
                .map(|(x, y)| (*x - *y).abs().max_element())
                .collect();
            let mean = errors.iter().sum::<f32>() / errors.len() as f32;
            let outliers = errors.iter().filter(|x| **x > 0.04).count();
            println!(
                "{name} {ss}x mean max-channel error {mean:.7}, {outliers}/{} above 0.04",
                errors.len()
            );
            assert!(
                mean < 0.003 && outliers * 1000 <= errors.len() * 2,
                "{name}"
            );
        }
    }
}
#[test]
fn p3_and_pq_preserve_wide_gamut() {
    let f = Frame::from_display_p3(1, 1, &[[1., 0., 0., 1.]]).unwrap();
    let p = f.pixels()[0];
    assert!(p.x > 1.2 && p.y < 0. && p.z < 0.);
    let g = Frame::decode_pq(&f.hdr_png().unwrap()).unwrap();
    // D65 primary matrices give BT.2020 (0.75383303, 0.04574385, -0.00121034).
    // PQ has no negative code. B clips to zero before conversion back to linear sRGB.
    close(
        Vec4::new(1.224852, -0.04206706, -0.01828351, 1.),
        g.pixels()[0],
        0.0003,
    );
}
#[test]
fn p3_inside_bt2020_roundtrips() {
    let f = Frame::from_display_p3(1, 1, &[[1., 0.12, 0.08, 1.]]).unwrap();
    let p = f.pixels()[0];
    assert!(p.x > 1.2 && p.y < 0. && p.z < 0.);
    let g = Frame::decode_pq(&f.hdr_png().unwrap()).unwrap();
    close(p, g.pixels()[0], 0.0003);
}
#[test]
fn fp16_overflow_is_rejected() {
    let mut r = Resources::default();
    r.add_hdr(
        "white",
        Frame::from_linear(1, 1, vec![Vec4::new(256., 256., 256., 1.)]).unwrap(),
    )
    .unwrap();
    let s = Stage::read(
        br#"{"nodes":[{"geometry":{"kind":"plane"},"image":"white","color":[256,256,256,1]}]}"#,
    )
    .unwrap();
    assert!(s.prepare(&r).is_err())
}
#[test]
fn sdr_and_hdr_have_different_blending_spaces() {
    let list=browser_paint::read_scene(br##"{"width":20,"height":20,"background":"white","items":[{"type":"box","rect":[0,0,20,20],"fill":"#00000080"}]}"##).unwrap();
    let s = list
        .prepare_layers(&Resources::default(), 1., Default::default())
        .unwrap();
    assert!(s.uses_srgb_blending());
    let p = cpu(&s).pixel(10, 10).unwrap();
    assert!((p.x - 0.21223).abs() < 0.001);
}
