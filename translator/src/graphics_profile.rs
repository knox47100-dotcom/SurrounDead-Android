//! Capability-driven graphics policy for a future Android renderer.
//!
//! This module selects conservative settings from queried Vulkan/device
//! capabilities and the memory planner. It does not query Vulkan, create
//! images/pipelines, translate DirectX 12, or render the game. The Android
//! host must populate DeviceGraphicsCaps from real runtime queries.
use crate::resource_budget::ResourceBudget;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceGraphicsCaps {
    pub max_image_dimension_2d: u32,
    pub supports_astc_ldr: bool,
    pub supports_etc2: bool,
    pub supports_bc_compression: bool,
    pub supports_dynamic_rendering: bool,
    pub supports_anisotropy: bool,
    pub max_anisotropy_x100: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextureFormat {
    AstcLdr,
    Etc2,
    Rgba8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GraphicsProfile {
    pub render_width: u32,
    pub render_height: u32,
    pub texture_format: TextureFormat,
    pub texture_pool_bytes: u64,
    pub max_texture_dimension: u32,
    pub anisotropy_x100: u16,
    pub use_dynamic_rendering: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphicsProfileError {
    InvalidDisplaySize,
    InvalidDeviceLimit,
    ZeroGraphicsBudget,
}

/// Selects a bounded starting profile. The resolution ladder intentionally
/// favors 960x540 or lower on tight budgets; it is not a performance guarantee.
pub fn plan_graphics_profile(
    display_width: u32,
    display_height: u32,
    caps: DeviceGraphicsCaps,
    budget: ResourceBudget,
) -> Result<GraphicsProfile, GraphicsProfileError> {
    if display_width == 0 || display_height == 0 {
        return Err(GraphicsProfileError::InvalidDisplaySize);
    }
    if caps.max_image_dimension_2d == 0 {
        return Err(GraphicsProfileError::InvalidDeviceLimit);
    }
    if budget.graphics_bytes == 0 {
        return Err(GraphicsProfileError::ZeroGraphicsBudget);
    }

    let mib = 1024u64 * 1024;
    let scale_x100: u32 = if budget.graphics_bytes < 24 * mib {
        50
    } else if budget.graphics_bytes < 40 * mib {
        62
    } else if budget.graphics_bytes < 64 * mib {
        75
    } else {
        100
    };
    let scaled = |v: u32| -> u32 { ((u64::from(v) * u64::from(scale_x100) / 100).max(1)) as u32 };
    let mut width = scaled(display_width);
    let mut height = scaled(display_height);
    let max_dim = caps.max_image_dimension_2d;
    let largest = width.max(height);
    if largest > max_dim {
        width = ((u64::from(width) * u64::from(max_dim)) / u64::from(largest)).max(1) as u32;
        height = ((u64::from(height) * u64::from(max_dim)) / u64::from(largest)).max(1) as u32;
    }
    // Align down to 8 pixels where possible. Never round upward past the
    // device limit; tiny legal extents (< 8) remain unaligned.
    let align_extent = |value: u32| {
        if value >= 8 {
            (value / 8) * 8
        } else {
            value
        }
    };
    width = align_extent(width).min(max_dim).max(1);
    height = align_extent(height).min(max_dim).max(1);

    let texture_format = if caps.supports_astc_ldr {
        TextureFormat::AstcLdr
    } else if caps.supports_etc2 {
        TextureFormat::Etc2
    } else {
        TextureFormat::Rgba8
    };
    let texture_pool_bytes = (budget.graphics_bytes / 2).min(64 * mib);
    let anisotropy_x100 = if caps.supports_anisotropy {
        caps.max_anisotropy_x100.min(400).max(100)
    } else {
        100
    };

    Ok(GraphicsProfile {
        render_width: width,
        render_height: height,
        texture_format,
        texture_pool_bytes,
        max_texture_dimension: max_dim.min(1024),
        anisotropy_x100,
        use_dynamic_rendering: caps.supports_dynamic_rendering,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn budget(graphics: u64) -> ResourceBudget {
        ResourceBudget {
            process_cap_bytes: graphics * 2,
            graphics_bytes: graphics,
            translated_code_bytes: 0,
            asset_cache_bytes: 0,
            transient_bytes: 0,
            safety_reserve_bytes: 0,
        }
    }

    fn caps() -> DeviceGraphicsCaps {
        DeviceGraphicsCaps {
            max_image_dimension_2d: 4096,
            supports_astc_ldr: true,
            supports_etc2: true,
            supports_bc_compression: false,
            supports_dynamic_rendering: true,
            supports_anisotropy: true,
            max_anisotropy_x100: 1600,
        }
    }

    #[test]
    fn tight_budget_selects_half_resolution_and_caps_texture_pool() {
        let p = plan_graphics_profile(1920, 1080, caps(), budget(20 * 1024 * 1024)).unwrap();
        assert_eq!((p.render_width, p.render_height), (960, 536));
        assert_eq!(p.texture_pool_bytes, 10 * 1024 * 1024);
        assert_eq!(p.texture_format, TextureFormat::AstcLdr);
        assert_eq!(p.anisotropy_x100, 400);
    }

    #[test]
    fn falls_back_to_etc2_then_uncompressed_rgba() {
        let mut c = caps();
        c.supports_astc_ldr = false;
        assert_eq!(
            plan_graphics_profile(1280, 720, c, budget(32 * 1024 * 1024))
                .unwrap()
                .texture_format,
            TextureFormat::Etc2
        );
        c.supports_etc2 = false;
        assert_eq!(
            plan_graphics_profile(1280, 720, c, budget(32 * 1024 * 1024))
                .unwrap()
                .texture_format,
            TextureFormat::Rgba8
        );
    }

    #[test]
    fn clamps_render_extent_to_device_limit() {
        let mut c = caps();
        c.max_image_dimension_2d = 512;
        let p = plan_graphics_profile(1920, 1080, c, budget(80 * 1024 * 1024)).unwrap();
        assert!(p.render_width <= 512 && p.render_height <= 512);
    }

    #[test]
    fn alignment_never_exceeds_small_device_limit() {
        let mut c = caps();
        c.max_image_dimension_2d = 7;
        let p = plan_graphics_profile(1920, 1080, c, budget(80 * 1024 * 1024)).unwrap();
        assert!(p.render_width <= 7);
        assert!(p.render_height <= 7);
        assert!(p.render_width > 0 && p.render_height > 0);
    }

    #[test]
    fn rejects_invalid_inputs() {
        assert_eq!(
            plan_graphics_profile(0, 720, caps(), budget(10)),
            Err(GraphicsProfileError::InvalidDisplaySize)
        );
        let mut c = caps();
        c.max_image_dimension_2d = 0;
        assert_eq!(
            plan_graphics_profile(1280, 720, c, budget(10)),
            Err(GraphicsProfileError::InvalidDeviceLimit)
        );
        assert_eq!(
            plan_graphics_profile(1280, 720, caps(), budget(0)),
            Err(GraphicsProfileError::ZeroGraphicsBudget)
        );
    }
}
