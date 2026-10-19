//! Choice of the rendering backend.
//!
//! wgpu is preferred (ADR-0005: the future 3D viewport is wgpu-based). On machines without
//! a usable wgpu adapter (no Vulkan driver and no EGL, e.g. a bare container with only
//! GLX/llvmpipe) the OpenGL renderer (glow) is used instead. `--renderer` or the
//! `GUSTAVE_RENDERER` environment variable force a choice.

use eframe::Renderer;

/// Picks the renderer: explicit choice, then `GUSTAVE_RENDERER`, then probing wgpu.
/// Returns the renderer and a short name for the status bar.
pub fn choose(explicit: Option<&str>) -> (Renderer, String) {
    let env = std::env::var("GUSTAVE_RENDERER").ok();
    match explicit
        .or(env.as_deref())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("glow") | Some("gl") | Some("opengl") => (Renderer::Glow, "OpenGL".into()),
        Some("wgpu") => (Renderer::Wgpu, "wgpu".into()),
        _ => match probe_wgpu() {
            Some(backend) => (Renderer::Wgpu, format!("wgpu · {backend}")),
            None => (Renderer::Glow, "OpenGL".into()),
        },
    }
}

/// Name of the backend of the first wgpu adapter, if any.
fn probe_wgpu() -> Option<String> {
    use eframe::wgpu;
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()));
    adapters.first().map(|a| match a.get_info().backend {
        wgpu::Backend::Vulkan => "Vulkan".to_string(),
        wgpu::Backend::Metal => "Metal".to_string(),
        wgpu::Backend::Dx12 => "DirectX 12".to_string(),
        wgpu::Backend::Gl => "OpenGL".to_string(),
        other => format!("{other:?}"),
    })
}
