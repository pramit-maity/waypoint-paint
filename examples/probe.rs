use browser_paint::{Resources, stage::*};
fn main() -> Result<(), String> {
    let g = Gpu::new(false)?;
    println!("{}", g.description());
    let scene=Stage::read(br#"{"width":65,"height":65,"nodes":[{"geometry":{"kind":"cube"},"color":[4,0.5,0,1],"unlit":true}]}"#)?;
    let p = scene.prepare(&Resources::default())?;
    let t = g.render_texture(&p, 1)?;
    let frame = g.readback(&t)?;
    println!(
        "center {:?}, corner {:?}",
        frame.pixel(32, 32),
        frame.pixel(0, 0)
    );
    assert_eq!(frame.pixel(32, 32).unwrap().to_array(), [4., 0.5, 0., 1.]);
    Ok(())
}
