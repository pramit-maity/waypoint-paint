# GPU, HDR and 3D rendering

## Test the Windows build

Extract the archive, open PowerShell in the folder containing `paint.exe` and run these commands.

```powershell
.\paint.exe --gpu-info
.\paint.exe --gpu-test
.\paint.exe --demo3d --backend hardware --ss 2 --out preview.png --hdr hdr.png --exr scene.exr
Start-Process .\preview.png
```

The hardware test prefers a discrete GPU, then an integrated one. It draws two overlapping objects and checks depth and a highlight above white. It rejects software, virtual and unknown adapters. A real pass on the intended machine is still needed. Keep the printed adapter and driver information.

If HDR is enabled on a compatible Windows display, run the proof viewer.

```powershell
.\paint.exe --demo3d --backend hardware --ss 2 --show-hdr
```

The viewer requests a DX12 FP16 scRGB window, draws a still frame and accepts Escape to close. It needs a hardware adapter and a compatible swap chain. It reads back and uploads the rendered image. For an in-process compositor use the texture interface below. The viewer cannot verify monitor signaling, peak brightness or calibration. Windows may map the image to SDR. Ordinary image viewers can display PQ files incorrectly.

## More inputs

```powershell
.\paint.exe --demo --backend hardware --ss 2 --out page-gpu.png
.\paint.exe --layers3d .\examples\layers3d.json --backend hardware --ss 2 --out page-3d.png
.\paint.exe --stage .\examples\mesh.json --backend cpu --out mesh.png
.\paint.exe --stage .\examples\orbit.json --backend auto --ss 2 --out preview2.png
```

![Display lists placed in perspective](examples/layers3d.png)

Ordinary 2D commands keep their original renderer unless you request the new path. Solid boxes, rounded rectangles and filled paths are tessellated in Rust. Draws can sample simple images and painted panels. Glyph shaping, gradients, strokes, masks, shadows, filters and complex groups can still require CPU rasterization. Backdrop-dependent prefixes are painted together. CPU layers are cropped and uploaded. HDR image resources are supported on stage geometry and simple top-level fill images. Flattened CPU subtrees use SDR assets.

| Option | Meaning |
| --- | --- |
| `--backend hardware` | Require discrete or integrated hardware and a successful draw. |
| `--backend gpu` | Require a wgpu adapter. Software Vulkan is allowed. |
| `--backend auto` | Prefer wgpu and report a fallback to the Rust rasterizer. Default for 3D. |
| `--backend cpu` | Run the Rust reference triangle rasterizer. |
| `--ss 1`, `2` or `3` | Render one, four or nine samples per output pixel. |
| `--ev -1` | Reduce SDR exposure by one stop. |
| `--image key=file.png` | Register an ordinary image interpreted as sRGB. |
| `--pq key=file.png` | Register a full-range BT.2020 PQ RGB or RGBA 16-bit still PNG. |
| `--force` | Allow overwriting an existing output. |

## Scene coordinates and materials

[mesh.json](examples/mesh.json) shows a custom indexed mesh. [orbit.json](examples/orbit.json) is the full demo. See the [typed fields](src/stage/mod.rs) for defaults.

* The right-handed camera looks from `eye` toward `target` with positive Y up. Vertical field of view is in degrees. Set `ortho_height` for orthographic projection or provide `view_projection` as 16 column-major numbers with clip depth from zero to w.
* Nodes contain `children`, optional `geometry` and one `panel` or `image`. Matrices multiply column vectors. World transforms use parent × translation × Rz × Ry × Rx × scale × optional matrix. Rotations use degrees. Lighting uses inverse-transpose normals. Non-affine local matrices require unlit draws.
* Geometry kinds are `plane` and `cube` with unit side, `sphere` with unit radius, `cylinder` with unit radius and height, `torus` with major radius one and supplied `tube` radius, and `mesh`. A mesh supplies XYZ positions, triangle indices in triples, and optional normals, UVs and RGBA vertex colors. Missing normals are averaged by area. Front faces are counterclockwise. UV zero is at the upper left. Samples clamp to edge.
* Colors are straight extended linear sRGB [R, G, B, alpha]. RGB may exceed one. The light points toward `sun`. Materials support diffuse and ambient light, Blinn–Phong highlights controlled by `specular` and `roughness`, `unlit` and `double_sided`. Shadow maps and physically based materials are outside this model.
* Opaque geometry writes a 32-bit depth buffer. Transparent draws are sorted back to front by object and use premultiplied source-over with read-only depth. A texture with partially transparent texels is sorted as a whole. Intersecting translucent surfaces can require geometry splitting.

### Browser layers

[LayerStack](src/stage/layers.rs) accepts one resolved 3D context in CSS pixels. Positive X points right, Y down and Z toward the viewer. Rectangles are left, top, width and height relative to the parent. The stack supports perspective and perspective origin. Layers support a transform origin relative to their rect, translation, X/Y/Z rotation, scale, a column-major `matrix3d`, back-face hiding and children. Rotation order follows a CSS transform list written as rotateX, rotateY, rotateZ. The default origin is centered. Use a flattened panel for a subtree that paints together. The host resolves styles, percentages, flattening rules, stacking contexts and the DOM.

## Integration

```rust
use browser_paint::{Resources, stage::{Gpu, Stage}};
fn draw(data: &[u8], assets: &Resources, gpu: &Gpu) -> Result<(), String> {
    let scene = Stage::read(data)?.prepare(assets)?;
    let texture = gpu.render_texture(&scene, 1)?;
    // The compositor can sample texture directly on gpu.device().
    let frame = gpu.readback(&texture)?;
    let _bytes = frame.hdr_png()?;
    Ok(())
}
```

Create `Gpu::new(true)` once to require hardware. Reuse this device and its pipelines. Geometry and texture uploads are per submission. To resolve supersampling and return a linear frame, use `prepared.render_on(&gpu, 2)`. For a 2D list use `scene.prepare_layers(&resources, 1.0, Default::default())`. Raw textures and direct readbacks use the working space. Check `uses_srgb_blending()` before treating one as linear. Ordinary SDR browser layers use encoded sRGB compositing. 3D and HDR inputs use linear light.

### Color contract

* Linear frames are premultiplied extended sRGB with 203 cd/m² reference white. Register linear float or encoded Display P3 samples with `Frame::from_linear`, `Frame::from_display_p3` and `Resources::add_hdr`. Keep negative RGB values for wide-gamut colors.
* GPU targets are RGBA16Float and the CPU reference uses f32. OpenEXR exports premultiplied f32 linear sRGB with implicit primaries. scRGB scales RGB by 203/80. Alpha stays linear.
* HDR PNG converts straight RGB to BT.2020, clips absolute values to 0–10,000 cd/m² and writes 16-bit samples with cICP 9, 16, 0, 1. No mastering metadata is synthesized. The SDR export uses exposure and a peak-channel shoulder for highlights.
* Limits include 16,777,216 working pixels, 16,777,216 texture pixels, 1,000,000 vertices, 3,000,000 indices, 4,096 nodes and 16 MiB of stage or layer JSON. Device limits may be smaller.

[Verification](verification/V3.md) · [CSS transforms](https://www.w3.org/TR/css-transforms-2/) · [PNG HDR PQ](https://www.w3.org/TR/png-hdr-pq/) · [Windows Advanced Color](https://learn.microsoft.com/en-us/windows/win32/direct3darticles/high-dynamic-range)
