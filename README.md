![Waypoint Paint engine · component 07 · 0.5.0 · Display list → Rasterization → Surface pixels](media/route.svg)

[Waypoint Browser](https://github.com/pramit-maity/waypoint-browser)  ·  [Where this fits](https://github.com/pramit-maity/waypoint-browser/tree/v0.5.0/components/browser-paint)  ·  [Source](src/brush.rs)  ·  [Try it](#try-it)

# Paint engine

**Rasterize the page into a pixel surface.** Layout supplies geometry. The paint stage turns a display list into pixels, including backgrounds, borders and images. The desktop feature uses a Vello CPU adapter for the document and paints the page canvas behind it.

![Orbit scene from the standalone 3D renderer](examples/orbit.png)

*Orbit scene from the standalone 3D renderer.*

## Try it

From this repository’s root, use Rust 1.100.1 with Cargo and the platform build tools. The first build needs registry access.

```sh
cargo run --locked --bin paint -- --demo --out page.png
```

Compare `page.png` with the example scene. Then try `--demo3d --backend cpu --out orbit.png` in place of the demo arguments to inspect the separate 3D path.

Run the library tests with `cargo test --locked --lib`.

## Why Rust here

Rust can express each kind of drawing command as a distinct type and move a finished surface to the next stage. This keeps buffer ownership visible when paths, masks and image data overlap.

## Limits in 0.5.0

The desktop document path uses CPU rendering and SDR. The standalone 3D, hardware and HDR examples are separate experiments. Their output depends on drivers and display support.

## Read the code

Start with [`src/brush.rs`](src/brush.rs) and [`src/stage/mod.rs`](src/stage/mod.rs). The [original component guide](COMPONENT.md) preserves earlier examples and verification notes. Its references to bundled executables and previous version numbers describe the earlier distribution. This repository contains source.

**AI-assisted development** · Waypoint used AI assistance for implementation, integration and documentation. This component is the `v0.5.0` snapshot of the matching folder in the browser repository.

[← Page layout](https://github.com/pramit-maity/waypoint-layout)  ·  [All twelve components](https://github.com/pramit-maity/waypoint-browser#components)  ·  [Compositor →](https://github.com/pramit-maity/waypoint-compositor)
