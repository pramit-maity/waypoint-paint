use std::{fs, path::PathBuf, process::Command};
fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_paint"))
}
struct Scratch(PathBuf);
impl Scratch {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "browser-paint-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn built_in_checks() {
    let output = cli().arg("--self-test").output().unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("All 16 checks passed"));
}
#[test]
fn dedicated_help() {
    assert!(cli().arg("--help").output().unwrap().status.success())
}
#[test]
fn rejects_bad_arguments() {
    for args in [
        vec!["--demo", "--scale", "zero"],
        vec!["--layout", "missing"],
        vec!["--demo", "--demo"],
        vec!["--bogus"],
        vec!["--image", "bad"],
    ] {
        assert!(!cli().args(args).output().unwrap().status.success())
    }
}
#[test]
fn protects_inputs_and_existing_output() {
    let dir = Scratch::new("protect");
    fs::write(
        dir.0.join("src.json"),
        r#"{"width":1,"height":1,"items":[]}"#,
    )
    .unwrap();
    fs::write(dir.0.join("result.png"), "unrelated").unwrap();
    for args in [
        vec!["src.json", "--out", "result.png"],
        vec!["src.json", "--force", "--out", "./src.json"],
    ] {
        assert!(
            !cli()
                .current_dir(&dir.0)
                .args(args)
                .output()
                .unwrap()
                .status
                .success()
        )
    }
    assert_eq!(fs::read(dir.0.join("result.png")).unwrap(), b"unrelated");
    assert!(
        cli()
            .current_dir(&dir.0)
            .args(["src.json", "--out", "result.png", "--force"])
            .output()
            .unwrap()
            .status
            .success()
    )
}
#[test]
fn replay_list_and_scale() {
    let dir = Scratch::new("replay");
    let out = cli()
        .current_dir(&dir.0)
        .arg("--layout")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/examples/snapshot.json"
        ))
        .arg("--plan")
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/plan.json"))
        .args([
            "--out",
            "first.png",
            "--scale",
            "1.25",
            "--save-list",
            "scene.json",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(
        cli()
            .current_dir(&dir.0)
            .args(["scene.json", "--scale", "1.25", "--out", "second.png"])
            .output()
            .unwrap()
            .status
            .success()
    );
    assert_eq!(
        fs::read(dir.0.join("first.png")).unwrap(),
        fs::read(dir.0.join("second.png")).unwrap()
    );
    let p = browser_paint::Pixmap::load_png(dir.0.join("second.png")).unwrap();
    assert_eq!((p.width(), p.height()), (700, 305));
}
#[test]
fn local_png_and_font() {
    let dir = Scratch::new("assets");
    fs::write(dir.0.join("scene.json"),r#"{"width":200,"height":100,"items":[{"type":"image","rect":[0,0,200,100],"image":"tile"},{"type":"text","at":[10,20],"text":"demo","font":"site"}]}"#).unwrap();
    let out = cli()
        .current_dir(&dir.0)
        .args([
            "scene.json",
            "--out",
            "page.png",
            "--font",
            concat!(
                "site=",
                env!("CARGO_MANIFEST_DIR"),
                "/fonts/LiberationSans-Bold.ttf"
            ),
            "--image",
            concat!("tile=", env!("CARGO_MANIFEST_DIR"), "/examples/handoff.png"),
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
}
