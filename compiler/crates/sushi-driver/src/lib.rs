//! Compiler pipeline driver: parse, resolve, type check, ownership check, lower,
//! verify, emit LLVM IR and invoke LLVM/linker for native executables.

use std::collections::{BTreeMap, BTreeSet};

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use sushi_runtime as _;

use sushi_diagnostics::{DiagnosticBag, HumanRenderer};
use sushi_hir::ModuleInterface;
use sushi_hir::collect_module_interface;
use sushi_lower::lower_module;
use sushi_mono::{MonoProgram, monomorphize};
use sushi_opt::optimize_module;
use sushi_ownership::{check_ownership, check_ownership_instance};
use sushi_source::SourceMap;
use sushi_syntax::ast::Module;
use sushi_syntax::parse_file;
use sushi_types::TypedProgram;
use sushi_types::check_module;

/// Result of a successful build.
#[derive(Clone, Debug)]
pub struct BuildResult {
    /// Emitted textual LLVM IR.
    pub llvm_ir: String,
    /// Output executable path.
    pub output: PathBuf,
}

struct Context {
    sources: SourceMap,
}

impl Context {
    fn fail_diagnostics(&self, bag: &DiagnosticBag) -> String {
        HumanRenderer::new(&self.sources).render_all(bag.iter())
    }
}

fn render_parse_failure(sources: &SourceMap, diagnostics: &DiagnosticBag) -> String {
    HumanRenderer::new(sources).render_all(diagnostics.iter())
}

fn load_module(
    path: &Path,
    module_name: &str,
    context: &mut Context,
    catalog: &mut BTreeMap<String, ModuleInterface>,
    stack: &mut BTreeSet<PathBuf>,
) -> Result<(Module, ModuleInterface), String> {
    let canonical_path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if !stack.insert(canonical_path.clone()) {
        return Err(format!("cyclic import involving {}", path.display()));
    }
    let source = fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let file = context
        .sources
        .add_file(path, &source)
        .map_err(|error| format!("cannot add {}: {error}", path.display()))?;
    let parsed = parse_file(&context.sources, file)
        .ok_or_else(|| format!("{} was not registered", path.display()))?;
    if !parsed.diagnostics.is_empty() {
        let message = render_parse_failure(&context.sources, &parsed.diagnostics);
        stack.remove(&canonical_path);
        return Err(message);
    }
    let imports: Vec<(String, Option<String>)> = parsed
        .module
        .declarations
        .iter()
        .filter_map(|declaration| match &declaration.kind {
            sushi_syntax::ast::DeclarationKind::Import(import) => Some((
                import.module.name.clone(),
                import.from_path.as_ref().map(|path| path.value.clone()),
            )),
            _ => None,
        })
        .collect();
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    for (import_name, from_path) in imports {
        if let Some(from_path) = from_path {
            let import_path = parent.join(from_path);
            let (_, interface) = load_module(&import_path, &import_name, context, catalog, stack)?;
            catalog.insert(import_name, interface);
        }
    }
    let mut bag = DiagnosticBag::new();
    let interface = collect_module_interface(&parsed.module, module_name, catalog, &mut bag);
    if bag.iter().next().is_some() {
        let message = context.fail_diagnostics(&bag);
        stack.remove(&canonical_path);
        return Err(message);
    }
    let typed = check_module(&parsed.module, &interface, catalog);
    if typed.diagnostics.iter().next().is_some() {
        let message = render_parse_failure(&context.sources, &typed.diagnostics);
        stack.remove(&canonical_path);
        return Err(message);
    }
    let mono = match monomorphize(&parsed.module, &interface, catalog, &typed) {
        Ok(mono) => mono,
        Err(diagnostics) => {
            let message = render_parse_failure(&context.sources, &diagnostics);
            stack.remove(&canonical_path);
            return Err(message);
        }
    };
    let owned = check_ownership(&parsed.module, &interface, catalog, &typed);
    if owned.diagnostics.iter().next().is_some() {
        let message = render_parse_failure(&context.sources, &owned.diagnostics);
        stack.remove(&canonical_path);
        return Err(message);
    }
    for instance in mono.instances() {
        let owned = check_ownership_instance(
            &parsed.module,
            &interface,
            catalog,
            &typed,
            &instance.canonical,
            &instance.substitutions,
        );
        if owned.diagnostics.iter().next().is_some() {
            let message = render_parse_failure(&context.sources, &owned.diagnostics);
            stack.remove(&canonical_path);
            return Err(message);
        }
    }
    stack.remove(&canonical_path);
    Ok((parsed.module, interface))
}

struct Frontend {
    module: Module,
    interface: ModuleInterface,
    catalog: BTreeMap<String, ModuleInterface>,
    typed: TypedProgram,
    mono: MonoProgram,
}

fn target_data_layout() -> Result<sushi_ir::DataLayout, String> {
    if let Ok(target) = std::env::var("SUSHI_TARGET") {
        if !sushi_ir::DataLayout::is_supported(&target) {
            return Err(format!(
                "unsupported target `{target}`: only x86-64 System V is supported"
            ));
        }
    }
    Ok(sushi_ir::DataLayout::x86_64_sysv())
}

fn analyse(input: &Path) -> Result<Frontend, String> {
    target_data_layout()?;
    let path = input;
    let module_name = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("main")
        .to_owned();
    let mut context = Context {
        sources: SourceMap::new(),
    };
    let mut catalog = BTreeMap::new();
    let mut stack = BTreeSet::new();
    let source = fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let file = context
        .sources
        .add_file(path, &source)
        .map_err(|error| format!("cannot add {}: {error}", path.display()))?;
    let parsed = parse_file(&context.sources, file)
        .ok_or_else(|| format!("{} was not registered", path.display()))?;
    if !parsed.diagnostics.is_empty() {
        return Err(render_parse_failure(&context.sources, &parsed.diagnostics));
    }
    let imports: Vec<(String, Option<String>)> = parsed
        .module
        .declarations
        .iter()
        .filter_map(|declaration| match &declaration.kind {
            sushi_syntax::ast::DeclarationKind::Import(import) => Some((
                import.module.name.clone(),
                import.from_path.as_ref().map(|path| path.value.clone()),
            )),
            _ => None,
        })
        .collect();
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    stack.insert(path.canonicalize().unwrap_or_else(|_| path.to_path_buf()));
    for (import_name, from_path) in imports {
        if let Some(from_path) = from_path {
            let import_path = parent.join(from_path);
            let (_, interface) = load_module(
                &import_path,
                &import_name,
                &mut context,
                &mut catalog,
                &mut stack,
            )?;
            catalog.insert(import_name, interface);
        }
    }
    let mut bag = DiagnosticBag::new();
    let interface = collect_module_interface(&parsed.module, &module_name, &catalog, &mut bag);
    if bag.iter().next().is_some() {
        return Err(context.fail_diagnostics(&bag));
    }
    let typed = check_module(&parsed.module, &interface, &catalog);
    if typed.diagnostics.iter().next().is_some() {
        return Err(render_parse_failure(&context.sources, &typed.diagnostics));
    }
    let mono = match monomorphize(&parsed.module, &interface, &catalog, &typed) {
        Ok(mono) => mono,
        Err(diagnostics) => {
            return Err(render_parse_failure(&context.sources, &diagnostics));
        }
    };
    let owned = check_ownership(&parsed.module, &interface, &catalog, &typed);
    if owned.diagnostics.iter().next().is_some() {
        return Err(render_parse_failure(&context.sources, &owned.diagnostics));
    }
    for instance in mono.instances() {
        let owned = check_ownership_instance(
            &parsed.module,
            &interface,
            &catalog,
            &typed,
            &instance.canonical,
            &instance.substitutions,
        );
        if owned.diagnostics.iter().next().is_some() {
            return Err(render_parse_failure(&context.sources, &owned.diagnostics));
        }
    }
    Ok(Frontend {
        module: parsed.module,
        interface,
        catalog,
        typed,
        mono,
    })
}

/// Type-checks and ownership-checks a source file without code generation.
pub fn check_file(input: &Path) -> Result<(), String> {
    analyse(input).map(|_| ())
}

/// Lowers a source file to verified SIR, returning textual LLVM IR.
pub fn emit_llvm_ir(input: &Path) -> Result<String, String> {
    let frontend = analyse(input)?;
    let mut ir = lower_module(
        &frontend.module,
        &frontend.interface,
        &frontend.typed,
        &frontend.mono,
    )?;
    let verification = sushi_ir::verify_module(&ir);
    if !verification.is_ok() {
        return Err(format!(
            "internal SIR verification failed:\n{}",
            verification.errors.join("\n")
        ));
    }
    optimize_module(&mut ir);
    let verification = sushi_ir::verify_module(&ir);
    if !verification.is_ok() {
        return Err(format!(
            "internal SIR verification failed after optimization:\n{}",
            verification.errors.join("\n")
        ));
    }
    let entry = frontend
        .interface
        .functions
        .get("main")
        .map(|function| function.canonical.clone());
    let _ = frontend.catalog;
    sushi_llvm::emit_module(&ir, entry.as_deref())
}

fn find_llc() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("SUSHI_LLC") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    let candidates = [
        PathBuf::from("llc"),
        PathBuf::from("/usr/bin/llc"),
        PathBuf::from("/usr/lib/llvm-18/bin/llc"),
        PathBuf::from("/tmp/opencode/llvmroot/usr/lib/llvm-18/bin/llc"),
    ];
    for candidate in candidates {
        if candidate.is_absolute() {
            if candidate.is_file() {
                return Some(candidate);
            }
        } else if let Ok(path) = std::env::var("PATH") {
            for directory in std::env::split_paths(&path) {
                let full = directory.join(&candidate);
                if full.is_file() {
                    return Some(full);
                }
            }
        }
    }
    None
}

fn find_runtime_library() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("SUSHI_RUNTIME_LIB") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().skip(1).take(5) {
            for profile in ["debug", "release"] {
                let candidate = ancestor.join(profile).join("libsushi_runtime.a");
                if candidate.is_file() {
                    return Some(candidate);
                }
                let candidate = ancestor.join("libsushi_runtime.a");
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
            let candidate = ancestor.join("target/debug/libsushi_runtime.a");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    for profile in ["debug", "release"] {
        let candidate = manifest
            .join("../../target")
            .join(profile)
            .join("libsushi_runtime.a");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Compiles a source file to a native executable using LLVM `llc` and the system C linker.
pub fn build_file(input: &Path, output: &Path) -> Result<BuildResult, String> {
    let llvm_ir = emit_llvm_ir(input)?;
    let llc = find_llc().ok_or_else(|| {
        "LLVM 18 `llc` was not found; set SUSHI_LLC to the `llc` path or install LLVM 18".to_owned()
    })?;
    let runtime = find_runtime_library().ok_or_else(|| {
        "sushi runtime static library was not found; set SUSHI_RUNTIME_LIB or build `sushi-runtime`"
            .to_owned()
    })?;
    let parent = output.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    let stem = format!("sushi-{}", std::process::id());
    let ir_path = parent.join(format!("{stem}.ll"));
    let object_path = parent.join(format!("{stem}.o"));
    fs::write(&ir_path, &llvm_ir)
        .map_err(|error| format!("cannot write {}: {error}", ir_path.display()))?;
    let mut llc_command = Command::new(&llc);
    llc_command
        .env(
            "LD_LIBRARY_PATH",
            "/usr/lib/llvm-18/lib:/tmp/opencode/llvmroot/usr/lib/llvm-18/lib",
        )
        .arg("-filetype=obj")
        .arg("-relocation-model=pic")
        .arg("-O0")
        .arg("-o")
        .arg(&object_path)
        .arg(&ir_path);
    let llc_output = llc_command
        .output()
        .map_err(|error| format!("cannot run {}: {error}", llc.display()))?;
    if !llc_output.status.success() {
        let _ = fs::remove_file(&ir_path);
        return Err(format!(
            "LLVM llc failed:\n{}\n--- IR ---\n{llvm_ir}",
            String::from_utf8_lossy(&llc_output.stderr)
        ));
    }
    let mut link = Command::new("cc");
    link.arg(&object_path)
        .arg(&runtime)
        .arg("-o")
        .arg(output)
        .arg("-lpthread")
        .arg("-ldl")
        .arg("-lm");
    let link_output = link
        .output()
        .map_err(|error| format!("cannot run linker: {error}"))?;
    let _ = fs::remove_file(&ir_path);
    let _ = fs::remove_file(&object_path);
    if !link_output.status.success() {
        return Err(format!(
            "linker failed:\n{}",
            String::from_utf8_lossy(&link_output.stderr)
        ));
    }
    Ok(BuildResult {
        llvm_ir,
        output: output.to_path_buf(),
    })
}
