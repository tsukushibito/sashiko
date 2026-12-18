use super::{H, Result, Runtime, W};

pub(super) fn shot(file: &str, data: &[u8]) -> Result<()> {
    let mut png = png::Encoder::new(std::fs::File::create(file)?, W, H);
    png.set_color(png::ColorType::Rgb);
    png.set_depth(png::BitDepth::Eight);
    let mut rgb = Vec::with_capacity((W * H * 3) as usize);
    for pixel in data.as_chunks::<8>().0 {
        for pair in pixel[..6].as_chunks::<2>().0 {
            let c = half::f16::from_le_bytes(*pair).to_f32().max(0.);
            rgb.push((255. * (c / (1. + c)).powf(1. / 2.2)) as u8);
        }
    }
    png.write_header()?.write_image_data(&rgb)?;
    Ok(())
}

pub(super) fn finish(rt: Runtime) -> Result<()> {
    let strict = cfg!(feature = "development-validation");
    if let Some(vk) = rt.as_vulkan() {
        let memory = vk.memory_stats()?;
        println!("VMA bytes={}", memory.vma_allocation_bytes);
        let monitor = vk.validation_monitor();
        drop(rt);
        let report = monitor.report();
        if !report.is_clean()
            || strict
                && (report.core_validation != Some(true)
                    || report.synchronization_validation != Some(true))
        {
            return Err(format!("{report:?}").into());
        }
        return Ok(());
    }
    #[cfg(all(windows, feature = "d3d12"))]
    if let Some(dx) = rt.as_d3d12() {
        let memory = dx.memory_stats()?;
        println!("cached bytes={}", memory.cached_logical_bytes);
        let monitor = dx.validation_monitor();
        drop(rt);
        let r = monitor.snapshot();
        if !r.is_clean()
            || strict
                && !(r.debug_layer_enabled && r.gpu_based_validation_enabled && r.teardown_checked)
        {
            return Err(format!("{r:?}").into());
        }
    }
    Ok(())
}
