#![forbid(unsafe_code)]
//! Definite initialization, move checking, borrow checking, region escape and
//! Sendable/Shareable boundary analysis for Sushi.

mod cfg;
mod checker;

use std::collections::BTreeMap;

use sushi_diagnostics::DiagnosticBag;
use sushi_hir::ModuleInterface;
use sushi_syntax::ast::Module;
use sushi_types::TypedProgram;

/// Result of ownership and borrow analysis.
#[derive(Clone, Debug)]
pub struct OwnershipOutput {
    /// Ownership, borrow, region and concurrency diagnostics.
    pub diagnostics: DiagnosticBag,
}

/// Checks ownership, moves, borrows, scratch regions and thread boundaries.
#[must_use]
pub fn check_ownership(
    module: &Module,
    interface: &ModuleInterface,
    catalog: &BTreeMap<String, ModuleInterface>,
    typed: &TypedProgram,
) -> OwnershipOutput {
    let mut diagnostics = DiagnosticBag::new();
    let mut seen = std::collections::BTreeSet::new();
    for diagnostic in cfg::analyze(module, interface, catalog, typed).iter() {
        let key = (
            diagnostic.code.as_str(),
            diagnostic.primary.span.start(),
            diagnostic.primary.span.end(),
            diagnostic.message.clone(),
        );
        if seen.insert(key) {
            diagnostics.push(diagnostic.clone());
        }
    }
    for diagnostic in checker::check(module, interface, catalog, typed)
        .diagnostics
        .iter()
    {
        let key = (
            diagnostic.code.as_str(),
            diagnostic.primary.span.start(),
            diagnostic.primary.span.end(),
            diagnostic.message.clone(),
        );
        if seen.insert(key) {
            diagnostics.push(diagnostic.clone());
        }
    }
    let mut all = diagnostics.into_vec();
    all.sort_by_key(|diagnostic| {
        (
            diagnostic.primary.span.file().raw(),
            diagnostic.primary.span.start(),
        )
    });
    let mut bag = DiagnosticBag::new();
    for diagnostic in all {
        bag.push(diagnostic);
    }
    OwnershipOutput { diagnostics: bag }
}
