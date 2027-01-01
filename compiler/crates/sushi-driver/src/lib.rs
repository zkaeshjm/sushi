//! Compiler pipeline driver: parse, resolve, type check, ownership check, lower,
//! verify, emit LLVM IR and invoke LLVM/linker for native executables.

use std::collections::{BTreeMap, BTreeSet};

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use sushi_runtime as _;

use sushi_closures::{
    ClosureEnvironmentProgram, ClosureOwnershipFacts, generate_closure_environments,
    validate_closure_environments,
};
use sushi_diagnostics::{DiagnosticBag, HumanRenderer};
use sushi_hir::ModuleInterface;
use sushi_hir::collect_module_interface;
use sushi_lower::lower_module_with_closures;
use sushi_mono::{MonoProgram, monomorphize};
use sushi_opt::optimize_module;
use sushi_ownership::{OwnershipOutput, check_ownership, check_ownership_instance};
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

fn check_ownership_and_generate_closures(
    module: &Module,
    interface: &ModuleInterface,
    catalog: &BTreeMap<String, ModuleInterface>,
    typed: &TypedProgram,
    mono: &MonoProgram,
    sources: &SourceMap,
) -> Result<ClosureEnvironmentProgram, String> {
    let owned = check_ownership(module, interface, catalog, typed);
    if owned.diagnostics.iter().next().is_some() {
        return Err(render_parse_failure(sources, &owned.diagnostics));
    }
    let mut instance_outputs: BTreeMap<String, OwnershipOutput> = BTreeMap::new();
    for instance in mono.instances() {
        let output = check_ownership_instance(
            module,
            interface,
            catalog,
            typed,
            &instance.canonical,
            &instance.substitutions,
        );
        if output.diagnostics.iter().next().is_some() {
            return Err(render_parse_failure(sources, &output.diagnostics));
        }
        instance_outputs.insert(instance.symbol.clone(), output);
    }
    let facts = ClosureOwnershipFacts::from_outputs(mono, &owned, &instance_outputs);
    generate_closure_environments(module, interface, catalog, typed, mono, &facts).map_err(
        |errors| {
            let mut sections = Vec::new();
            if errors.has_source_diagnostics() {
                sections.push(render_parse_failure(sources, &errors.diagnostics));
            }
            if errors.has_internal_errors() {
                let details = errors
                    .internal_errors
                    .iter()
                    .map(|error| format!("- {error}"))
                    .collect::<Vec<_>>()
                    .join("\n");
                sections.push(format!(
                    "internal compiler invariant violation in closure environment generation:\n{details}"
                ));
            }
            sections.join("\n")
        },
    )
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
    if let Err(message) = check_ownership_and_generate_closures(
        &parsed.module,
        &interface,
        catalog,
        &typed,
        &mono,
        &context.sources,
    ) {
        stack.remove(&canonical_path);
        return Err(message);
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
    closures: ClosureEnvironmentProgram,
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
    let closures = check_ownership_and_generate_closures(
        &parsed.module,
        &interface,
        &catalog,
        &typed,
        &mono,
        &context.sources,
    )?;
    Ok(Frontend {
        module: parsed.module,
        interface,
        catalog,
        typed,
        mono,
        closures,
    })
}

/// Type-checks and ownership-checks a source file without code generation.
pub fn check_file(input: &Path) -> Result<(), String> {
    analyse(input).map(|_| ())
}

/// Lowers a source file to verified SIR, returning textual LLVM IR.
pub fn emit_llvm_ir(input: &Path) -> Result<String, String> {
    let frontend = analyse(input)?;
    let closure_validation = validate_closure_environments(&frontend.closures);
    if !closure_validation.is_empty() {
        return Err(format!(
            "internal compiler invariant violation in closure environments:\n{}",
            closure_validation.join("\n")
        ));
    }
    let mut ir = lower_module_with_closures(
        &frontend.module,
        &frontend.interface,
        &frontend.typed,
        &frontend.mono,
        &frontend.closures,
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

fn is_llvm_18_version(output: &str) -> bool {
    output.lines().any(|line| {
        let Some(version) = line.split("LLVM version ").nth(1) else {
            return false;
        };
        version
            .split(|character: char| !character.is_ascii_digit())
            .next()
            .and_then(|major| major.parse::<u32>().ok())
            == Some(18)
    })
}

fn is_llvm_18_tool(path: &Path) -> bool {
    Command::new(path)
        .arg("--version")
        .output()
        .is_ok_and(|output| {
            if !output.status.success() {
                return false;
            }
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            is_llvm_18_version(&stdout) || is_llvm_18_version(&stderr)
        })
}

fn find_llc() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("SUSHI_LLC") {
        let path = PathBuf::from(path);
        if path.is_file() && is_llvm_18_tool(&path) {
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
            if candidate.is_file() && is_llvm_18_tool(&candidate) {
                return Some(candidate);
            }
        } else if let Ok(path) = std::env::var("PATH") {
            for directory in std::env::split_paths(&path) {
                let full = directory.join(&candidate);
                if full.is_file() && is_llvm_18_tool(&full) {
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

#[cfg(test)]
mod closure_sir_tests {
    use super::*;
    use sushi_ir::{ClosureCaptureOperation, ClosureCaptureSource, Instruction};

    #[test]
    fn llvm_tool_detection_requires_major_version_18() {
        assert!(is_llvm_18_version("LLVM version 18.1.8\n"));
        assert!(is_llvm_18_version("Debian LLVM version 18.1.8\n"));
        assert!(!is_llvm_18_version("LLVM version 17.0.6\n"));
        assert!(!is_llvm_18_version("LLVM version 118.0.0\n"));
    }

    fn lower_source(name: &str, source: &str) -> (sushi_ir::Module, String) {
        let dir =
            std::env::temp_dir().join(format!("sushi-closure-sir-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("temp dir");
        let input = dir.join(format!("{name}.sushi"));
        fs::write(&input, source).expect("write source");
        let frontend = analyse(&input).expect("frontend analysis");
        let entry = frontend
            .interface
            .functions
            .get("main")
            .expect("main in interface")
            .canonical
            .clone();
        let validation = validate_closure_environments(&frontend.closures);
        assert!(validation.is_empty(), "{validation:?}");
        let mut ir = lower_module_with_closures(
            &frontend.module,
            &frontend.interface,
            &frontend.typed,
            &frontend.mono,
            &frontend.closures,
        )
        .expect("closure SIR lowering");
        let verification = sushi_ir::verify_module(&ir);
        assert!(verification.is_ok(), "{:?}", verification.errors);
        optimize_module(&mut ir);
        let verification = sushi_ir::verify_module(&ir);
        assert!(verification.is_ok(), "{:?}", verification.errors);
        (ir, entry)
    }

    #[test]
    fn lowered_copy_move_and_invoke_sir_matches_semantics() {
        let source = "\
define main giving nothing
    remember factor as whole number = 2
    remember copy_cb = taking value as whole number giving value multiplied by factor
    show copy_cb(factor)
    remember message as text = \"hello\"
    remember move_cb = taking giving clone(message)
    show move_cb()
end
";
        let (module, entry) = lower_source("copy_move_invoke", source);
        assert_eq!(module.closure_environments.len(), 2);
        assert_eq!(module.closure_definitions.len(), 2);

        let main = module
            .functions
            .iter()
            .find(|f| f.name == entry)
            .expect("main function");
        let mut copy_inits = 0usize;
        let mut move_inits = 0usize;
        let mut closure_loads = 0usize;
        let mut closure_invokes = 0usize;
        let mut closure_drops = 0usize;
        let mut move_outs = 0usize;
        for block in &main.blocks {
            for instruction in &block.instructions {
                match instruction {
                    Instruction::ClosureEnvironmentInitializeField { operation, .. } => {
                        match operation {
                            ClosureCaptureOperation::Copy => copy_inits += 1,
                            ClosureCaptureOperation::Move => move_inits += 1,
                        }
                    }
                    Instruction::ClosureLoad { .. } => closure_loads += 1,
                    Instruction::ClosureInvoke { .. } => closure_invokes += 1,
                    Instruction::ClosureDropPlace { .. } => closure_drops += 1,
                    Instruction::MoveOut { .. } => move_outs += 1,
                    _ => {}
                }
            }
        }
        assert_eq!(copy_inits, 1, "expected 1 Copy capture init");
        assert_eq!(move_inits, 1, "expected 1 Move capture init");
        assert_eq!(move_outs, 1, "only the Move capture should emit MoveOut");
        assert_eq!(closure_loads, 2, "expected 2 non-consuming ClosureLoad ops");
        assert_eq!(closure_invokes, 2, "expected 2 ClosureInvoke ops");
        assert_eq!(closure_drops, 2, "expected 2 ClosureDropPlace cleanups");

        let body_reads: usize = module
            .functions
            .iter()
            .filter(|f| f.closure.is_some())
            .flat_map(|f| f.blocks.iter())
            .flat_map(|b| b.instructions.iter())
            .filter(|inst| matches!(inst, Instruction::ClosureEnvironmentReadField { .. }))
            .count();
        assert_eq!(body_reads, 2, "each closure body reads its captured field");

        let llvm_ir = sushi_llvm::emit_module(&module, Some(&entry))
            .expect("native LLVM closure emission should succeed");
        assert!(llvm_ir.contains("__sclosure__env"), "{llvm_ir}");
        assert!(llvm_ir.contains("extractvalue { ptr, ptr }"), "{llvm_ir}");
    }

    #[test]
    fn lowered_nested_and_generic_closures_use_distinct_concrete_environments() {
        let source = "\
define make of T following Cloneable with value as T giving function from () to T
    give back taking giving clone(value)
end
define main giving nothing
    remember whole_cb = make(42)
    remember text_cb = make(\"text\")
    remember outer_value as whole number = 7
    remember nested = taking
        remember inner = taking giving outer_value
        give back inner
    end
    show whole_cb()
    show text_cb()
    remember inner_cb = nested()
    show inner_cb()
end
";
        let (module, _) = lower_source("nested_generic", source);
        assert_eq!(module.closure_environments.len(), 4);
        assert_eq!(module.closure_definitions.len(), 4);

        let enclosing_field_inits = module
            .functions
            .iter()
            .filter(|f| f.closure.is_some())
            .flat_map(|f| f.blocks.iter())
            .flat_map(|b| b.instructions.iter())
            .filter(|inst| {
                matches!(
                    inst,
                    Instruction::ClosureEnvironmentInitializeField {
                        source: ClosureCaptureSource::EnclosingField { .. },
                        ..
                    }
                )
            })
            .count();
        assert_eq!(
            enclosing_field_inits, 1,
            "nested closure must initialize from enclosing environment field"
        );

        let fn_value_invokes = module
            .functions
            .iter()
            .flat_map(|f| f.blocks.iter())
            .flat_map(|b| b.instructions.iter())
            .filter(|inst| matches!(inst, Instruction::FunctionValueInvoke { .. }))
            .count();
        assert_eq!(fn_value_invokes, 3);
    }

    #[test]
    fn mutating_real_lowered_closure_sir_is_rejected_by_verifier() {
        let source = "\
define main giving nothing
    remember factor as whole number = 2
    remember cb = taking value as whole number giving value multiplied by factor
    show cb(3)
end
";
        let (base, entry) = lower_source("mutate_real", source);

        // Case 1: drop field initialization from lowered SIR.
        let mut missing_init = base.clone();
        if let Some(main) = missing_init.functions.iter_mut().find(|f| f.name == entry) {
            main.blocks[0].instructions.retain(|inst| {
                !matches!(inst, Instruction::ClosureEnvironmentInitializeField { .. })
            });
        }
        let errors = sushi_ir::verify_module(&missing_init).errors.join("\n");
        assert!(
            errors.contains("finish of partially initialized environment"),
            "{errors}"
        );

        // Case 2: flip Copy capture init to Move in lowered SIR.
        let mut wrong_op = base.clone();
        if let Some(main) = wrong_op.functions.iter_mut().find(|f| f.name == entry) {
            for inst in &mut main.blocks[0].instructions {
                if let Instruction::ClosureEnvironmentInitializeField { operation, .. } = inst {
                    *operation = ClosureCaptureOperation::Move;
                }
            }
        }
        let errors = sushi_ir::verify_module(&wrong_op).errors.join("\n");
        assert!(errors.contains("expects Copy, found Move"), "{errors}");

        // Case 3: drop an invocation argument in lowered SIR.
        let mut wrong_arity = base;
        if let Some(main) = wrong_arity.functions.iter_mut().find(|f| f.name == entry) {
            for inst in &mut main.blocks[0].instructions {
                if let Instruction::ClosureInvoke { arguments, .. } = inst {
                    arguments.clear();
                }
            }
        }
        let errors = sushi_ir::verify_module(&wrong_arity).errors.join("\n");
        assert!(
            errors.contains("expects 1 argument(s), found 0"),
            "{errors}"
        );
    }
}
