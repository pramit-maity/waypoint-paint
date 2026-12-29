![Waypoint Paint engine · component 07 · 0.5.0 · Display list → Rasterization → Surface pixels](media/route.svg)

[Waypoint Browser](https://github.com/pramit-maity/waypoint-browser)  ·  [Where this fits](https://github.com/pramit-maity/waypoint-browser/tree/main/components/browser-paint)  ·  [Source](src/brush.rs)  ·  [Why Rust](#why-rust)  ·  [Try it](#try-it)  ·  [Contribute](CONTRIBUTING.md)  ·  [License](LICENSE)

# Paint engine

**Rasterize the page into a pixel surface.** Layout supplies geometry. The paint stage turns a display list into pixels, including backgrounds, borders and images. The desktop feature uses a Vello CPU adapter for the document and paints the page canvas behind it.

![Orbit scene from the standalone 3D renderer](examples/orbit.png)

*Orbit scene from the standalone 3D renderer.*

## Why Rust

**Who owns the pixels while a page is being redrawn?**

A repaint needs temporary drawing space and a finished image. The desktop [`Painter`](src/lib.rs) keeps the Vello CPU renderer between frames. Its `paint` method takes exclusive access to the renderer and returns an owned vector of pixels.

The [standalone scene renderer](src/lib.rs) borrows its resources while rendering. An image can be looked up without giving the drawing routine permission to replace the resource collection.

### Why it matters

The painter can reuse scratch space while the compositor holds the previous output. The Rust interfaces make it clear which buffers can change during a draw.

## Try it

From this repository’s root, use Rust 1.100.1 with Cargo and the platform build tools. The first build needs registry access.

```sh
cargo run --locked --bin paint -- --demo --out page.png
```

Compare `page.png` with the example scene. Then try `--demo3d --backend cpu --out orbit.png` in place of the demo arguments to inspect the separate 3D path.

Run the library tests with `cargo test --locked --lib`.

## Limits in 0.5.0

The desktop document path uses CPU rendering and SDR. The standalone 3D, hardware and HDR examples are separate experiments. Their output depends on drivers and display support.

## Read the code

Start with [`src/brush.rs`](src/brush.rs) and [`src/stage/mod.rs`](src/stage/mod.rs). The [original component guide](COMPONENT.md) preserves earlier examples and verification notes. Its references to bundled executables and previous version numbers describe the earlier distribution. This repository contains source.

## Contributing

Contributions are welcome. Reduce a rendering discrepancy to a small scene. Attach the output, reference image, viewport size and device pixel ratio.

[Contribution guide](CONTRIBUTING.md) · [Report an issue](https://github.com/pramit-maity/waypoint-paint/issues) · [License](LICENSE)

**[Waypoint Community License 1.0](LICENSE)** · You can build, modify, contribute and share original Waypoint code for free with credit. Identify your changes and keep the license. Selling copies or including them in a paid product requires separate written permission. You may only claim authorship of your own work. This is a source-available license. Separate licenses continue to govern third-party material.

See this component in the [Waypoint 0.5.0 source tree](https://github.com/pramit-maity/waypoint-browser/tree/main/components/browser-paint).

[← Page layout](https://github.com/pramit-maity/waypoint-layout)  ·  [All twelve components](https://github.com/pramit-maity/waypoint-browser#components)  ·  [Compositor →](https://github.com/pramit-maity/waypoint-compositor)
