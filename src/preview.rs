//! DX12 FP16 swap-chain proof viewer for Windows. No implicit SDR surface fallback.
use browser_paint::stage::{Frame, wgpu as w};
use std::sync::Arc;
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::{ElementState, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{Key, NamedKey},
    platform::windows::EventLoopBuilderExtWindows,
    window::{Window, WindowId},
};
type Result<T> = std::result::Result<T, String>;
struct View {
    window: Arc<Window>,
    surface: w::Surface<'static>,
    device: w::Device,
    queue: w::Queue,
    config: w::SurfaceConfiguration,
}
struct App<'a> {
    frame: &'a Frame,
    pixels: Vec<[u16; 4]>,
    view: Option<View>,
    error: Option<String>,
}
impl App<'_> {
    fn open(&self, events: &ActiveEventLoop) -> Result<View> {
        let size = PhysicalSize::new(self.frame.width(), self.frame.height());
        let window = Arc::new(
            events
                .create_window(
                    Window::default_attributes()
                        .with_inner_size(size)
                        .with_title("Component 7  /  scRGB • DX12  /  Esc to close"),
                )
                .map_err(|e| e.to_string())?,
        );
        let instance = w::Instance::new(&w::InstanceDescriptor {
            backends: w::Backends::DX12,
            ..Default::default()
        });
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| e.to_string())?;
        let adapter = pollster::block_on(instance.request_adapter(&w::RequestAdapterOptions {
            power_preference: w::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .map_err(|e| e.to_string())?;
        let info = adapter.get_info();
        if !matches!(
            info.device_type,
            w::DeviceType::DiscreteGpu | w::DeviceType::IntegratedGpu
        ) {
            return Err("the Windows viewer requires a hardware DX12 adapter".into());
        }
        let caps = surface.get_capabilities(&adapter);
        let mut config = surface
            .get_default_config(&adapter, size.width, size.height)
            .ok_or("missing surface configuration")?;
        config.format = w::TextureFormat::Rgba16Float;
        config.usage = w::TextureUsages::COPY_DST | w::TextureUsages::RENDER_ATTACHMENT;
        if !caps.formats.contains(&config.format) || !caps.usages.contains(config.usage) {
            return Err("DX12 surface lacks FP16 copy support".into());
        }
        let (device, queue) = pollster::block_on(adapter.request_device(&w::DeviceDescriptor {
            required_limits: w::Limits::default().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .map_err(|e| e.to_string())?;
        println!(
            "DX12 scRGB preview on {}. Check Windows HDR settings on the target display.",
            info.name
        );
        Ok(View {
            window,
            surface,
            device,
            queue,
            config,
        })
    }
    fn draw(&mut self) -> Result<()> {
        let Some(v) = &mut self.view else {
            return Ok(());
        };
        let size = v.window.inner_size();
        let (w, h) = (size.width, size.height);
        if w == 0 || h == 0 {
            return Ok(());
        }
        if w.max(h) > v.device.limits().max_texture_dimension_2d || w as u64 * h as u64 > 33_554_432
        {
            return Err("preview size too large".into());
        }
        let (iw, ih) = (self.frame.width(), self.frame.height());
        let scaled;
        let pixels = if (w, h) == (iw, ih) {
            &self.pixels
        } else {
            let f = (w as f32 / iw as f32).min(h as f32 / ih as f32);
            let (tw, th) = (
                (iw as f32 * f).round().clamp(1., w as f32) as u32,
                (ih as f32 * f).round().clamp(1., h as f32) as u32,
            );
            let mut b = vec![[0, 0, 0, 0x3c00]; (w * h) as usize];
            for y in 0..th {
                for x in 0..tw {
                    b[((y + (h - th) / 2) * w + x + (w - tw) / 2) as usize] =
                        self.pixels[((y * ih / th) * iw + x * iw / tw) as usize]
                }
            }
            scaled = b;
            &scaled
        };
        v.config.width = w;
        v.config.height = h;
        v.surface.configure(&v.device, &v.config);
        let target = v.surface.get_current_texture().map_err(|e| e.to_string())?;
        v.queue.write_texture(
            target.texture.as_image_copy(),
            bytemuck::cast_slice(pixels),
            w::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(8 * w),
                rows_per_image: None,
            },
            target.texture.size(),
        );
        v.queue.submit([]);
        v.window.pre_present_notify();
        target.present();
        Ok(())
    }
}
impl ApplicationHandler for App<'_> {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.view.is_some() {
            return;
        }
        match self.open(events) {
            Ok(view) => {
                view.window.request_redraw();
                self.view = Some(view)
            }
            Err(e) => {
                self.error = Some(e);
                events.exit()
            }
        }
    }
    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::KeyboardInput { event, .. }
                if event.logical_key == Key::Named(NamedKey::Escape)
                    && event.state == ElementState::Pressed =>
            {
                events.exit()
            }
            WindowEvent::Resized(_) => {
                if let Some(v) = &self.view {
                    v.window.request_redraw()
                }
            }
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.draw() {
                    self.error = Some(e);
                    events.exit()
                }
            }
            _ => (),
        }
    }
}
pub fn show(frame: &Frame) -> Result<()> {
    let events = EventLoop::builder()
        .with_any_thread(true)
        .build()
        .map_err(|e| e.to_string())?;
    let mut app = App {
        frame,
        pixels: frame.scrgb16(),
        view: None,
        error: None,
    };
    events.run_app(&mut app).map_err(|e| e.to_string())?;
    app.error.map_or(Ok(()), Err)
}
