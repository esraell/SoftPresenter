//! The graphics device this program's tests draw with: one, made when the first of them asks and
//! never let go, as the app has one device for all its threads. With one each, some twenty-six tests
//! at once stood still for good inside NVIDIA's driver (595, Linux), beside one that was letting its
//! device go. The renderer's own tests share theirs for the same reason (`sp-render`'s `golden.rs`).

use std::sync::OnceLock;

use sp_render::vello::util::RenderContext;
use sp_render::wgpu;

/// The device and its queue; `None` where this computer has no graphics to draw with.
pub(crate) fn gpu() -> Option<(wgpu::Device, wgpu::Queue)> {
    static CONTEXT: OnceLock<Option<RenderContext>> = OnceLock::new();
    let context = CONTEXT.get_or_init(|| {
        let mut context = context();
        pollster::block_on(context.device(None)).map(|_| context)
    });
    let made = context.as_ref()?.devices.first()?;
    Some((made.device.clone(), made.queue.clone()))
}

fn context() -> RenderContext {
    if !cfg!(target_os = "linux") {
        return RenderContext::new();
    }
    // A test build asks Vulkan for its debug names and checks. With many threads naming pipelines at
    // once the Vulkan loader (1.4.341) crashed, on one device as on many. The app's own builds do
    // not ask for them.
    RenderContext::with_instance(wgpu::Instance::new(wgpu::InstanceDescriptor {
        display: None,
        backends: wgpu::Backends::from_env().unwrap_or_default(),
        flags: wgpu::InstanceFlags::empty().with_env(),
        memory_budget_thresholds: wgpu::MemoryBudgetThresholds::default(),
        backend_options: wgpu::BackendOptions::from_env_or_default(),
    }))
}

#[test]
fn every_test_draws_with_the_one_device() {
    let Some((first, _)) = gpu() else { return };
    let other = std::thread::spawn(gpu).join().expect("asked on another thread");
    assert_eq!(Some(first), other.map(|(device, _)| device));
}
