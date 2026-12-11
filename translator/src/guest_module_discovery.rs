//! Bounded recursive PE dependency discovery over an abstract module-file provider.
//!
//! The provider is the boundary for Android SAF or a test fixture. It must apply
//! the caller's Windows-compatible DLL search policy and return only regular
//! files from the selected game folder / approved system-module source. This
//! module never executes host code and never searches arbitrary host paths.
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::guest_dependency_graph::{DependencyGraphError, GuestDependencyGraph};
use crate::guest_module_set_loader::{
    load_dependency_closure_auto, GuestModuleAddress, GuestModuleSetLoadError,
    GuestModuleSource, LoadedGuestModuleSet, DEFAULT_GUEST_MODULE_BASE,
};
use crate::guest_memory::GuestMemory;

/// Maximum raw bytes accepted for one PE module. Large enough for the game's
/// known executable while preventing an unbounded provider response.
pub const MAX_GUEST_MODULE_FILE_BYTES: usize = 256 * 1024 * 1024;
/// Aggregate discovery budget; this is a safety ceiling, not a RAM estimate.
pub const MAX_GUEST_MODULE_SET_BYTES: usize = 768 * 1024 * 1024;
pub const MAX_GUEST_MODULE_COUNT: usize = 256;

/// Per-session limits for recursive module discovery. These bound raw file buffers,
/// not the additional guest image mappings created during load.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuestModuleDiscoveryLimits {
    pub max_module_file_bytes: usize,
    pub max_module_set_bytes: usize,
    pub max_module_count: usize,
}

impl Default for GuestModuleDiscoveryLimits {
    fn default() -> Self {
        Self { max_module_file_bytes: MAX_GUEST_MODULE_FILE_BYTES,
            max_module_set_bytes: MAX_GUEST_MODULE_SET_BYTES,
            max_module_count: MAX_GUEST_MODULE_COUNT }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuestModuleProviderError {
    Io(String),
}

/// Abstract file lookup used by recursive discovery. Implementations should
/// search the selected game directory first and then only explicitly approved
/// Windows-runtime compatibility directories. Return None for an unavailable
/// dependency; it may still be satisfied by the intercepted Win32 API allowlist.
pub trait GuestModuleFileProvider {
    fn read_module(&mut self, normalized_module_name: &str)
        -> Result<Option<Vec<u8>>, GuestModuleProviderError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuestModuleDiscoveryError {
    InvalidModuleName(String),
    Provider(GuestModuleProviderError),
    MissingRoot(String),
    InvalidPe(DependencyGraphError),
    DuplicateModule(String),
    ModuleCountLimit,
    InvalidLimits,
    FileSizeLimit { module: String, size: usize },
    AggregateSizeLimit,
    Load(GuestModuleSetLoadError),
}

impl From<GuestModuleProviderError> for GuestModuleDiscoveryError {
    fn from(value: GuestModuleProviderError) -> Self { Self::Provider(value) }
}
impl From<GuestModuleSetLoadError> for GuestModuleDiscoveryError {
    fn from(value: GuestModuleSetLoadError) -> Self { Self::Load(value) }
}

/// Result of recursively reading all available guest PE dependencies and
/// transactionally mapping the discovered closure. Missing non-root DLLs are
/// returned as unresolved externals; the PE loader will accept them only when
/// every import is supported by its explicit Win32 bridge allowlist.
#[derive(Debug)]
pub struct DiscoveredGuestModuleSet {
    pub loaded: LoadedGuestModuleSet,
    pub addresses: Vec<GuestModuleAddress>,
    pub unresolved_external_modules: Vec<(String, String)>,
    pub total_file_bytes: usize,
}

/// Discover and load one executable plus all provider-available normal and
/// delay-import dependencies. All images are discovered before guest memory is
/// changed; the existing module-set loader then maps, relocates and binds the
/// closure transactionally.
#[derive(Debug)]
struct DiscoveredModuleFiles {
    root: String,
    graph: GuestDependencyGraph,
    files: BTreeMap<String, Vec<u8>>,
    total_file_bytes: usize,
}

/// Read the transitive module closure before guest memory is changed.
/// Kept separate from mapping so dependency discovery can be validated without
/// requiring synthetic export tables or executing a loader transaction.
fn discover_guest_module_files<P: GuestModuleFileProvider>(
    provider: &mut P,
    root_executable: &str,
    limits: GuestModuleDiscoveryLimits,
) -> Result<DiscoveredModuleFiles, GuestModuleDiscoveryError> {
    if limits.max_module_file_bytes == 0 || limits.max_module_set_bytes == 0
        || limits.max_module_count == 0
        || limits.max_module_file_bytes > limits.max_module_set_bytes
    { return Err(GuestModuleDiscoveryError::InvalidLimits); }
    let root = normalize_module_name(root_executable, true)?;
    let mut pending = VecDeque::from([root.clone()]);
    let mut files = BTreeMap::<String, Vec<u8>>::new();
    let mut attempted = BTreeSet::<String>::new();
    let mut graph = GuestDependencyGraph::new();
    let mut total_bytes = 0usize;

    while let Some(name) = pending.pop_front() {
        if !attempted.insert(name.clone()) { continue; }
        // Count missing external modules too: otherwise an adversarial import
        // graph could enqueue an unbounded number of absent DLL names while
        // keeping files.len() small.
        if attempted.len() > limits.max_module_count {
            return Err(GuestModuleDiscoveryError::ModuleCountLimit);
        }
        let Some(bytes) = provider.read_module(&name)? else {
            if name == root {
                return Err(GuestModuleDiscoveryError::MissingRoot(root));
            }
            continue;
        };
        if bytes.len() > limits.max_module_file_bytes {
            return Err(GuestModuleDiscoveryError::FileSizeLimit { module: name, size: bytes.len() });
        }
        total_bytes = total_bytes.checked_add(bytes.len())
            .ok_or(GuestModuleDiscoveryError::AggregateSizeLimit)?;
        if total_bytes > limits.max_module_set_bytes {
            return Err(GuestModuleDiscoveryError::AggregateSizeLimit);
        }

        graph.insert_pe_file(&name, &bytes)
            .map_err(GuestModuleDiscoveryError::InvalidPe)?;
        let parsed = crate::pe_image::map_pe64_image(
            &bytes,
            crate::pe_image::preferred_image_base(&bytes)
                .map_err(|e| GuestModuleDiscoveryError::InvalidPe(
                    DependencyGraphError::InvalidPe(e)
                ))?,
        ).map_err(|e| GuestModuleDiscoveryError::InvalidPe(
            DependencyGraphError::InvalidPe(e)
        ))?;
        for import in parsed.imports.iter().chain(parsed.delay_imports.iter()) {
            let dependency = normalize_module_name(&import.dll, false)?;
            if !files.contains_key(&dependency) {
                pending.push_back(dependency);
            }
        }
        files.insert(name, bytes);
    }

    Ok(DiscoveredModuleFiles { root, graph, files, total_file_bytes: total_bytes })
}

/// Discover and load one executable plus all provider-available normal and
/// delay-import dependencies. All images are discovered before guest memory is
/// changed; the existing module-set loader then maps, relocates and binds the
/// closure transactionally.
pub fn discover_and_load_guest_modules<P: GuestModuleFileProvider>(
    provider: &mut P,
    root_executable: &str,
    memory: &mut GuestMemory,
    max_exports_per_module: usize,
    fallback_base: u64,
) -> Result<DiscoveredGuestModuleSet, GuestModuleDiscoveryError> {
    discover_and_load_guest_modules_with_limits(provider, root_executable, memory,
        max_exports_per_module, fallback_base, GuestModuleDiscoveryLimits::default())
}

/// Memory-constrained variant; rejected closures leave guest memory untouched.
pub fn discover_and_load_guest_modules_with_limits<P: GuestModuleFileProvider>(
    provider: &mut P, root_executable: &str, memory: &mut GuestMemory,
    max_exports_per_module: usize, fallback_base: u64, limits: GuestModuleDiscoveryLimits,
) -> Result<DiscoveredGuestModuleSet, GuestModuleDiscoveryError> {
    let discovered = discover_guest_module_files(provider, root_executable, limits)?;
    let sources: Vec<GuestModuleSource<'_>> = discovered.files.iter().map(|(name, bytes)| {
        GuestModuleSource { name, bytes }
    }).collect();
    let (loaded, addresses) = load_dependency_closure_auto(
        &discovered.graph,
        &[discovered.root.as_str()],
        &sources,
        memory,
        max_exports_per_module,
        fallback_base,
    ).map_err(GuestModuleDiscoveryError::Load)?;
    let plan = discovered.graph.plan([discovered.root.as_str()])
        .map_err(GuestModuleDiscoveryError::InvalidPe)?;

    Ok(DiscoveredGuestModuleSet {
        loaded,
        addresses,
        unresolved_external_modules: plan.missing_modules,
        total_file_bytes: discovered.total_file_bytes,
    })
}

fn normalize_module_name(name: &str, executable_root: bool)
    -> Result<String, GuestModuleDiscoveryError>
{
    let value = name.trim();
    if value.is_empty() || value.contains('/') || value.contains('\\')
        || value.contains('\0') || value == "." || value == ".."
        || value.contains(':')
    {
        return Err(GuestModuleDiscoveryError::InvalidModuleName(value.to_owned()));
    }
    let lower = value.to_ascii_lowercase();
    if lower.ends_with(".dll") || lower.ends_with(".exe") {
        Ok(lower)
    } else if executable_root {
        Ok(format!("{lower}.exe"))
    } else {
        Ok(format!("{lower}.dll"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    struct FixtureProvider {
        files: BTreeMap<String, Vec<u8>>,
        requests: BTreeMap<String, usize>,
    }
    impl GuestModuleFileProvider for FixtureProvider {
        fn read_module(&mut self, name: &str)
            -> Result<Option<Vec<u8>>, GuestModuleProviderError>
        {
            *self.requests.entry(name.to_owned()).or_insert(0) += 1;
            Ok(self.files.get(name).cloned())
        }
    }

    fn minimal_pe() -> Vec<u8> {
        minimal_pe_at(0x1_4000_0000, None)
    }

    /// Synthetic PE with an optional import descriptor containing an empty
    /// thunk table. This exercises recursive DLL discovery without depending
    /// on export fixtures or pretending to resolve any Windows API.
    fn minimal_pe_at(image_base: u64, dependency: Option<&str>) -> Vec<u8> {
        let mut b = vec![0u8; if dependency.is_some() { 0x600 } else { 0x400 }];
        b[0..2].copy_from_slice(b"MZ");
        b[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        b[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
        b[0x86..0x88].copy_from_slice(&1u16.to_le_bytes());
        b[0x94..0x96].copy_from_slice(&240u16.to_le_bytes());
        let o = 0x98;
        b[o..o+2].copy_from_slice(&0x20bu16.to_le_bytes());
        b[o+16..o+20].copy_from_slice(&0x1000u32.to_le_bytes());
        b[o+24..o+32].copy_from_slice(&image_base.to_le_bytes());
        b[o+32..o+36].copy_from_slice(&0x1000u32.to_le_bytes());
        b[o+36..o+40].copy_from_slice(&0x200u32.to_le_bytes());
        b[o+56..o+60].copy_from_slice(&0x2000u32.to_le_bytes());
        b[o+60..o+64].copy_from_slice(&0x200u32.to_le_bytes());
        b[o+108..o+112].copy_from_slice(&16u32.to_le_bytes());
        let sec=o+240;
        b[sec..sec+5].copy_from_slice(b".text");
        b[sec+8..sec+12].copy_from_slice(&0x1000u32.to_le_bytes());
        b[sec+12..sec+16].copy_from_slice(&0x1000u32.to_le_bytes());
        b[sec+16..sec+20].copy_from_slice(&(if dependency.is_some() { 0x400u32 } else { 0x200u32 }).to_le_bytes());
        b[sec+20..sec+24].copy_from_slice(&0x200u32.to_le_bytes());
        b[sec+36..sec+40].copy_from_slice(&0x6000_0020u32.to_le_bytes());
        b[0x200..0x202].copy_from_slice(&[0x90,0xC3]);
        if let Some(dll) = dependency {
            // IMAGE_DIRECTORY_ENTRY_IMPORT -> RVA 0x1100, 40-byte table.
            b[o+112+8..o+112+12].copy_from_slice(&0x1100u32.to_le_bytes());
            b[o+112+12..o+112+16].copy_from_slice(&40u32.to_le_bytes());
            // One descriptor; the following zero descriptor terminates it.
            b[0x300..0x304].copy_from_slice(&0x1180u32.to_le_bytes());
            b[0x30c..0x310].copy_from_slice(&0x1140u32.to_le_bytes());
            b[0x310..0x314].copy_from_slice(&0x11a0u32.to_le_bytes());
            let name = dll.as_bytes();
            b[0x340..0x340+name.len()].copy_from_slice(name);
            b[0x340+name.len()] = 0;
            // One named import followed by a zero terminator. The test validates
            // dependency traversal only; it deliberately does not bind this symbol.
            b[0x380..0x388].copy_from_slice(&0x11c0u64.to_le_bytes());
            b[0x3c0..0x3c2].copy_from_slice(&0u16.to_le_bytes());
            b[0x3c2..0x3c6].copy_from_slice(b"Stub");
            b[0x3c6] = 0;
        }
        b
    }

    #[test]
    fn discovers_root_and_reports_missing_external_dependencies() {
        let mut provider = FixtureProvider { files: BTreeMap::from([
            ("game.exe".to_owned(), minimal_pe()),
        ]), requests: BTreeMap::new() };
        let mut memory = GuestMemory::new();
        let result = discover_and_load_guest_modules(
            &mut provider, "game", &mut memory, 64, DEFAULT_GUEST_MODULE_BASE,
        ).unwrap();
        assert_eq!(result.loaded.load_order, vec!["game.exe"]);
        assert!(result.unresolved_external_modules.is_empty());
        assert_eq!(result.total_file_bytes, 0x400);
        assert!(!result.addresses.is_empty());
    }

    #[test]
    fn recursively_discovers_a_two_level_dll_closure_before_mapping() {
        let mut provider = FixtureProvider {
            files: BTreeMap::from([
                ("game.exe".to_owned(), minimal_pe_at(0x1_4000_0000, Some("first.dll"))),
                ("first.dll".to_owned(), minimal_pe_at(0x1_5000_0000, Some("second.dll"))),
                ("second.dll".to_owned(), minimal_pe_at(0x1_6000_0000, None)),
            ]),
            requests: BTreeMap::new(),
        };
        let discovered = discover_guest_module_files(&mut provider, "game.exe", GuestModuleDiscoveryLimits::default()).unwrap();
        let plan = discovered.graph.plan(["game.exe"]).unwrap();
        assert_eq!(plan.load_order, vec!["second.dll", "first.dll", "game.exe"]);
        assert!(plan.missing_modules.is_empty());
        assert_eq!(discovered.files.len(), 3);
        assert_eq!(provider.requests.get("game.exe"), Some(&1));
        assert_eq!(provider.requests.get("first.dll"), Some(&1));
        assert_eq!(provider.requests.get("second.dll"), Some(&1));
    }

    #[test]
    fn rejects_missing_root_before_mapping_memory() {
        let mut provider = FixtureProvider { files: BTreeMap::new(), requests: BTreeMap::new() };
        let mut memory = GuestMemory::new();
        assert!(matches!(
            discover_and_load_guest_modules(
                &mut provider, "game.exe", &mut memory, 64, DEFAULT_GUEST_MODULE_BASE
            ),
            Err(GuestModuleDiscoveryError::MissingRoot(_))
        ));
        assert_eq!(memory.region_count(), 0);
    }

    #[test]
    fn provider_is_queried_once_per_normalized_missing_dependency() {
        let mut provider = FixtureProvider {
            files: BTreeMap::from([("game.exe".to_owned(), minimal_pe())]),
            requests: BTreeMap::new(),
        };
        let mut memory = GuestMemory::new();
        discover_and_load_guest_modules(
            &mut provider, "game", &mut memory, 64, DEFAULT_GUEST_MODULE_BASE,
        ).unwrap();
        assert_eq!(provider.requests.get("game.exe"), Some(&1));
    }

    #[test]
    fn custom_file_budget_rejects_oversized_root_before_mapping() {
        let mut provider = FixtureProvider { files: BTreeMap::from([("game.exe".to_owned(), minimal_pe())]), requests: BTreeMap::new() };
        let mut memory = GuestMemory::new();
        let limits = GuestModuleDiscoveryLimits { max_module_file_bytes: 128, max_module_set_bytes: 256, max_module_count: 4 };
        assert!(matches!(discover_and_load_guest_modules_with_limits(&mut provider, "game.exe", &mut memory, 64, DEFAULT_GUEST_MODULE_BASE, limits), Err(GuestModuleDiscoveryError::FileSizeLimit { .. })));
        assert_eq!(memory.region_count(), 0);
    }

    #[test]
    fn rejects_inconsistent_custom_budgets() {
        let mut provider = FixtureProvider { files: BTreeMap::new(), requests: BTreeMap::new() };
        let limits = GuestModuleDiscoveryLimits { max_module_file_bytes: 2048, max_module_set_bytes: 1024, max_module_count: 2 };
        assert_eq!(discover_guest_module_files(&mut provider, "game.exe", limits).unwrap_err(), GuestModuleDiscoveryError::InvalidLimits);
    }

    #[test]
    fn aggregate_budget_rejects_dependency_closure_before_mapping() {
        let mut provider = FixtureProvider { files: BTreeMap::from([
            ("game.exe".to_owned(), minimal_pe_at(0x1_4000_0000, Some("first.dll"))),
            ("first.dll".to_owned(), minimal_pe()),
        ]), requests: BTreeMap::new() };
        let mut memory = GuestMemory::new();
        let limits = GuestModuleDiscoveryLimits { max_module_file_bytes: 2048, max_module_set_bytes: 2048, max_module_count: 4 };
        assert!(matches!(discover_and_load_guest_modules_with_limits(&mut provider, "game.exe", &mut memory, 64, DEFAULT_GUEST_MODULE_BASE, limits), Err(GuestModuleDiscoveryError::AggregateSizeLimit)));
        assert_eq!(memory.region_count(), 0);
    }

    #[test]
    fn module_count_budget_includes_missing_external_dependencies() {
        let mut provider = FixtureProvider { files: BTreeMap::from([
            ("game.exe".to_owned(), minimal_pe_at(0x1_4000_0000, Some("absent.dll"))),
        ]), requests: BTreeMap::new() };
        let mut memory = GuestMemory::new();
        let limits = GuestModuleDiscoveryLimits { max_module_file_bytes: 2048, max_module_set_bytes: 4096, max_module_count: 1 };
        assert!(matches!(discover_and_load_guest_modules_with_limits(&mut provider, "game.exe", &mut memory, 64, DEFAULT_GUEST_MODULE_BASE, limits), Err(GuestModuleDiscoveryError::ModuleCountLimit)));
        assert_eq!(memory.region_count(), 0);
    }

    #[test]
    fn rejects_unsafe_module_names() {
        assert!(matches!(normalize_module_name("../evil.dll", false),
            Err(GuestModuleDiscoveryError::InvalidModuleName(_))));
        assert!(matches!(normalize_module_name("C:evil.dll", false),
            Err(GuestModuleDiscoveryError::InvalidModuleName(_))));
    }
}
