//! External reference runner. Use only the bundled local static fixtures.
use browser_paint::{Pixmap, Resources, read_scene};
use serde_json::{Value, json};
use std::{env, fs, path::PathBuf, process::Command};
const WIDTH: u32 = 144;
const HEIGHT: u32 = 112;
const COLS: u32 = 6;
#[derive(serde::Deserialize)]
struct Case {
    name: String,
    html: String,
    items: Vec<Value>,
    layers: Option<browser_paint::stage::LayerStack>,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().collect();
    if args.len() != 4 {
        return Err("expected: compare SCALE light|dark OUTPUT.csv".into());
    }
    let dpr: f32 = args[1].parse()?;
    if ![1., 1.25, 1.5, 2.].contains(&dpr) || !matches!(&args[2][..], "light" | "dark") {
        return Err("bad scale or background".into());
    }
    let base = if args[2] == "dark" {
        "#172952"
    } else {
        "#ffffff"
    };
    let dir = env::temp_dir().join(format!(
        "paint-reference-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&dir)?;
    let mut resources = Resources::default();
    let mut cases: Vec<Case> = serde_json::from_str(include_str!("support/cases.json"))?;
    cases.extend(serde_json::from_str::<Vec<Case>>(include_str!(
        "support/extended.json"
    ))?);
    if env::var_os("PAINT_3D").is_some() {
        if dpr != 1. || args[2] != "light" || env::var_os("PAINT_GPU").is_none() {
            return Err("3D comparison requires PAINT_GPU and 1 light".into());
        }
        cases.retain(|c| matches!(c.name.as_str(), "solid" | "source-over" | "backdrop"));
        cases.extend(serde_json::from_str::<Vec<Case>>(include_str!(
            "support/layers.json"
        ))?);
    }
    let engine = env::var("PAINT_ENGINE").unwrap_or("chromium".into());
    let tile = [
        255, 64, 64, 255, 16, 136, 96, 255, 32, 48, 252, 255, 255, 200, 20, 255, 0, 12, 34, 255,
        200, 50, 130, 255,
    ];
    resources.add_rgba("tile", 3, 2, &tile)?;
    let mut tex = Pixmap::new(3, 2).unwrap();
    tex.data_mut().copy_from_slice(&tile);
    tex.save_png(dir.join("tile.png"))?;
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    fs::copy(
        root.join("fonts/LiberationSans-Regular.ttf"),
        dir.join("sans.ttf"),
    )?;
    fs::copy(
        root.join("fonts/NotoSansBengali-Regular.ttf"),
        dir.join("bn.ttf"),
    )?;
    if args[2] == "dark" {
        cases.reverse()
    }
    let width = WIDTH * COLS;
    let height = HEIGHT * (cases.len() as u32).div_ceil(COLS);
    // The headless Firefox and WebKit CLIs expose unscaled CSS screenshots.
    // Exercise real CSS zoom there and device scale in Chromium.
    let zoom = if engine == "chromium" { 1. } else { dpr };
    let mut html = format!(
        "<!doctype html><meta charset=utf-8><style>@font-face{{font-family:Test;src:url(sans.ttf)}}@font-face{{font-family:Bn;src:url(bn.ttf)}}*{{box-sizing:border-box;margin:0}}body{{background:{base};zoom:{zoom}}}section{{background:{base};position:absolute;isolation:isolate;overflow:hidden;width:{WIDTH}px;height:{HEIGHT}px}}div,img,svg{{position:absolute}}</style>"
    );
    for (i, c) in cases.iter().enumerate() {
        let x = i as u32 % COLS * WIDTH;
        let y = i as u32 / COLS * HEIGHT;
        html += &format!("<section style='left:{x}px;top:{y}px'>{}</section>", c.html);
    }
    fs::write(dir.join("cases.html"), html)?;
    let input = dir.join("cases.html").canonicalize()?;
    let url = if cfg!(windows) {
        format!(
            "file:///{}",
            input
                .display()
                .to_string()
                .trim_start_matches(r"\\?\")
                .replace('\\', "/")
        )
    } else {
        format!("file://{}", input.display())
    };
    let shot = dir.join("reference.png");
    if let Some(existing) = env::var_os("PAINT_REPLAY") {
        fs::copy(existing, &shot)?;
    } else {
        let out = match engine.as_str() {
            "firefox" => {
                let profile = dir.join("profile");
                fs::create_dir(&profile)?;
                fs::write(
                    profile.join("user.js"),
                    r#"user_pref("layout.css.devPixelsPerPx","1.0");
user_pref("browser.shell.checkDefaultBrowser",false);
user_pref("datareporting.policy.dataSubmissionEnabled",false);
user_pref("browser.startup.page",0);
user_pref("network.captive-portal-service.enabled",false);
user_pref("network.connectivity-service.enabled",false);"#,
                )?;
                let dims = format!(
                    "{},{}",
                    (width as f32 * dpr) as u32,
                    (height as f32 * dpr) as u32
                );
                Command::new(env::var_os("PAINT_FIREFOX").ok_or("set PAINT_FIREFOX")?)
                    .current_dir(&dir)
                    .args(["--headless", "--no-remote", "--profile"])
                    .arg(profile)
                    .args(["--window-size", &dims, "--screenshot"])
                    .arg(&shot)
                    .arg(&url)
                    .output()?
            }
            "webkit" => {
                Command::new(env::var_os("PAINT_PLAYWRIGHT").unwrap_or_else(|| "playwright".into()))
                    .current_dir(&dir)
                    .args([
                        "screenshot",
                        "--browser",
                        "webkit",
                        "--wait-for-timeout",
                        "350",
                    ])
                    .arg(format!(
                        "--viewport-size={},{}",
                        (width as f32 * dpr) as u32,
                        (height as f32 * dpr) as u32
                    ))
                    .arg(&url)
                    .arg(&shot)
                    .output()?
            }
            "chromium" => {
                let mut cmd = Command::new(
                    env::var_os("PAINT_CHROMIUM")
                        .ok_or("Set PAINT_CHROMIUM to the executable path")?,
                );
                cmd.args([
                    "--headless",
                    "--disable-gpu",
                    "--disable-background-networking",
                    "--disable-extensions",
                    "--hide-scrollbars",
                    "--no-first-run",
                    "--force-color-profile=srgb",
                    "--virtual-time-budget=1500",
                    "--run-all-compositor-stages-before-draw",
                ]);
                if env::var("PAINT_ISOLATED_CI").as_deref() == Ok("1") {
                    cmd.arg("--no-sandbox");
                }
                cmd.current_dir(&dir)
                    .arg(format!("--user-data-dir={}", dir.join("profile").display()))
                    .arg(format!("--window-size={width},{height}"))
                    .arg(format!("--force-device-scale-factor={dpr}"))
                    .arg("--screenshot=reference.png")
                    .arg(url)
                    .output()?
            }
            _ => return Err("Unknown PAINT_ENGINE".into()),
        };
        if !out.status.success() || !shot.exists() {
            return Err(String::from_utf8_lossy(&out.stderr).into_owned().into());
        }
        if let Some(copy) = env::var_os("PAINT_CAPTURE") {
            fs::copy(&shot, copy)?;
        }
    }
    let reference = Pixmap::load_png(dir.join("reference.png"))?;
    let (w, h) = ((WIDTH as f32 * dpr) as u32, (HEIGHT as f32 * dpr) as u32);
    if reference.width() != w * COLS || reference.height() != h * (height / HEIGHT) {
        return Err(format!(
            "expected {} × {}, got {} × {}",
            w * COLS,
            h * (height / HEIGHT),
            reference.width(),
            reference.height()
        )
        .into());
    }
    // Validate the independent solid geometry before scoring any capture.
    let ix = cases
        .iter()
        .position(|c| c.name == "solid")
        .ok_or("missing calibration swatch")? as u32;
    let ox = ix % COLS * w;
    let oy = ix / COLS * h;
    for (offset, inside) in [(16., true), (15., false), (127., true), (128., false)] {
        let px = reference
            .pixel(ox + (offset * dpr) as u32, oy + h / 2)
            .unwrap();
        if ([px.red(), px.green(), px.blue()] == [41, 113, 235]) != inside {
            return Err("reference cell failed scale calibration".into());
        }
    }
    // Independent check of the reference backend. Two identical stacks
    // differ only by the final backdrop-filter operation.
    let mut origins = Vec::new();
    for name in ["source-over", "backdrop"] {
        let ix = cases
            .iter()
            .position(|c| c.name == name)
            .ok_or("no backdrop control")? as u32;
        origins.push((ix % COLS * w, ix / COLS * h));
    }
    let mut changed = 0;
    for y in 0..h {
        for x in 0..w {
            if reference.pixel(origins[0].0 + x, origins[0].1 + y)
                != reference.pixel(origins[1].0 + x, origins[1].1 + y)
            {
                changed += 1;
            }
        }
    }
    println!("Backdrop reference changed {changed} pixels");
    let mut report = String::from(
        "case,scale,canvas,pixels,exact_pixels,mean_rgb_error,max_channel_error,pixels_over_32,pass,foreground_pixels,foreground_mae,reference_backdrop_changed\n",
    );
    let borders = env::var("PAINT_BORDERS")
        .unwrap_or_else(|_| "compact".into())
        .parse()?;
    let accelerator = if let Ok(ss) = env::var("PAINT_GPU") {
        let g = browser_paint::stage::Gpu::new(false)?;
        println!("Comparing {}", g.description());
        Some((g, ss.parse::<u32>()?))
    } else {
        None
    };
    let mut pass = 0;
    for (ix, c) in cases.iter().enumerate() {
        let scene = json!({"width":WIDTH,"height":HEIGHT,"background":base,"items":c.items});
        let list =
            read_scene(&serde_json::to_vec(&scene)?).map_err(|e| format!("{}: {e}", c.name))?;
        let got = if let Some((gpu, ss)) = &accelerator {
            let p = if let Some(stack) = &c.layers {
                stack.stage()?.prepare(&resources)?
            } else {
                list.prepare_layers(&resources, dpr, borders)?
            };
            let f = p.render_on(gpu, *ss)?;
            Pixmap::decode_png(&f.sdr_png(0., false)?)?
        } else {
            list.render_with_borders(&resources, dpr, borders)
                .map_err(|e| format!("{}: {e}", c.name))?
        };
        let ox = (ix as u32 % COLS) * w;
        let oy = (ix as u32 / COLS) * h;
        let mut total = 0u64;
        let mut foreground = 0;
        let bg = if args[2] == "dark" {
            [23, 41, 82]
        } else {
            [255, 255, 255]
        };
        let mut max = 0;
        let mut exact = 0;
        let mut bad = 0;
        for y in 0..h {
            for x in 0..w {
                let a = reference.pixel(ox + x, oy + y).unwrap();
                let b = got.pixel(x, y).unwrap();
                assert_eq!((a.alpha(), b.alpha()), (255, 255));
                let delta = [
                    a.red().abs_diff(b.red()),
                    a.green().abs_diff(b.green()),
                    a.blue().abs_diff(b.blue()),
                ];
                if [a.red(), a.green(), a.blue()] != bg || [b.red(), b.green(), b.blue()] != bg {
                    foreground += 1u32;
                }
                let peak = delta.into_iter().max().unwrap();
                total += delta.iter().map(|n| *n as u64).sum::<u64>();
                max = max.max(peak);
                exact += u32::from(peak == 0);
                bad += u32::from(peak > 32);
            }
        }
        let err = total as f64 / f64::from(3 * w * h);
        let area_error = total as f64 / f64::from(3 * foreground.max(1));
        let ok = err <= 2.0 && bad * 100 <= 2 * w * h;
        pass += usize::from(ok);
        let control = if c.name == "backdrop" {
            changed.to_string()
        } else {
            String::new()
        };
        report += &format!(
            "{},{dpr},{base},{},{exact},{err:.6},{max},{bad},{ok},{foreground},{area_error:.6},{control}\n",
            c.name,
            w * h
        );
        if !ok {
            println!("{} MAE {err:.3} / {bad} pixels over 32", c.name)
        }
    }
    fs::write(&args[3], report)?;
    fs::remove_dir_all(&dir)?;
    println!("{} / {} passed at {}x on {}", pass, cases.len(), dpr, base);
    if pass != cases.len() {
        std::process::exit(1)
    }
    Ok(())
}
