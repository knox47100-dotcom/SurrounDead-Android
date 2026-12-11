//! Page-granular protection planning for a mapped PE image.
//! Produces a validated W^X layout only; applying OS page protections is a
//! separate Android runtime responsibility and is not implemented here.

use crate::pe_image::{PeImage, PeSection};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PageAccess {
    pub read: bool,
    pub write: bool,
    pub execute: bool,
}
impl PageAccess {
    fn merge(&mut self, other: Self) { self.read |= other.read; self.write |= other.write; self.execute |= other.execute; }
    pub fn writable_executable(self) -> bool { self.write && self.execute }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PagePlanError {
    ZeroImage,
    InvalidPageSize,
    SectionOutsideImage(String),
    WritableExecutablePage(usize),
    TooManyPages,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageProtectionPlan {
    pub page_size: usize,
    pub image_size: usize,
    pub pages: Vec<PageAccess>,
}
fn section_access(s: &PeSection) -> PageAccess {
    PageAccess { read:s.readable(), write:s.writable(), execute:s.executable() }
}
fn page_span(start: usize, size: usize, page: usize, total: usize) -> Result<std::ops::Range<usize>, PagePlanError> {
    let end=start.checked_add(size).filter(|e| *e<=total).ok_or(PagePlanError::SectionOutsideImage("range".into()))?;
    if size==0 { return Ok(0..0); }
    let first=start/page;
    let last=end.checked_add(page-1).ok_or(PagePlanError::TooManyPages)?/page;
    Ok(first..last)
}
pub fn build_page_protection_plan(image: &PeImage, page_size: usize) -> Result<PageProtectionPlan, PagePlanError> {
    if image.size_of_image==0 { return Err(PagePlanError::ZeroImage); }
    if page_size==0 || !page_size.is_power_of_two() { return Err(PagePlanError::InvalidPageSize); }
    let size=image.size_of_image as usize;
    let count=size.checked_add(page_size-1).ok_or(PagePlanError::TooManyPages)?/page_size;
    if count>1_000_000 { return Err(PagePlanError::TooManyPages); }
    let mut pages=vec![PageAccess::default();count];
    // PE headers are readable but never writable/executable after loading.
    for p in page_span(0,image.size_of_headers as usize,page_size,size).map_err(|_|PagePlanError::SectionOutsideImage("headers".into()))? {
        pages[p].merge(PageAccess{read:true,write:false,execute:false});
    }
    for section in &image.sections {
        let span=page_span(section.virtual_address as usize,section.virtual_size.max(section.raw_size) as usize,page_size,size)
            .map_err(|_|PagePlanError::SectionOutsideImage(section.name.clone()))?;
        let access=section_access(section);
        for p in span { pages[p].merge(access); }
    }
    for (i,p) in pages.iter().enumerate() {
        if p.writable_executable() { return Err(PagePlanError::WritableExecutablePage(i)); }
    }
    Ok(PageProtectionPlan{page_size,image_size:size,pages})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::base_reloc::BaseRelocationReport;
    fn sample() -> PeImage {
        PeImage { preferred_base:0x140000000,mapped_base:0x140000000,entry_point_rva:0x1000,
            size_of_image:0x5000,size_of_headers:0x400,
            sections:vec![
                PeSection{name:".text".into(),virtual_address:0x1000,virtual_size:0x1800,raw_offset:0,raw_size:0x1800,characteristics:0x60000000},
                PeSection{name:".rdata".into(),virtual_address:0x3000,virtual_size:0x1000,raw_offset:0,raw_size:0x1000,characteristics:0x40000040},
                PeSection{name:".data".into(),virtual_address:0x4000,virtual_size:0x1000,raw_offset:0,raw_size:0x1000,characteristics:0xC0000040},
            ],image:vec![0;0x5000],imports:vec![],delay_imports:vec![],runtime_functions:vec![],relocation_report:BaseRelocationReport::default() }
    }
    #[test] fn derives_page_access_from_headers_and_sections() {
        let p=build_page_protection_plan(&sample(),0x1000).unwrap();
        assert_eq!(p.pages.len(),5);
        assert_eq!(p.pages[0],PageAccess{read:true,write:false,execute:false});
        assert_eq!(p.pages[1],PageAccess{read:true,write:false,execute:true});
        assert_eq!(p.pages[3],PageAccess{read:true,write:false,execute:false});
        assert_eq!(p.pages[4],PageAccess{read:true,write:true,execute:false});
    }
    #[test] fn rejects_writable_executable_section() {
        let mut s=sample(); s.sections[0].characteristics|=0x80000000;
        assert_eq!(build_page_protection_plan(&s,0x1000),Err(PagePlanError::WritableExecutablePage(1)));
    }
    #[test] fn rejects_bad_page_sizes_and_out_of_range_sections() {
        assert_eq!(build_page_protection_plan(&sample(),3000),Err(PagePlanError::InvalidPageSize));
        let mut s=sample(); s.sections[0].virtual_address=0x9000;
        assert!(matches!(build_page_protection_plan(&s,0x1000),Err(PagePlanError::SectionOutsideImage(_))));
    }
}
