//! Deterministic dependency-closure planner for the guest PE/DLL loader.
//!
//! This plans the recursive module set before any image is mapped. It deliberately
//! separates discovery from loading: Windows DLL cycles are reported as SCC-like
//! back-edges and must be handled by a future map-all-then-bind-all transaction.
use std::collections::{BTreeMap, BTreeSet};

use crate::pe_image::{map_pe64_image, preferred_image_base, PeImageError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DependencyGraphError {
    InvalidModuleName(String),
    DuplicateModule(String),
    EmptyRoots,
    InvalidPe(PeImageError),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DependencyPlan {
    /// Dependency-first order for acyclic edges. Cyclic groups are still included;
    /// their members must be mapped before their IATs are bound.
    pub load_order: Vec<String>,
    /// Edges that close a DFS cycle, retained for diagnostics and two-phase binding.
    pub cycle_edges: Vec<(String, String)>,
    /// Dependencies referenced by reachable modules but absent from the inventory.
    pub missing_modules: Vec<(String, String)>,
    /// Reachable modules, in deterministic lexical order.
    pub reachable_modules: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct GuestDependencyGraph {
    modules: BTreeMap<String, Vec<String>>,
}

impl GuestDependencyGraph {
    pub fn new() -> Self { Self::default() }

    /// Add one discovered PE image and its normal/delay-import DLL names.
    /// Duplicate dependency names are collapsed after normalization.
    pub fn insert<I, S>(&mut self, module: &str, dependencies: I) -> Result<(), DependencyGraphError>
    where I: IntoIterator<Item = S>, S: AsRef<str> {
        let key = normalize_name(module)?;
        if self.modules.contains_key(&key) {
            return Err(DependencyGraphError::DuplicateModule(key));
        }
        let mut deps = BTreeSet::new();
        for dependency in dependencies {
            deps.insert(normalize_name(dependency.as_ref())?);
        }
        self.modules.insert(key, deps.into_iter().collect());
        Ok(())
    }

    /// Parse a real AMD64 PE file and add its normal plus delay-import DLLs.
    /// The preferred image base is used only for metadata parsing; no guest memory
    /// is modified and no image is executed.
    pub fn insert_pe_file(&mut self, module: &str, file: &[u8]) -> Result<(), DependencyGraphError> {
        let preferred = preferred_image_base(file)
            .map_err(DependencyGraphError::InvalidPe)?;
        let image = map_pe64_image(file, preferred)
            .map_err(DependencyGraphError::InvalidPe)?;
        let dependencies = image.imports.iter()
            .chain(image.delay_imports.iter())
            .map(|import| import.dll.as_str())
            .collect::<BTreeSet<_>>();
        self.insert(module, dependencies)
    }

    pub fn contains(&self, module: &str) -> bool {
        normalize_name(module).ok().map_or(false, |key| self.modules.contains_key(&key))
    }

    pub fn module_count(&self) -> usize { self.modules.len() }

    /// Resolve the transitive dependency closure from one or more executable roots.
    /// Missing imports are reported rather than silently skipped; cycles do not
    /// abort discovery because PE images in a cycle can be mapped before binding.
    pub fn plan<I, S>(&self, roots: I) -> Result<DependencyPlan, DependencyGraphError>
    where I: IntoIterator<Item = S>, S: AsRef<str> {
        let mut normalized_roots = BTreeSet::new();
        for root in roots {
            let raw = root.as_ref().trim();
            let explicit_extension = raw.rsplit_once('.').map_or(false, |(_, ext)| ext.eq_ignore_ascii_case("dll") || ext.eq_ignore_ascii_case("exe"));
            let normalized = normalize_name(raw)?;
            let resolved = if !explicit_extension {
                let exe = format!("{}.exe", raw.to_ascii_lowercase());
                if self.modules.contains_key(&exe) { exe } else { normalized }
            } else { normalized };
            normalized_roots.insert(resolved);
        }
        if normalized_roots.is_empty() { return Err(DependencyGraphError::EmptyRoots); }

        let mut state = BTreeMap::<String, u8>::new(); // 1 = visiting, 2 = complete
        let mut plan = DependencyPlan::default();
        let mut missing = BTreeSet::new();
        let mut cycles = BTreeSet::new();

        fn visit(
            name: &str,
            graph: &GuestDependencyGraph,
            state: &mut BTreeMap<String, u8>,
            ordered: &mut Vec<String>,
            missing: &mut BTreeSet<(String, String)>,
            cycles: &mut BTreeSet<(String, String)>,
        ) {
            match state.get(name).copied() {
                Some(2) => return,
                Some(1) => return,
                _ => {}
            }
            state.insert(name.to_owned(), 1);
            if let Some(deps) = graph.modules.get(name) {
                for dep in deps {
                    if !graph.modules.contains_key(dep) {
                        missing.insert((name.to_owned(), dep.clone()));
                        continue;
                    }
                    if state.get(dep).copied() == Some(1) {
                        cycles.insert((name.to_owned(), dep.clone()));
                        continue;
                    }
                    visit(dep, graph, state, ordered, missing, cycles);
                }
            }
            state.insert(name.to_owned(), 2);
            ordered.push(name.to_owned());
        }

        for root in normalized_roots {
            if !self.modules.contains_key(&root) {
                missing.insert(("<root>".to_owned(), root));
                continue;
            }
            visit(&root, self, &mut state, &mut plan.load_order, &mut missing, &mut cycles);
        }
        plan.reachable_modules = state.keys().cloned().collect();
        plan.cycle_edges = cycles.into_iter().collect();
        plan.missing_modules = missing.into_iter().collect();
        Ok(plan)
    }
}

fn normalize_name(name: &str) -> Result<String, DependencyGraphError> {
    let value = name.trim();
    if value.is_empty() || value.contains('/') || value.contains('\\') || value.contains('\0') {
        return Err(DependencyGraphError::InvalidModuleName(value.to_owned()));
    }
    let lower = value.to_ascii_lowercase();
    let normalized = if lower.rsplit_once('.').map_or(false, |(_, ext)| ext == "dll" || ext == "exe") {
        lower
    } else {
        format!("{lower}.dll")
    };
    Ok(normalized)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_transitive_dependencies_in_dependency_first_order() {
        let mut graph = GuestDependencyGraph::new();
        graph.insert("SurrounDead.exe", ["Game.dll", "KERNEL32.dll"]).unwrap();
        graph.insert("Game.dll", ["Engine.dll"]).unwrap();
        graph.insert("Engine.dll", ["kernelbase.dll"]).unwrap();
        graph.insert("kernelbase.dll", std::iter::empty::<&str>()).unwrap();
        graph.insert("kernel32.dll", std::iter::empty::<&str>()).unwrap();
        let plan = graph.plan(["surroundead"]).unwrap();
        assert_eq!(plan.missing_modules, Vec::<(String, String)>::new());
        assert_eq!(plan.load_order.last().map(String::as_str), Some("surroundead.exe"));
        let pos = |name: &str| plan.load_order.iter().position(|v| v == name).unwrap();
        assert!(pos("kernelbase.dll") < pos("engine.dll"));
        assert!(pos("engine.dll") < pos("game.dll"));
        assert!(pos("game.dll") < pos("surroundead.exe"));
    }

    #[test]
    fn reports_missing_transitive_dependencies_without_hiding_them() {
        let mut graph = GuestDependencyGraph::new();
        graph.insert("game.exe", ["a.dll"]).unwrap();
        graph.insert("a.dll", ["missing.dll"]).unwrap();
        let plan = graph.plan(["game.exe"]).unwrap();
        assert_eq!(plan.missing_modules, vec![("a.dll".into(), "missing.dll".into())]);
    }

    #[test]
    fn records_cycles_and_keeps_every_module_in_the_closure() {
        let mut graph = GuestDependencyGraph::new();
        graph.insert("a.dll", ["b.dll"]).unwrap();
        graph.insert("b.dll", ["a.dll", "c.dll"]).unwrap();
        graph.insert("c.dll", std::iter::empty::<&str>()).unwrap();
        let plan = graph.plan(["a.dll"]).unwrap();
        assert_eq!(plan.reachable_modules, vec!["a.dll", "b.dll", "c.dll"]);
        assert_eq!(plan.cycle_edges, vec![("b.dll".into(), "a.dll".into())]);
        assert_eq!(plan.load_order.len(), 3);
    }

    #[test]
    fn normalizes_extensions_case_and_duplicate_imports() {
        let mut graph = GuestDependencyGraph::new();
        graph.insert("GAME", ["Kernel32", "KERNEL32.dll", "USER32.DLL"]).unwrap();
        graph.insert("kernel32.dll", std::iter::empty::<&str>()).unwrap();
        graph.insert("user32.dll", std::iter::empty::<&str>()).unwrap();
        let plan = graph.plan(["game"]).unwrap();
        assert_eq!(plan.reachable_modules.len(), 3);
        assert!(plan.missing_modules.is_empty());
    }

    #[test]
    fn pe_discovery_rejects_non_pe_input_without_mutating_graph() {
        let mut graph = GuestDependencyGraph::new();
        assert!(matches!(
            graph.insert_pe_file("game.exe", b"not a PE image"),
            Err(DependencyGraphError::InvalidPe(_))
        ));
        assert_eq!(graph.module_count(), 0);
    }

    #[test]
    fn rejects_invalid_names_duplicate_nodes_and_empty_roots() {
        let mut graph = GuestDependencyGraph::new();
        assert!(matches!(graph.insert("../game.exe", std::iter::empty::<&str>()), Err(DependencyGraphError::InvalidModuleName(_))));
        graph.insert("game.exe", std::iter::empty::<&str>()).unwrap();
        assert_eq!(graph.insert("GAME.EXE", std::iter::empty::<&str>()), Err(DependencyGraphError::DuplicateModule("game.exe".into())));
        assert_eq!(graph.plan(std::iter::empty::<&str>()), Err(DependencyGraphError::EmptyRoots));
    }
}
