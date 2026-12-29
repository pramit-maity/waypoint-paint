use browser_paint::stage::{Backend, Frame, Gpu, Stage};
#[cfg(windows)]
mod preview;
use browser_paint::{Resources, layout, read_scene};
use std::{
    env, fs,
    io::{Read, Write},
    process::ExitCode,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const HELP: &str = r#"Component 7 | Paint and rasterize
paint --demo --out demo.png
paint --gpu-info
paint --gpu-test     (requires a discrete or integrated GPU)
paint --demo3d --backend hardware --ss 2 --out preview.png --hdr pq.png --exr linear.exr
paint --layers3d layers.json --out preview.png
paint --stage scene3d.json --out preview.png [--pq KEY=hdr.png] [--show-hdr]
Both 2D and 3D support --backend auto|hardware|gpu|cpu, --ss 1|2|3, --ev STOPS,
--hdr FILE.png, --exr FILE.exr, and --show-hdr (Windows DX12 only).
paint --self-test
paint scene.json --out page.png [--scale 2] [--borders compact|balanced|square] [--image KEY=tile.png] [--font KEY=font.ttf]
paint --layout snapshot.json --plan plan.json --out page.png [--save-list resolved.json]
Use --force to replace an existing output. All resources are local."#;
fn read(path: &str, limit: u64) -> Result<Vec<u8>> {
    let mut data = vec![];
    fs::File::open(path)?
        .take(limit * 1024 * 1024 + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > limit * 1024 * 1024 {
        return Err("input too large".into());
    }
    Ok(data)
}
fn write(path: &str, buf: &[u8], force: bool) -> Result<()> {
    let mut f = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .create_new(!force)
        .truncate(force)
        .open(path)?;
    f.write_all(buf)?;
    Ok(())
}
fn self_test() -> Result<()> {
    let mut resources = Resources::default();
    resources.add_rgba("pixel", 1, 1, &[255, 255, 0, 255])?;
    let list = include_bytes!("../examples/checks.json");
    let cases: Vec<(String, serde_json::Value, [u8; 4])> = serde_json::from_slice(list)?;
    for (name, item, expected) in &cases {
        let data = serde_json::to_vec(&serde_json::json!({"width":8,"height":8,"items":[item]}))?;
        let p = read_scene(&data)?.render(&resources, 1.)?;
        let px = p.pixel(4, 4).ok_or("no pixels")?;
        let got = [px.red(), px.green(), px.blue(), px.alpha()];
        if !got.iter().zip(expected).all(|(a, b)| a.abs_diff(*b) <= 1) {
            return Err(format!("{name} expected {expected:?} got {got:?}").into());
        }
        println!("PASS {name}");
    }
    let page = layout::from_snapshot(
        include_bytes!("../examples/snapshot.json"),
        include_bytes!("../examples/plan.json"),
    )?;
    let p = page.render(&resources, 1.)?;
    if p.pixel(80, 170).ok_or("layout missing")?.green() != 228 {
        return Err("layout handoff failed".into());
    }
    println!(
        "PASS layout handoff\nAll {} checks passed.",
        cases.len() + 1
    );
    Ok(())
}
fn run() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.is_empty() || args == ["--help"] || args == ["-h"] {
        println!("{HELP}");
        return Ok(());
    }
    if args == ["--self-test"] {
        return self_test();
    }
    if args == ["--gpu-info"] {
        println!("{}", Gpu::new(false)?.description());
        return Ok(());
    }
    if args == ["--gpu-test"] {
        let gpu = Gpu::new(true)?;
        let scene=Stage::read(br#"{"width":65,"height":65,"nodes":[{"geometry":{"kind":"cube"},"translate":[0,0,1],"color":[4,0.5,0,1],"unlit":true},{"geometry":{"kind":"cube"},"color":[0,1,0,1],"unlit":true}]}"#)?;
        let p = scene.prepare(&Resources::default())?;
        let f = gpu.readback(&gpu.render_texture(&p, 1)?)?;
        let center = f.pixel(32, 32).ok_or("no center sample")?;
        if center.to_array() != [4., 0.5, 0., 1.] || f.pixel(0, 0).unwrap().x > 0.01 {
            return Err("GPU depth or HDR check failed".into());
        }
        println!(
            "PASS {} / depth + RGBA16F / {:?}",
            gpu.description(),
            center
        );
        return Ok(());
    }
    let (mut backend, mut ss, mut ev) = (None::<Backend>, None::<u32>, None::<f32>);
    let (mut stage, mut hdr, mut exr, mut show) = (None, None, None, false);
    let mut args = args.into_iter();
    let (mut input, mut snapshot, mut plan, mut out, mut dump) = (None, None, None, None, None);
    let mut borders = browser_paint::BorderPattern::default();
    let (mut scale, mut force) = (1., false);
    let mut pq_input = false;
    let mut res = Resources::default();
    let mut sources = Vec::new();
    while let Some(opt) = args.next() {
        let mut value = || {
            args.next()
                .ok_or_else(|| format!("missing value after {opt}"))
        };
        match opt.as_str() {
            "--gpu-info" | "--gpu-test" => return Err("run this diagnostic alone".into()),
            "--demo3d" if stage.is_none() => {
                stage = Some(Stage::read(include_bytes!("../examples/orbit.json"))?)
            }
            "--layers3d" if stage.is_none() => {
                let file = value()?;
                stage = Some(browser_paint::stage::LayerStack::read(&read(&file, 16)?)?.stage()?);
                sources.push(file)
            }
            "--stage" if stage.is_none() => {
                let file = value()?;
                stage = Some(Stage::read(&read(&file, 16)?)?);
                sources.push(file)
            }
            "--backend" if backend.is_none() => backend = Some(value()?.parse()?),
            "--ss" if ss.is_none() => ss = Some(value()?.parse()?),
            "--ev" if ev.is_none() => ev = Some(value()?.parse()?),
            "--hdr" if hdr.is_none() => hdr = Some(value()?),
            "--exr" if exr.is_none() => exr = Some(value()?),
            "--show-hdr" => show = true,
            "--demo" if input.is_none() => {
                input = Some(include_bytes!("../examples/demo.json").to_vec())
            }
            "--layout" if snapshot.is_none() => snapshot = Some(value()?),
            "--plan" if plan.is_none() => plan = Some(value()?),
            "--out" if out.is_none() => out = Some(value()?),
            "--save-list" if dump.is_none() => dump = Some(value()?),
            "--force" => force = true,
            "--borders" => borders = value()?.parse()?,
            "--scale" => scale = value()?.parse()?,
            "--image" | "--font" | "--pq" => {
                let kv = value()?;
                let (k, v) = kv.split_once('=').ok_or("expected KEY=FILE")?;
                if opt == "--pq" {
                    pq_input = true;
                    res.add_hdr(k, Frame::decode_pq(&read(v, 128)?)?)?
                } else if opt == "--image" {
                    res.add_png(k, &read(v, 64)?)?
                } else {
                    res.add_font(k, read(v, 32)?)?
                }
                sources.push(v.to_string());
            }
            s if !s.starts_with('-') && input.is_none() => {
                input = Some(read(s, 8)?);
                sources.push(s.to_string())
            }
            _ => return Err(format!("invalid or duplicate option {opt}").into()),
        }
    }
    if pq_input {
        backend.get_or_insert(Backend::Auto);
    }
    if show && !cfg!(windows) {
        return Err("--show-hdr needs Windows DX12".into());
    }
    let scene = match (input, snapshot, plan, &stage) {
        (Some(data), None, None, None) => Some(read_scene(&data)?),
        (None, Some(a), Some(b), None) => {
            let scene = layout::from_snapshot(&read(&a, 32)?, &read(&b, 8)?)?;
            sources.extend([a, b]);
            Some(scene)
        }
        (None, None, None, Some(_))
            if scale == 1.
                && dump.is_none()
                && borders == browser_paint::BorderPattern::default() =>
        {
            None
        }
        _ => {
            return Err(
                "choose one input. --scale, --borders and --save-list are for 2D only".into(),
            );
        }
    };
    if out.is_none() && hdr.is_none() && exr.is_none() && !show {
        return Err("specify --out, --hdr, --exr or --show-hdr".into());
    }
    let paths = [out.as_ref(), dump.as_ref(), hdr.as_ref(), exr.as_ref()]
        .into_iter()
        .flatten();
    let mut checked = vec![];
    for path in paths {
        let file = std::path::Path::new(path);
        let id = match file.canonicalize() {
            Ok(p) => p,
            Err(_) => {
                let parent = file
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or(std::path::Path::new("."));
                parent
                    .canonicalize()?
                    .join(file.file_name().ok_or("invalid filename")?)
            }
        };
        if checked.contains(&id)
            || sources
                .iter()
                .any(|s| fs::canonicalize(s).ok().as_ref() == Some(&id))
        {
            return Err("input and output filenames must be distinct".into());
        }
        if !force && id.exists() {
            return Err(format!("{path} exists, use --force to replace it").into());
        }
        checked.push(id);
    }
    if let Some(s) = &scene
        && backend.is_none()
        && hdr.is_none()
        && exr.is_none()
        && ss.is_none()
        && ev.is_none()
        && !show
    {
        let p = s.render_with_borders(&res, scale, borders)?;
        let name = out.as_deref().ok_or("missing output")?;
        write(name, &p.encode_png()?, force)?;
        println!("{} x {} pixels written to {name}", p.width(), p.height());
    } else {
        let p = match &stage {
            Some(s) => s.prepare(&res)?,
            None => scene
                .as_ref()
                .ok_or("missing 2D input")?
                .prepare_layers(&res, scale, borders)?,
        };
        let (frame, device) = p.render(backend.unwrap_or_default(), ss.unwrap_or(1))?;
        let peak = frame
            .pixels()
            .iter()
            .map(|p| p.truncate().max_element())
            .fold(0f32, f32::max);
        println!(
            "{} x {} / {} triangles / {} / peak RGB {:.4} x white",
            frame.width(),
            frame.height(),
            p.triangles(),
            device,
            peak
        );
        if let Some(name) = out {
            write(
                &name,
                &frame.sdr_png(ev.unwrap_or(0.), peak > 1.001)?,
                force,
            )?
        }
        if let Some(name) = hdr {
            write(&name, &frame.hdr_png()?, force)?
        }
        if let Some(name) = exr {
            write(&name, &frame.exr()?, force)?
        }
        #[cfg(windows)]
        if show {
            preview::show(&frame)?
        }
    }
    if let (Some(name), Some(scene)) = (dump, scene) {
        write(&name, &serde_json::to_vec_pretty(&scene)?, force)?
    }
    Ok(())
}
fn main() -> ExitCode {
    let status = std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(|| run().map_err(|e| e.to_string()));
    match status.map(|t| t.join()) {
        Ok(Ok(Ok(()))) => ExitCode::SUCCESS,
        Ok(Ok(Err(e))) => {
            eprintln!("paint: {e}");
            ExitCode::FAILURE
        }
        _ => {
            eprintln!("paint worker failed");
            ExitCode::FAILURE
        }
    }
}
