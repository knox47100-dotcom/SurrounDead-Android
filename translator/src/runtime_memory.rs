//! Native host virtual-memory region for a mapped PE image.
//! This allocates ordinary Android/Linux process memory only. It does not
//! execute guest code, provide Win32 services, or create an x64 compatibility
//! environment. Callers must map/relocate the PE at this region's base before
//! copying it, then apply the validated W^X page plan.

use crate::page_plan::{PageAccess, PageProtectionPlan};
use std::ffi::c_void;
use std::ptr::NonNull;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeMemoryError {
    ZeroSize,
    InvalidPageSize,
    HostPageSizeMismatch { requested: usize, host: usize },
    SizeOverflow,
    AllocationFailed(i32),
    ImageTooLarge { image: usize, region: usize },
    ProtectionPlanMismatch,
    ProtectionFailed { offset: usize, error: i32 },
    AddressOutsideImage,
}

pub fn host_page_size() -> Result<usize, RuntimeMemoryError> {
    let value = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if value <= 0 {
        return Err(RuntimeMemoryError::InvalidPageSize);
    }
    Ok(value as usize)
}

/// Owns one anonymous process-memory mapping. The mapping is released on Drop.
pub struct RuntimeRegion {
    base: NonNull<u8>,
    logical_size: usize,
    mapped_size: usize,
    page_size: usize,
}

impl std::fmt::Debug for RuntimeRegion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RuntimeRegion")
            .field("base", &(self.base.as_ptr() as usize))
            .field("logical_size", &self.logical_size)
            .field("mapped_size", &self.mapped_size)
            .field("page_size", &self.page_size)
            .finish()
    }
}

impl RuntimeRegion {
    /// Reserve RW anonymous memory. The returned address is the actual base to
    /// pass to the PE mapper so DIR64/HIGHLOW relocations use the right delta.
    pub fn reserve(image_size: usize, page_size: usize) -> Result<Self, RuntimeMemoryError> {
        if image_size == 0 {
            return Err(RuntimeMemoryError::ZeroSize);
        }
        if page_size == 0 || !page_size.is_power_of_two() {
            return Err(RuntimeMemoryError::InvalidPageSize);
        }
        let host = host_page_size()?;
        if page_size != host {
            return Err(RuntimeMemoryError::HostPageSizeMismatch {
                requested: page_size,
                host,
            });
        }
        let mapped_size = image_size
            .checked_add(page_size - 1)
            .ok_or(RuntimeMemoryError::SizeOverflow)?
            & !(page_size - 1);
        let raw = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                mapped_size,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            )
        };
        if raw == libc::MAP_FAILED {
            return Err(RuntimeMemoryError::AllocationFailed(
                std::io::Error::last_os_error().raw_os_error().unwrap_or(-1),
            ));
        }
        let base =
            NonNull::new(raw.cast::<u8>()).ok_or(RuntimeMemoryError::AllocationFailed(-1))?;
        Ok(Self {
            base,
            logical_size: image_size,
            mapped_size,
            page_size,
        })
    }

    pub fn base_address(&self) -> u64 {
        self.base.as_ptr() as usize as u64
    }
    pub fn image_size(&self) -> usize {
        self.logical_size
    }
    pub fn mapped_size(&self) -> usize {
        self.mapped_size
    }
    pub fn page_size(&self) -> usize {
        self.page_size
    }

    /// Copy an already mapped/relocated flat PE image into the reserved region.
    pub fn populate(&mut self, image: &[u8]) -> Result<(), RuntimeMemoryError> {
        if image.len() > self.logical_size {
            return Err(RuntimeMemoryError::ImageTooLarge {
                image: image.len(),
                region: self.logical_size,
            });
        }
        unsafe {
            std::ptr::copy_nonoverlapping(image.as_ptr(), self.base.as_ptr(), image.len());
        }
        Ok(())
    }

    /// Apply a previously validated page plan. Adjacent pages with identical
    /// access are coalesced into one mprotect call. W+X is rejected again here.
    pub fn apply_protection_plan(
        &mut self,
        plan: &PageProtectionPlan,
    ) -> Result<(), RuntimeMemoryError> {
        let expected_pages = self.mapped_size / self.page_size;
        if plan.image_size != self.logical_size
            || plan.page_size != self.page_size
            || plan.pages.len() != expected_pages
        {
            return Err(RuntimeMemoryError::ProtectionPlanMismatch);
        }
        let mut start = 0usize;
        while start < plan.pages.len() {
            let access = plan.pages[start];
            if access.writable_executable() {
                return Err(RuntimeMemoryError::ProtectionPlanMismatch);
            }
            let mut end = start + 1;
            while end < plan.pages.len() && plan.pages[end] == access {
                end += 1;
            }
            let mut flags = 0;
            if access.read {
                flags |= libc::PROT_READ;
            }
            if access.write {
                flags |= libc::PROT_WRITE;
            }
            if access.execute {
                flags |= libc::PROT_EXEC;
            }
            let offset = start * self.page_size;
            let length = (end - start) * self.page_size;
            let address = unsafe { self.base.as_ptr().add(offset).cast::<c_void>() };
            let result = unsafe { libc::mprotect(address, length, flags) };
            if result != 0 {
                return Err(RuntimeMemoryError::ProtectionFailed {
                    offset,
                    error: std::io::Error::last_os_error().raw_os_error().unwrap_or(-1),
                });
            }
            start = end;
        }
        Ok(())
    }

    pub fn address_at_rva(&self, rva: usize) -> Result<u64, RuntimeMemoryError> {
        if rva >= self.logical_size {
            return Err(RuntimeMemoryError::AddressOutsideImage);
        }
        Ok(self.base_address() + rva as u64)
    }

    /// Restore RW access before teardown/reuse; normally not needed because
    /// munmap releases the complete mapping on Drop.
    pub fn make_writable(&mut self) -> Result<(), RuntimeMemoryError> {
        let result = unsafe {
            libc::mprotect(
                self.base.as_ptr().cast::<c_void>(),
                self.mapped_size,
                libc::PROT_READ | libc::PROT_WRITE,
            )
        };
        if result != 0 {
            return Err(RuntimeMemoryError::ProtectionFailed {
                offset: 0,
                error: std::io::Error::last_os_error().raw_os_error().unwrap_or(-1),
            });
        }
        Ok(())
    }
}

impl Drop for RuntimeRegion {
    fn drop(&mut self) {
        unsafe {
            libc::munmap(self.base.as_ptr().cast::<c_void>(), self.mapped_size);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserves_populates_and_bounds_checks_native_region() {
        let page = host_page_size().unwrap();
        let mut region = RuntimeRegion::reserve(page + 17, page).unwrap();
        assert_eq!(region.mapped_size(), page * 2);
        assert_eq!(region.image_size(), page + 17);
        let data = [1u8, 2, 3, 4];
        region.populate(&data).unwrap();
        let ptr = region.base.as_ptr();
        assert_eq!(unsafe { std::slice::from_raw_parts(ptr, 4) }, &data);
        assert_eq!(region.address_at_rva(0), Ok(region.base_address()));
        assert_eq!(
            region.address_at_rva(page + 17),
            Err(RuntimeMemoryError::AddressOutsideImage)
        );
        assert!(matches!(
            region.populate(&vec![0; page + 18]),
            Err(RuntimeMemoryError::ImageTooLarge { .. })
        ));
    }

    #[test]
    fn applies_a_valid_read_only_and_writable_page_plan() {
        let page = host_page_size().unwrap();
        let mut region = RuntimeRegion::reserve(page * 2, page).unwrap();
        let plan = PageProtectionPlan {
            page_size: page,
            image_size: page * 2,
            pages: vec![
                PageAccess {
                    read: true,
                    write: false,
                    execute: false,
                },
                PageAccess {
                    read: true,
                    write: true,
                    execute: false,
                },
            ],
        };
        region.apply_protection_plan(&plan).unwrap();
        // Restore RW before the test's mapping is dropped.
        region.make_writable().unwrap();
    }

    #[test]
    fn rejects_mismatched_and_writable_executable_plans() {
        let page = host_page_size().unwrap();
        let mut region = RuntimeRegion::reserve(page, page).unwrap();
        let bad = PageProtectionPlan {
            page_size: page,
            image_size: page,
            pages: vec![PageAccess {
                read: true,
                write: true,
                execute: true,
            }],
        };
        assert_eq!(
            region.apply_protection_plan(&bad),
            Err(RuntimeMemoryError::ProtectionPlanMismatch)
        );
        let wrong_size = PageProtectionPlan {
            image_size: page * 2,
            ..bad
        };
        assert_eq!(
            region.apply_protection_plan(&wrong_size),
            Err(RuntimeMemoryError::ProtectionPlanMismatch)
        );
    }
}
