//! Conservative per-process memory budget planner for low-RAM Android hosts.
//!
//! This is policy/math only: it does not allocate memory, create Vulkan
//! resources, or make the game fit the device. Inputs must come from Android
//! runtime measurements (MemInfo/ActivityManager) rather than guessed values.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemorySnapshot {
    pub total_ram_bytes: u64,
    pub available_ram_bytes: u64,
    pub app_memory_class_bytes: u64,
    pub large_app_memory_class_bytes: u64,
    pub low_memory_device: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceBudget {
    pub process_cap_bytes: u64,
    pub graphics_bytes: u64,
    pub translated_code_bytes: u64,
    pub asset_cache_bytes: u64,
    pub transient_bytes: u64,
    pub safety_reserve_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BudgetError {
    ZeroTotalRam,
    ZeroAppClass,
    AvailableExceedsTotal,
    InvalidPolicy,
    ArithmeticOverflow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetPolicy {
    /// Fraction of the smaller of app class and available RAM, in basis points.
    pub usable_basis_points: u16,
    /// Bytes retained as an explicit non-allocatable process safety reserve.
    pub safety_reserve_bytes: u64,
    /// Share of the post-reserve cap assigned to graphics, in basis points.
    pub graphics_basis_points: u16,
    pub translated_code_basis_points: u16,
    pub asset_cache_basis_points: u16,
}

impl Default for BudgetPolicy {
    fn default() -> Self {
        Self {
            usable_basis_points: 7_000,
            safety_reserve_bytes: 48 * 1024 * 1024,
            graphics_basis_points: 3_000,
            translated_code_basis_points: 1_000,
            asset_cache_basis_points: 2_000,
        }
    }
}

fn mul_basis(value: u64, basis: u16) -> Result<u64, BudgetError> {
    value.checked_mul(u64::from(basis))
        .map(|v| v / 10_000)
        .ok_or(BudgetError::ArithmeticOverflow)
}

/// Compute a deliberately conservative budget. Graphics, code cache, and
/// assets are hard ceilings, not targets; transient gets the remainder.
pub fn plan_resource_budget(
    snapshot: MemorySnapshot,
    policy: BudgetPolicy,
) -> Result<ResourceBudget, BudgetError> {
    if snapshot.total_ram_bytes == 0 { return Err(BudgetError::ZeroTotalRam); }
    if snapshot.app_memory_class_bytes == 0 { return Err(BudgetError::ZeroAppClass); }
    if snapshot.available_ram_bytes > snapshot.total_ram_bytes {
        return Err(BudgetError::AvailableExceedsTotal);
    }
    if policy.usable_basis_points == 0 || policy.usable_basis_points > 10_000
        || policy.graphics_basis_points > 10_000
        || policy.translated_code_basis_points > 10_000
        || policy.asset_cache_basis_points > 10_000
        || u32::from(policy.graphics_basis_points)
            + u32::from(policy.translated_code_basis_points)
            + u32::from(policy.asset_cache_basis_points) > 10_000
    {
        return Err(BudgetError::InvalidPolicy);
    }

    let class_cap = snapshot.app_memory_class_bytes.min(snapshot.large_app_memory_class_bytes.max(snapshot.app_memory_class_bytes));
    let available_cap = snapshot.available_ram_bytes;
    let raw_cap = class_cap.min(available_cap);
    let mut cap = mul_basis(raw_cap, policy.usable_basis_points)?;
    // Low-memory devices receive an additional conservative reduction.
    if snapshot.low_memory_device { cap = mul_basis(cap, 8_000)?; }
    let safety = policy.safety_reserve_bytes.min(cap);
    let allocatable = cap - safety;

    let graphics = mul_basis(allocatable, policy.graphics_basis_points)?;
    let code = mul_basis(allocatable, policy.translated_code_basis_points)?;
    let assets = mul_basis(allocatable, policy.asset_cache_basis_points)?;
    let transient = allocatable.checked_sub(graphics)
        .and_then(|v| v.checked_sub(code))
        .and_then(|v| v.checked_sub(assets))
        .ok_or(BudgetError::ArithmeticOverflow)?;

    Ok(ResourceBudget {
        process_cap_bytes: cap,
        graphics_bytes: graphics,
        translated_code_bytes: code,
        asset_cache_bytes: assets,
        transient_bytes: transient,
        safety_reserve_bytes: safety,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mib(v: u64) -> u64 { v * 1024 * 1024 }

    #[test]
    fn caps_low_ram_device_and_keeps_safety_reserve() {
        let snapshot = MemorySnapshot {
            total_ram_bytes: mib(2800),
            available_ram_bytes: mib(1300),
            app_memory_class_bytes: mib(128),
            large_app_memory_class_bytes: mib(256),
            low_memory_device: true,
        };
        let b = plan_resource_budget(snapshot, BudgetPolicy::default()).unwrap();
        assert!(b.process_cap_bytes <= mib(128));
        assert_eq!(b.safety_reserve_bytes, mib(48));
        assert_eq!(
            b.graphics_bytes + b.translated_code_bytes + b.asset_cache_bytes
                + b.transient_bytes + b.safety_reserve_bytes,
            b.process_cap_bytes
        );
        assert!(b.graphics_bytes < mib(30));
    }

    #[test]
    fn available_memory_limits_budget_even_on_large_app_class() {
        let snapshot = MemorySnapshot {
            total_ram_bytes: mib(8192),
            available_ram_bytes: mib(300),
            app_memory_class_bytes: mib(512),
            large_app_memory_class_bytes: mib(1024),
            low_memory_device: false,
        };
        let b = plan_resource_budget(snapshot, BudgetPolicy::default()).unwrap();
        assert!(b.process_cap_bytes <= mib(210));
    }

    #[test]
    fn rejects_inconsistent_measurements_and_policy() {
        let mut snapshot = MemorySnapshot {
            total_ram_bytes: mib(1000), available_ram_bytes: mib(100),
            app_memory_class_bytes: mib(128), large_app_memory_class_bytes: mib(256),
            low_memory_device: true,
        };
        snapshot.available_ram_bytes = mib(1001);
        assert_eq!(plan_resource_budget(snapshot, BudgetPolicy::default()), Err(BudgetError::AvailableExceedsTotal));
        snapshot.available_ram_bytes = mib(100);
        let policy = BudgetPolicy { graphics_basis_points: 9000, translated_code_basis_points: 2000, ..BudgetPolicy::default() };
        assert_eq!(plan_resource_budget(snapshot, policy), Err(BudgetError::InvalidPolicy));
    }
}
