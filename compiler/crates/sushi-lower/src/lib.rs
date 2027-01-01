#![forbid(unsafe_code)]
//! Lowering from the checked AST/typed side tables to SIR.

use std::collections::{BTreeMap, BTreeSet};

use sushi_closures::ClosureEnvironmentProgram;
use sushi_hir::Type;
use sushi_hir::interface::{
    ImplementationInfo, MethodInfo, ModuleInterface, ReceiverKind, StructureInfo,
};
use sushi_ir::{
    BinaryOp, BlockId, ClosureCaptureOperation, ClosureCaptureSource, ClosureDefinition,
    ClosureEnvironment as SirClosureEnvironment, ClosureEnvironmentField as SirClosureField,
    ClosureEnvironmentLayout as SirClosureLayout, ClosureGenericInstance,
    ClosureInitializationPlan as SirClosurePlan, ClosureInitializationSource as SirClosureSource,
    ClosureInitializationStep as SirClosureStep, ClosureOwnershipState as SirClosureState,
    ClosureStoragePolicy as SirClosureStoragePolicy, EnumLayout, FunctionBuilder,
    FunctionSignature, Instruction, Module, Terminator, UnaryOp, ValueId,
};
use sushi_mono::{MonoProgram, implementation_method_symbol};
use sushi_syntax::ast::{
    self, BinaryOperator, Block, Expression, ExpressionKind, Literal, Pattern, PatternKind,
    PatternLiteral, Place, PlaceKind, RepeatClause, Statement, StatementKind, UnaryOperator,
};
use sushi_types::{ClosureId, ResolvedCall, TypedProgram, VariableId};

/// Lowers supported functions, implementations and structures to SIR using
/// empty closure metadata for compatibility with callers that have no closures.
pub fn lower_module(
    module: &ast::Module,
    interface: &ModuleInterface,
    typed: &TypedProgram,
    mono: &MonoProgram,
) -> Result<Module, String> {
    let empty = ClosureEnvironmentProgram::default();
    lower_module_with_closures(module, interface, typed, mono, &empty)
}

/// Lowers functions, implementations, structures and closure instances to SIR.
pub fn lower_module_with_closures(
    module: &ast::Module,
    interface: &ModuleInterface,
    typed: &TypedProgram,
    mono: &MonoProgram,
    closures: &ClosureEnvironmentProgram,
) -> Result<Module, String> {
    let closure_environments = convert_closure_environments(closures);
    let mut pending_closures: BTreeMap<String, PendingClosure> = BTreeMap::new();
    let constants: BTreeMap<String, &Expression> = module
        .declarations
        .iter()
        .filter_map(|declaration| match &declaration.kind {
            ast::DeclarationKind::Constant(constant) => {
                Some((constant.name.name.clone(), &constant.value))
            }
            _ => None,
        })
        .collect();
    let mut functions = Vec::new();
    let mut canonical_to_ast: BTreeMap<String, &ast::FunctionDeclaration> = BTreeMap::new();
    for declaration in &module.declarations {
        match &declaration.kind {
            ast::DeclarationKind::Function(function) => {
                let Some(info) = interface.functions.get(&function.name.name) else {
                    continue;
                };
                canonical_to_ast.insert(info.canonical.clone(), function);
                if !info.generics.is_empty() {
                    // Generic declarations are templates; concrete instances are
                    // lowered from the worklist below.
                    continue;
                }
                let mut lowerer = Lowerer::new(
                    interface,
                    typed,
                    mono,
                    &constants,
                    closures,
                    &mut pending_closures,
                    &info.canonical,
                    &info.result,
                    Vec::new(),
                );
                let mut parameter_values = Vec::new();
                for parameter in &info.parameters {
                    let storage_ty = lowerer.strip_views(&parameter.ty);
                    parameter_values
                        .push((storage_ty.clone(), lowerer.builder.parameter(storage_ty)));
                }
                for (index, (ty, value)) in parameter_values.into_iter().enumerate() {
                    let parameter = &info.parameters[index];
                    let is_view = matches!(parameter.ty, Type::Borrowed(_) | Type::Changing(_));
                    let slot = lowerer.declare_parameter(&parameter.name, ty.clone(), value);
                    lowerer.record_variable(function.parameters[index].name.id, slot, ty.clone());
                    if !is_view {
                        if matches!(ty, Type::Function { .. }) {
                            lowerer.function_slots.insert(slot);
                        } else {
                            lowerer.configure_drops(slot, &ty, true);
                        }
                    }
                }
                let falls = lowerer.lower_block(&function.body)?;
                if falls {
                    lowerer.emit_drop_scope(0);
                    if info.result == Type::Nothing {
                        lowerer.builder.terminate(Terminator::Return(None));
                    } else {
                        lowerer.builder.terminate(Terminator::Trap {
                            message: "function reached end without returning".to_owned(),
                        });
                    }
                }
                functions.push(lowerer.builder.finish());
            }
            ast::DeclarationKind::Implementation(implementation) => {
                let Some(info) = interface
                    .implementations
                    .iter()
                    .find(|candidate| candidate.span == declaration.span)
                    .cloned()
                else {
                    continue;
                };
                for method in &implementation.methods {
                    let Some(method_info) = info
                        .methods
                        .iter()
                        .find(|candidate| candidate.name == method.name.name)
                        .cloned()
                    else {
                        continue;
                    };
                    let symbol = impl_symbol(&info.contract, &info.target, &method.name.name);
                    let mut lowerer = Lowerer::new(
                        interface,
                        typed,
                        mono,
                        &constants,
                        closures,
                        &mut pending_closures,
                        &symbol,
                        &method_info.result,
                        Vec::new(),
                    );
                    let this_ty = info.target.clone();
                    let this_value = lowerer.builder.parameter(this_ty.clone());
                    let this_slot = lowerer.declare_parameter("this", this_ty.clone(), this_value);
                    lowerer.record_variable(method.name.id, this_slot, this_ty.clone());
                    if method_info.receiver == ReceiverKind::Owning {
                        lowerer.configure_drops(this_slot, &this_ty, true);
                    }
                    let mut parameter_values = Vec::new();
                    for parameter in &method_info.parameters {
                        let storage_ty = lowerer.strip_views(&parameter.ty);
                        parameter_values
                            .push((storage_ty.clone(), lowerer.builder.parameter(storage_ty)));
                    }
                    for (parameter, (ty, value)) in
                        method_info.parameters.iter().zip(parameter_values)
                    {
                        let is_view = matches!(parameter.ty, Type::Borrowed(_) | Type::Changing(_));
                        let slot = lowerer.declare_parameter(&parameter.name, ty.clone(), value);
                        if let Some(variable_id) =
                            method
                                .parameters
                                .iter()
                                .find_map(|ast_param| match ast_param {
                                    ast::MethodParameter::Value(value)
                                        if value.name.name == parameter.name =>
                                    {
                                        Some(value.name.id)
                                    }
                                    _ => None,
                                })
                        {
                            lowerer.record_variable(variable_id, slot, ty.clone());
                        }
                        if !is_view {
                            if matches!(ty, Type::Function { .. }) {
                                lowerer.function_slots.insert(slot);
                            } else {
                                lowerer.configure_drops(slot, &ty, true);
                            }
                        }
                    }
                    let falls = lowerer.lower_block(&method.body)?;
                    if falls {
                        lowerer.emit_drop_scope(0);
                        if method_info.result == Type::Nothing {
                            lowerer.builder.terminate(Terminator::Return(None));
                        } else {
                            lowerer.builder.terminate(Terminator::Trap {
                                message: "method reached end without returning".to_owned(),
                            });
                        }
                    }
                    functions.push(lowerer.builder.finish());
                }
            }
            _ => {}
        }
    }
    // Lower the concrete function instances discovered and validated by the
    // dedicated monomorphization phase. Instances are in deterministic symbol
    // order and no unresolved type parameter reaches SIR.
    for instance in mono.instances() {
        let Some(info) = interface
            .functions
            .values()
            .find(|candidate| candidate.canonical == instance.canonical)
            .cloned()
        else {
            return Err(format!(
                "missing generic declaration for `{}`",
                instance.canonical
            ));
        };
        let substitutions = instance.substitutions.clone();
        let result = info.result.substitute(&substitutions);
        let Some(body) = canonical_to_ast.get(&instance.canonical).copied() else {
            return Err(format!(
                "no declaration for generic function `{}`",
                instance.canonical
            ));
        };
        let mut lowerer = Lowerer::new(
            interface,
            typed,
            mono,
            &constants,
            closures,
            &mut pending_closures,
            &instance.symbol,
            &result,
            substitutions,
        );
        let mut parameter_values = Vec::new();
        for parameter in &info.parameters {
            let ty = lowerer.subst_ty(&parameter.ty);
            let storage_ty = lowerer.strip_views(&ty);
            parameter_values.push((storage_ty.clone(), lowerer.builder.parameter(storage_ty)));
        }
        for (index, (ty, value)) in parameter_values.into_iter().enumerate() {
            let parameter = &info.parameters[index];
            let is_view = matches!(
                lowerer.subst_ty(&parameter.ty),
                Type::Borrowed(_) | Type::Changing(_)
            );
            let slot = lowerer.declare_parameter(&parameter.name, ty.clone(), value);
            lowerer.record_variable(body.parameters[index].name.id, slot, ty.clone());
            if !is_view {
                if matches!(ty, Type::Function { .. }) {
                    lowerer.function_slots.insert(slot);
                } else {
                    lowerer.configure_drops(slot, &ty, true);
                }
            }
        }
        let falls = lowerer.lower_block(&body.body)?;
        if falls {
            lowerer.emit_drop_scope(0);
            if result == Type::Nothing {
                lowerer.builder.terminate(Terminator::Return(None));
            } else {
                lowerer.builder.terminate(Terminator::Trap {
                    message: "generic instance reached end without returning".to_owned(),
                });
            }
        }
        functions.push(lowerer.builder.finish());
    }
    let mut closure_definitions = BTreeMap::new();
    let mut processed_closures = BTreeSet::new();
    while let Some(key) = pending_closures
        .keys()
        .find(|key| !processed_closures.contains(*key))
        .cloned()
    {
        processed_closures.insert(key.clone());
        let task = pending_closures
            .get(&key)
            .cloned()
            .ok_or_else(|| "internal closure scheduling error".to_owned())?;
        closure_definitions.insert(
            task.definition_id.clone(),
            ClosureDefinition {
                definition_id: task.definition_id.clone(),
                environment_id: task.environment_id.clone(),
                source_closure_id: task.closure_id,
                enclosing_symbol: task.enclosing_symbol.clone(),
                signature: task.signature.clone(),
                body_symbol: task.body_symbol.clone(),
                generic_instance: task.generic_instance.clone(),
            },
        );
        let environment = closures
            .environment(&sushi_closures::EnvironmentId(task.environment_id.clone()))
            .ok_or_else(|| {
                format!(
                    "missing closure environment `{}` while lowering closure body",
                    task.environment_id
                )
            })?;
        let mut lowerer = Lowerer::new_closure(
            interface,
            typed,
            mono,
            &constants,
            closures,
            &mut pending_closures,
            &task.body_symbol,
            &task.enclosing_symbol,
            &task.signature,
            &task.substitutions,
            &task.definition_id,
            &task.environment_id,
            environment,
        );
        lowerer.lower_closure_body(&task.closure, &task.signature)?;
        functions.push(lowerer.builder.finish());
    }
    for environment in closure_environments.values() {
        for field in &environment.fields {
            if !type_needs_cleanup_cleanup(interface, &field.ty, 0) {
                continue;
            }
            let symbol =
                closure_environment_drop_symbol(&environment.environment_id, field.field_index);
            let mut lowerer = Lowerer::new(
                interface,
                typed,
                mono,
                &constants,
                closures,
                &mut pending_closures,
                &symbol,
                &Type::Nothing,
                Vec::new(),
            );
            let value = lowerer.builder.parameter(field.ty.clone());
            lowerer.emit_cleanup_complete(value, &field.ty)?;
            lowerer.builder.terminate(Terminator::Return(None));
            functions.push(lowerer.builder.finish());
        }
    }
    // Emit cleanup glue only for concrete recursive types reachable from the
    // lowered module (plus non-generic recursive declarations). Generic
    // templates themselves must not leak `Type::Parameter` into SIR.
    let glue_types = collect_recursive_glue_types(interface, &functions);
    for ty in glue_types {
        let mut lowerer = Lowerer::new(
            interface,
            typed,
            mono,
            &constants,
            closures,
            &mut pending_closures,
            &drop_glue_symbol(&ty),
            &Type::Nothing,
            Vec::new(),
        );
        let param = lowerer.builder.parameter(ty.clone());
        emit_cleanup_glue_body(interface, &mut lowerer.builder, param, &ty)?;
        lowerer.builder.terminate(Terminator::Return(None));
        functions.push(lowerer.builder.finish());
    }
    let (callback_types, map_key_types) = collect_collection_callback_types(interface, &functions);
    for ty in callback_types.iter().cloned() {
        let callback = collection_drop_callback_symbol(&ty);
        let mut lowerer = Lowerer::new(
            interface,
            typed,
            mono,
            &constants,
            closures,
            &mut pending_closures,
            &callback,
            &Type::Nothing,
            Vec::new(),
        );
        let pointer_ty = Type::RawPointer(Box::new(ty.clone()));
        let pointer = lowerer.builder.parameter(pointer_ty);
        if ty != Type::Nothing {
            let value = lowerer.fresh();
            lowerer.builder.emit(Instruction::Load {
                dest: value,
                pointer,
            });
            lowerer.emit_cleanup_complete(value, &ty)?;
        }
        lowerer.builder.terminate(Terminator::Return(None));
        functions.push(lowerer.builder.finish());
    }
    for ty in callback_types.iter().cloned() {
        let callback = collection_clone_callback_symbol(&ty);
        let mut lowerer = Lowerer::new(
            interface,
            typed,
            mono,
            &constants,
            closures,
            &mut pending_closures,
            &callback,
            &Type::Nothing,
            Vec::new(),
        );
        if ty != Type::Text && !lowerer.is_copy(&ty) {
            continue;
        }
        let pointer_ty = Type::RawPointer(Box::new(ty.clone()));
        let source_pointer = lowerer.builder.parameter(pointer_ty.clone());
        let destination_pointer = lowerer.builder.parameter(pointer_ty);
        if ty == Type::Nothing {
            lowerer.builder.terminate(Terminator::Return(None));
            functions.push(lowerer.builder.finish());
            continue;
        }
        let source = lowerer.fresh();
        lowerer.builder.emit(Instruction::Load {
            dest: source,
            pointer: source_pointer,
        });
        let cloned = lowerer.fresh();
        if ty == Type::Text {
            lowerer.builder.emit(Instruction::TextClone {
                dest: cloned,
                source,
            });
        } else {
            lowerer.builder.emit(Instruction::Copy {
                dest: cloned,
                source,
            });
        }
        lowerer.builder.emit(Instruction::Store {
            pointer: destination_pointer,
            value: cloned,
        });
        lowerer.builder.terminate(Terminator::Return(None));
        functions.push(lowerer.builder.finish());
    }
    for ty in map_key_types {
        let mut lowerer = Lowerer::new(
            interface,
            typed,
            mono,
            &constants,
            closures,
            &mut pending_closures,
            &map_hash_callback_symbol(&ty),
            &Type::NaturalNumber,
            Vec::new(),
        );
        let pointer = lowerer
            .builder
            .parameter(Type::RawPointer(Box::new(ty.clone())));
        let value = lowerer.fresh();
        lowerer.builder.emit(Instruction::Load {
            dest: value,
            pointer,
        });
        let hash = if let Some(runtime_hash) = primitive_hash_symbol(&ty) {
            let dest = lowerer.fresh();
            lowerer.builder.emit(Instruction::Call {
                dest: Some(dest),
                callee: runtime_hash.to_owned(),
                arguments: vec![value],
                result: Type::NaturalNumber,
            });
            dest
        } else {
            let implementation = interface
                .implementations
                .iter()
                .find(|implementation| {
                    implementation.contract == "Hashable" && implementation.target == ty
                })
                .ok_or_else(|| {
                    format!("map key type `{ty}` has no native Hashable implementation")
                })?;
            let dest = lowerer.fresh();
            lowerer.builder.emit(Instruction::Call {
                dest: Some(dest),
                callee: impl_symbol(&implementation.contract, &implementation.target, "hash"),
                arguments: vec![value],
                result: Type::NaturalNumber,
            });
            dest
        };
        lowerer.builder.terminate(Terminator::Return(Some(hash)));
        functions.push(lowerer.builder.finish());

        let mut lowerer = Lowerer::new(
            interface,
            typed,
            mono,
            &constants,
            closures,
            &mut pending_closures,
            &map_eq_callback_symbol(&ty),
            &Type::Byte,
            Vec::new(),
        );
        let left_pointer = lowerer
            .builder
            .parameter(Type::RawPointer(Box::new(ty.clone())));
        let right_pointer = lowerer
            .builder
            .parameter(Type::RawPointer(Box::new(ty.clone())));
        let left = lowerer.fresh();
        let right = lowerer.fresh();
        lowerer.builder.emit(Instruction::Load {
            dest: left,
            pointer: left_pointer,
        });
        lowerer.builder.emit(Instruction::Load {
            dest: right,
            pointer: right_pointer,
        });
        let equal = if ty == Type::Text
            || ty.is_integer()
            || matches!(ty, Type::Truth | Type::Handle(_))
        {
            lowerer.builder.binary(BinaryOp::Equal, left, right)
        } else {
            let implementation = interface
                .implementations
                .iter()
                .find(|implementation| {
                    implementation.contract == "Equal" && implementation.target == ty
                })
                .ok_or_else(|| format!("map key type `{ty}` has no native Equal implementation"))?;
            let dest = lowerer.fresh();
            lowerer.builder.emit(Instruction::Call {
                dest: Some(dest),
                callee: impl_symbol(&implementation.contract, &implementation.target, "equals"),
                arguments: vec![left, right],
                result: Type::Truth,
            });
            dest
        };
        let byte = lowerer.fresh();
        lowerer.builder.emit(Instruction::Convert {
            dest: byte,
            value: equal,
            target: Type::Byte,
        });
        lowerer.builder.terminate(Terminator::Return(Some(byte)));
        functions.push(lowerer.builder.finish());
    }
    Ok(Module {
        functions,
        structs: lower_structs(interface),
        enums: lower_enums(interface),
        struct_generics: lower_struct_generics(interface),
        closure_environments,
        closure_definitions,
    })
}

fn drop_glue_symbol(ty: &Type) -> String {
    let mut symbol = String::from("drop_");
    for character in format!("{ty:?}").chars() {
        if character.is_ascii_alphanumeric() || character == '_' {
            symbol.push(character);
        } else {
            symbol.push('_');
        }
    }
    symbol
}

fn closure_environment_drop_symbol(environment_id: &str, field_index: usize) -> String {
    format!("__sushi_closure_env_drop_{environment_id}_{field_index}")
}

fn collection_drop_callback_symbol(ty: &Type) -> String {
    let encoded: String = format!("{ty:?}")
        .bytes()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("__sushi_collection_drop_{encoded}")
}

fn collection_clone_callback_symbol(ty: &Type) -> String {
    let encoded: String = format!("{ty:?}")
        .bytes()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("__sushi_collection_clone_{encoded}")
}

fn map_hash_callback_symbol(ty: &Type) -> String {
    collection_callback_symbol("hash", ty)
}

fn map_eq_callback_symbol(ty: &Type) -> String {
    collection_callback_symbol("eq", ty)
}

fn collection_callback_symbol(kind: &str, ty: &Type) -> String {
    let encoded: String = format!("{ty:?}")
        .bytes()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("__sushi_collection_{kind}_{encoded}")
}

fn primitive_hash_symbol(ty: &Type) -> Option<&'static str> {
    match ty {
        Type::WholeNumber => Some("sushi_hash_whole"),
        Type::NaturalNumber | Type::Handle(_) => Some("sushi_hash_natural"),
        Type::SmallWholeNumber => Some("sushi_hash_small"),
        Type::Byte => Some("sushi_hash_byte"),
        Type::Truth => Some("sushi_hash_truth"),
        Type::Text => Some("sushi_hash_text"),
        _ => None,
    }
}

fn collect_collection_callback_types(
    interface: &ModuleInterface,
    functions: &[sushi_ir::Function],
) -> (Vec<Type>, Vec<Type>) {
    let mut pending = Vec::new();
    for function in functions {
        pending.extend(function.parameters.iter().map(|(_, ty)| ty.clone()));
        pending.push(function.result.clone());
        for block in &function.blocks {
            for instruction in &block.instructions {
                match instruction {
                    Instruction::ConstInt { ty, .. } | Instruction::Alloca { ty, .. } => {
                        pending.push(ty.clone());
                    }
                    Instruction::Call { result, .. } => pending.push(result.clone()),
                    Instruction::Convert { target, .. } => pending.push(target.clone()),
                    Instruction::FieldPtr { field_ty, .. }
                    | Instruction::VariantField { field_ty, .. } => pending.push(field_ty.clone()),
                    Instruction::MakeVariant { ty, .. } | Instruction::AllocBox { ty, .. } => {
                        pending.push(ty.clone());
                    }
                    Instruction::ListNew { element, .. }
                    | Instruction::ListWithCapacity { element, .. }
                    | Instruction::ListLen { element, .. }
                    | Instruction::ListCapacity { element, .. }
                    | Instruction::ListGetPtr { element, .. }
                    | Instruction::ListGetOption { element, .. }
                    | Instruction::ListPush { element, .. }
                    | Instruction::ListPop { element, .. }
                    | Instruction::ListPopFront { element, .. }
                    | Instruction::ListInsertAt { element, .. }
                    | Instruction::ListRemoveAt { element, .. }
                    | Instruction::ListClear { element, .. }
                    | Instruction::ListDestroy { element, .. }
                    | Instruction::ListClone { element, .. } => pending.push(element.clone()),
                    Instruction::MapNew { key, value, .. }
                    | Instruction::MapLen { key, value, .. }
                    | Instruction::MapContains { key, value, .. }
                    | Instruction::MapGetOption { key, value, .. }
                    | Instruction::MapInsert { key, value, .. }
                    | Instruction::MapRemove { key, value, .. }
                    | Instruction::MapClear { key, value, .. }
                    | Instruction::MapDestroy { key, value, .. }
                    | Instruction::MapClone { key, value, .. }
                    | Instruction::MapCapacity { key, value, .. }
                    | Instruction::MapSlotState { key, value, .. }
                    | Instruction::MapSlotKeyPtr { key, value, .. }
                    | Instruction::MapSlotValuePtr { key, value, .. }
                    | Instruction::MapTakeSlotKey { key, value, .. }
                    | Instruction::MapTakeSlotValue { key, value, .. } => {
                        pending.push(key.clone());
                        pending.push(value.clone());
                    }
                    _ => {}
                }
            }
        }
    }
    let mut seen = Vec::new();
    let mut callbacks = Vec::new();
    let mut map_keys = Vec::new();
    while let Some(ty) = pending.pop() {
        if seen.contains(&ty) {
            continue;
        }
        seen.push(ty.clone());
        match &ty {
            Type::List(element) => {
                if !callbacks.contains(element.as_ref()) {
                    callbacks.push((**element).clone());
                }
                pending.push((**element).clone());
            }
            Type::Map(key, value) => {
                if !callbacks.contains(key.as_ref()) {
                    callbacks.push((**key).clone());
                }
                if !callbacks.contains(value.as_ref()) {
                    callbacks.push((**value).clone());
                }
                if !map_keys.contains(key.as_ref()) {
                    map_keys.push((**key).clone());
                }
                pending.push((**key).clone());
                pending.push((**value).clone());
            }
            Type::Boxed(inner)
            | Type::Shared(inner)
            | Type::Option(inner)
            | Type::Array(inner, _)
            | Type::Borrowed(inner)
            | Type::Changing(inner) => pending.push((**inner).clone()),
            Type::Result(ok, error) => {
                pending.push((**ok).clone());
                pending.push((**error).clone());
            }
            _ => {}
        }
        if let Some(fields) = structure_fields_cleanup(interface, &ty) {
            pending.extend(fields.into_iter().map(|(_, field)| field));
        }
        if let Some(variants) = algebraic_variants_cleanup(interface, &ty) {
            pending.extend(variants.into_iter().flatten());
        }
    }
    callbacks.sort_by_key(|ty| format!("{ty:?}"));
    map_keys.sort_by_key(|ty| format!("{ty:?}"));
    (callbacks, map_keys)
}

fn collect_recursive_glue_types(
    interface: &ModuleInterface,
    functions: &[sushi_ir::Function],
) -> Vec<Type> {
    let mut pending: Vec<Type> = Vec::new();
    for structure in interface.structures.values() {
        if structure.generics.is_empty() {
            pending.push(Type::Named {
                name: structure.canonical.clone(),
                arguments: Vec::new(),
            });
        }
    }
    for choice in interface.choices.values() {
        if choice.generics.is_empty() {
            pending.push(Type::Named {
                name: choice.canonical.clone(),
                arguments: Vec::new(),
            });
        }
    }
    for function in functions {
        for (_, ty) in &function.parameters {
            pending.push(ty.clone());
        }
        pending.push(function.result.clone());
        for block in &function.blocks {
            for instruction in &block.instructions {
                match instruction {
                    Instruction::ConstInt { ty, .. } | Instruction::Alloca { ty, .. } => {
                        pending.push(ty.clone());
                    }
                    Instruction::Call { result, .. } => pending.push(result.clone()),
                    Instruction::Convert { target, .. } => pending.push(target.clone()),
                    Instruction::FieldPtr { field_ty, .. }
                    | Instruction::VariantField { field_ty, .. } => {
                        pending.push(field_ty.clone());
                    }
                    Instruction::MakeVariant { ty, .. } | Instruction::AllocBox { ty, .. } => {
                        pending.push(ty.clone());
                    }
                    _ => {}
                }
            }
        }
    }
    let mut glues: Vec<Type> = Vec::new();
    while let Some(ty) = pending.pop() {
        let base = strip_views_cleanup(&ty);
        if base.contains_unresolved() {
            continue;
        }
        if !is_recursive_cleanup_cleanup(interface, &base, &mut Vec::new()) {
            for sub in cleanup_subfields_cleanup(interface, &base) {
                if !cleaned_seen(&glues, &sub) {
                    pending.push(sub);
                }
            }
            continue;
        }
        if glues.contains(&base) {
            continue;
        }
        glues.push(base.clone());
        for sub in cleanup_subfields_cleanup(interface, &base) {
            pending.push(sub);
        }
    }
    glues.sort_by_key(|ty| format!("{ty:?}"));
    glues
}

fn cleaned_seen(glues: &[Type], ty: &Type) -> bool {
    glues.contains(ty)
}

fn lower_enums(interface: &ModuleInterface) -> BTreeMap<String, EnumLayout> {
    interface
        .choices
        .values()
        .map(|choice| {
            (
                choice.canonical.clone(),
                EnumLayout {
                    generics: choice
                        .generics
                        .iter()
                        .map(|generic| generic.name.clone())
                        .collect(),
                    variants: choice
                        .cases
                        .iter()
                        .map(|case| case.fields.iter().map(|field| field.ty.clone()).collect())
                        .collect(),
                },
            )
        })
        .collect()
}

fn lower_struct_generics(interface: &ModuleInterface) -> BTreeMap<String, Vec<String>> {
    interface
        .structures
        .values()
        .map(|structure| {
            (
                structure.canonical.clone(),
                structure
                    .generics
                    .iter()
                    .map(|generic| generic.name.clone())
                    .collect(),
            )
        })
        .collect()
}

fn lower_structs(interface: &ModuleInterface) -> BTreeMap<String, Vec<Type>> {
    let mut structures: BTreeMap<String, Vec<Type>> = interface
        .structures
        .values()
        .map(|structure| {
            (
                structure.canonical.clone(),
                structure
                    .fields
                    .iter()
                    .map(|field| field.ty.clone())
                    .collect(),
            )
        })
        .collect();
    for structure in sushi_hir::interface::prelude_interface()
        .structures
        .into_values()
    {
        structures
            .entry(structure.canonical)
            .or_insert_with(|| structure.fields.into_iter().map(|field| field.ty).collect());
    }
    structures
}

fn impl_symbol(contract: &str, target: &Type, method: &str) -> String {
    implementation_method_symbol(contract, target, method)
}

#[derive(Clone)]
struct PendingClosure {
    definition_id: String,
    environment_id: String,
    body_symbol: String,
    enclosing_symbol: String,
    closure_id: ClosureId,
    closure: ast::ClosureExpression,
    signature: FunctionSignature,
    substitutions: Vec<(String, Type)>,
    generic_instance: Option<ClosureGenericInstance>,
}

#[derive(Clone)]
struct CaptureBinding {
    field_index: u32,
    ty: Type,
}

fn closure_definition_id(environment_id: &str) -> String {
    format!("closure::{environment_id}")
}

fn closure_body_symbol(environment_id: &str) -> String {
    format!("__sushi_closure_body__{environment_id}")
}

fn convert_closure_operation(
    operation: sushi_closures::InitializationOperation,
) -> ClosureCaptureOperation {
    match operation {
        sushi_closures::InitializationOperation::Copy => ClosureCaptureOperation::Copy,
        sushi_closures::InitializationOperation::Move => ClosureCaptureOperation::Move,
    }
}

fn convert_closure_state(state: sushi_closures::OwnershipState) -> SirClosureState {
    match state {
        sushi_closures::OwnershipState::Uninitialized => SirClosureState::Uninitialized,
        sushi_closures::OwnershipState::Initialized => SirClosureState::Initialized,
        sushi_closures::OwnershipState::Moved => SirClosureState::Moved,
    }
}

fn convert_closure_environments(
    program: &ClosureEnvironmentProgram,
) -> BTreeMap<String, SirClosureEnvironment> {
    program
        .environments
        .iter()
        .map(|(id, environment)| {
            let fields = environment
                .fields
                .iter()
                .map(|field| SirClosureField {
                    field_index: field.field_index,
                    variable: field.variable,
                    name: field.name.clone(),
                    ty: field.ty.clone(),
                    ownership: field.ownership,
                    span: field.span,
                    offset: field.offset,
                    size: field.size,
                    align: field.align,
                    requires_initialization: field.requires_initialization,
                })
                .collect();
            let storage_policy = match environment.storage_policy {
                sushi_closures::StoragePolicy::NoStorage => SirClosureStoragePolicy::NoStorage,
                sushi_closures::StoragePolicy::Stack => SirClosureStoragePolicy::Stack,
                sushi_closures::StoragePolicy::Heap => SirClosureStoragePolicy::Heap,
                sushi_closures::StoragePolicy::Deferred => SirClosureStoragePolicy::Deferred,
            };
            let steps = environment
                .initialization
                .steps
                .iter()
                .map(|step| {
                    let source = match &step.source {
                        sushi_closures::InitializationSource::Binding {
                            variable,
                            name,
                            span,
                        } => SirClosureSource::Binding {
                            variable: *variable,
                            name: name.clone(),
                            span: *span,
                        },
                        sushi_closures::InitializationSource::EnclosingField {
                            environment_id,
                            closure_id,
                            field_index,
                        } => SirClosureSource::EnclosingField {
                            environment_id: environment_id.as_str().to_owned(),
                            closure_id: *closure_id,
                            field_index: *field_index,
                        },
                    };
                    SirClosureStep {
                        order: step.order,
                        field_index: step.field_index,
                        field_name: step.field_name.clone(),
                        field_type: step.field_type.clone(),
                        operation: convert_closure_operation(step.operation),
                        source,
                        source_state_before: convert_closure_state(step.source_state_before),
                        source_state_after: convert_closure_state(step.source_state_after),
                        field_state_before: convert_closure_state(step.field_state_before),
                        field_state_after: convert_closure_state(step.field_state_after),
                        span: step.span,
                    }
                })
                .collect();
            let metadata = SirClosureEnvironment {
                environment_id: environment.environment_id.as_str().to_owned(),
                closure_id: environment.closure_id,
                enclosing_symbol: environment.enclosing_symbol.clone(),
                generic_instance: environment.generic_instance.as_ref().map(|instance| {
                    ClosureGenericInstance {
                        canonical: instance.canonical.clone(),
                        symbol: instance.symbol.clone(),
                        arguments: instance.arguments.clone(),
                        substitutions: instance.substitutions.clone(),
                    }
                }),
                fields,
                layout: SirClosureLayout {
                    target: environment.layout.target.clone(),
                    size: environment.layout.size,
                    align: environment.layout.align,
                },
                storage_policy,
                parent_closure: environment.parent_closure,
                parent_environment: environment
                    .parent_environment
                    .as_ref()
                    .map(|parent| parent.as_str().to_owned()),
                nested_environments: environment
                    .nested_environments
                    .iter()
                    .map(|child| child.as_str().to_owned())
                    .collect(),
                initialization: SirClosurePlan {
                    environment_id: environment
                        .initialization
                        .environment_id
                        .as_str()
                        .to_owned(),
                    steps,
                    initial_field_states: environment
                        .initialization
                        .initial_field_states
                        .iter()
                        .map(|state| convert_closure_state(*state))
                        .collect(),
                    final_field_states: environment
                        .initialization
                        .final_field_states
                        .iter()
                        .map(|state| convert_closure_state(*state))
                        .collect(),
                    prefix_only: environment.initialization.partial_policy.is_prefix_only(),
                },
            };
            (id.as_str().to_owned(), metadata)
        })
        .collect()
}

#[derive(Default, Clone)]
struct LowerScope {
    locals: BTreeMap<String, (ValueId, Type)>,
    variables: BTreeMap<sushi_syntax::ast::NodeId, (ValueId, Type)>,
    order: Vec<String>,
}

#[derive(Clone)]
struct DropFlag {
    path: Vec<String>,
    ty: Type,
    flag: ValueId,
}

#[derive(Clone)]
struct LocalDropInfo {
    alive: ValueId,
    actions: Vec<DropFlag>,
}

struct Lowerer<'a> {
    interface: &'a ModuleInterface,
    typed: &'a TypedProgram,
    mono: &'a MonoProgram,
    constants: &'a BTreeMap<String, &'a Expression>,
    closures: &'a ClosureEnvironmentProgram,
    pending_closures: &'a mut BTreeMap<String, PendingClosure>,
    builder: FunctionBuilder,
    scopes: Vec<LowerScope>,
    loops: Vec<(BlockId, BlockId, usize)>,
    lowering_constant: Vec<String>,
    drop_info: BTreeMap<ValueId, LocalDropInfo>,
    dead_places: BTreeMap<ValueId, BTreeSet<Vec<String>>>,
    /// Concrete type substitutions for a monomorphized generic instance.
    substitutions: Vec<(String, Type)>,
    /// Actual enclosing symbol used to look up concrete closure instances.
    enclosing_symbol: String,
    /// Variables bound to concrete closure stack slots.
    closure_slots: BTreeMap<ValueId, String>,
    /// Ordinary local slots holding structural function values.
    function_slots: BTreeSet<ValueId>,
    /// Immutable capture bindings for a closure body's hidden environment.
    captures: BTreeMap<String, CaptureBinding>,
    /// Hidden environment SSA parameter and identity for closure bodies.
    closure_environment: Option<(String, ValueId)>,
    text_expression_depth: usize,
    text_temporaries: Vec<ValueId>,
}

fn strip_views_cleanup(ty: &Type) -> Type {
    match ty {
        Type::Borrowed(inner) | Type::Changing(inner) => strip_views_cleanup(inner),
        other => other.clone(),
    }
}

fn structure_fields_cleanup(interface: &ModuleInterface, ty: &Type) -> Option<Vec<(String, Type)>> {
    let Type::Named { name, arguments } = strip_views_cleanup(ty) else {
        return None;
    };
    let structure = interface
        .structures
        .values()
        .find(|structure| structure.canonical == name)
        .cloned()
        .or_else(|| {
            sushi_hir::interface::prelude_interface()
                .structures
                .remove(&name)
        })?;
    let substitutions: Vec<(String, Type)> = structure
        .generics
        .iter()
        .map(|generic| generic.name.clone())
        .zip(arguments)
        .collect();
    Some(
        structure
            .fields
            .iter()
            .map(|field| (field.name.clone(), field.ty.substitute(&substitutions)))
            .collect(),
    )
}

fn algebraic_variants_cleanup(interface: &ModuleInterface, ty: &Type) -> Option<Vec<Vec<Type>>> {
    match strip_views_cleanup(ty) {
        Type::Option(inner) => Some(vec![vec![*inner], Vec::new()]),
        Type::Result(success, failure) => Some(vec![vec![*success], vec![*failure]]),
        Type::Named { name, arguments } => {
            let choice = interface
                .choices
                .values()
                .find(|choice| choice.canonical == name)?;
            let substitutions: Vec<(String, Type)> = choice
                .generics
                .iter()
                .map(|generic| generic.name.clone())
                .zip(arguments)
                .collect();
            Some(
                choice
                    .cases
                    .iter()
                    .map(|case| {
                        case.fields
                            .iter()
                            .map(|field| field.ty.substitute(&substitutions))
                            .collect()
                    })
                    .collect(),
            )
        }
        _ => None,
    }
}

fn find_cleanup_impl(
    interface: &ModuleInterface,
    ty: &Type,
) -> Option<sushi_hir::interface::ImplementationInfo> {
    let base = strip_views_cleanup(ty);
    interface
        .implementations
        .iter()
        .find(|implementation| {
            implementation.contract == "Cleanup"
                && strip_views_cleanup(&implementation.target) == base
        })
        .cloned()
}

fn type_needs_cleanup_cleanup(interface: &ModuleInterface, ty: &Type, depth: u32) -> bool {
    if depth > 32 {
        return false;
    }
    let base = strip_views_cleanup(ty);
    if matches!(
        base,
        Type::Text | Type::Boxed(_) | Type::List(_) | Type::Map(_, _)
    ) {
        return true;
    }
    if find_cleanup_impl(interface, &base).is_some() {
        return true;
    }
    if let Some(fields) = structure_fields_cleanup(interface, &base) {
        return fields
            .iter()
            .any(|(_, field_ty)| type_needs_cleanup_cleanup(interface, field_ty, depth + 1));
    }
    if let Some(variants) = algebraic_variants_cleanup(interface, &base) {
        return variants.iter().any(|fields| {
            fields
                .iter()
                .any(|field_ty| type_needs_cleanup_cleanup(interface, field_ty, depth + 1))
        });
    }
    false
}

fn cleanup_self_cycle(
    interface: &ModuleInterface,
    base: &Type,
    seen: &mut Vec<Type>,
    target: &Type,
) -> bool {
    for sub in cleanup_subfields_cleanup(interface, base) {
        let sub_base = strip_views_cleanup(&sub);
        if &sub_base == target {
            return true;
        }
        if seen.contains(&sub_base) {
            continue;
        }
        seen.push(sub_base.clone());
        if cleanup_self_cycle(interface, &sub_base, seen, target) {
            return true;
        }
    }
    false
}

fn is_recursive_cleanup_cleanup(
    interface: &ModuleInterface,
    ty: &Type,
    seen: &mut Vec<Type>,
) -> bool {
    let _ = seen;
    let base = strip_views_cleanup(ty);
    cleanup_self_cycle(interface, &base, &mut Vec::new(), &base)
}

fn cleanup_subfields_cleanup(interface: &ModuleInterface, ty: &Type) -> Vec<Type> {
    let base = strip_views_cleanup(ty);
    if let Type::Boxed(inner) = &base {
        return vec![(**inner).clone()];
    }
    if let Type::List(inner) = &base {
        return vec![(**inner).clone()];
    }
    if let Type::Map(key, value) = &base {
        return vec![(**key).clone(), (**value).clone()];
    }
    if let Some(fields) = structure_fields_cleanup(interface, &base) {
        return fields.iter().map(|(_, ty)| ty.clone()).collect();
    }
    if let Some(variants) = algebraic_variants_cleanup(interface, &base) {
        return variants.iter().flatten().cloned().collect();
    }
    Vec::new()
}

fn emit_cleanup_glue_value(
    interface: &ModuleInterface,
    builder: &mut FunctionBuilder,
    value: ValueId,
    ty: &Type,
) -> Result<(), String> {
    if is_recursive_cleanup_cleanup(interface, ty, &mut Vec::new()) {
        let symbol = drop_glue_symbol(ty);
        builder.emit(Instruction::Call {
            dest: None,
            callee: symbol,
            arguments: vec![value],
            result: Type::Nothing,
        });
        return Ok(());
    }
    emit_cleanup_glue_body(interface, builder, value, ty)
}

fn emit_cleanup_glue_body(
    interface: &ModuleInterface,
    builder: &mut FunctionBuilder,
    value: ValueId,
    ty: &Type,
) -> Result<(), String> {
    let base = strip_views_cleanup(ty);
    if base == Type::Text {
        builder.emit(Instruction::TextDrop { value });
        return Ok(());
    }
    if let Type::Boxed(inner) = &base {
        let inner_value = builder.fresh_value();
        builder.emit(Instruction::Load {
            dest: inner_value,
            pointer: value,
        });
        emit_cleanup_glue_value(interface, builder, inner_value, inner)?;
        builder.emit(Instruction::FreeBox { value });
        return Ok(());
    }
    if let Type::List(element) = &base {
        let dest = builder.fresh_value();
        builder.emit(Instruction::ListDestroy {
            dest,
            list: value,
            element: (**element).clone(),
            drop_callback: collection_drop_callback_symbol(element),
        });
        return Ok(());
    }
    if let Type::Map(key, value_ty) = &base {
        let dest = builder.fresh_value();
        builder.emit(Instruction::MapDestroy {
            dest,
            map: value,
            key: (**key).clone(),
            value: (**value_ty).clone(),
            key_drop_callback: collection_drop_callback_symbol(key),
            value_drop_callback: collection_drop_callback_symbol(value_ty),
        });
        return Ok(());
    }
    if let Some(implementation) = find_cleanup_impl(interface, &base) {
        let symbol = impl_symbol(&implementation.contract, &implementation.target, "clean_up");
        builder.emit(Instruction::Call {
            dest: None,
            callee: symbol,
            arguments: vec![value],
            result: Type::Nothing,
        });
    }
    if let Some(fields) = structure_fields_cleanup(interface, &base) {
        let temp = builder.fresh_value();
        builder.emit(Instruction::Alloca {
            dest: temp,
            ty: base.clone(),
        });
        builder.emit(Instruction::Store {
            pointer: temp,
            value,
        });
        for (index, (_, field_ty)) in fields.iter().enumerate() {
            if !type_needs_cleanup_cleanup(interface, field_ty, 0) {
                continue;
            }
            let ptr = builder.fresh_value();
            builder.emit(Instruction::FieldPtr {
                dest: ptr,
                base: temp,
                index: index as u32,
                field_ty: field_ty.clone(),
            });
            let field_value = builder.fresh_value();
            builder.emit(Instruction::Load {
                dest: field_value,
                pointer: ptr,
            });
            emit_cleanup_glue_value(interface, builder, field_value, field_ty)?;
        }
        return Ok(());
    }
    let Some(variants) = algebraic_variants_cleanup(interface, &base) else {
        return Ok(());
    };
    if variants.is_empty() {
        return Ok(());
    }
    let tag = builder.fresh_value();
    builder.emit(Instruction::VariantTag { dest: tag, value });
    let join = builder.create_block("cleanup_enum_end");
    for (variant_index, fields) in variants.iter().enumerate() {
        let match_block = builder.create_block("cleanup_enum_variant");
        let next_block = builder.create_block("cleanup_enum_next");
        if variant_index + 1 == variants.len() {
            builder.terminate(Terminator::Jump(match_block));
        } else {
            let expected = builder.const_int(variant_index as i64, Type::WholeNumber);
            let condition = builder.binary(BinaryOp::Equal, tag, expected);
            builder.terminate(Terminator::Branch {
                condition,
                then_block: match_block,
                else_block: next_block,
            });
        }
        builder.select_block(match_block);
        let mut filtered_index = 0usize;
        for field_ty in fields.iter() {
            if matches!(field_ty, Type::Nothing) {
                continue;
            }
            if !type_needs_cleanup_cleanup(interface, field_ty, 0) {
                filtered_index += 1;
                continue;
            }
            let field_value = builder.fresh_value();
            builder.emit(Instruction::VariantField {
                dest: field_value,
                value,
                tag: variant_index as u32,
                index: filtered_index as u32,
                field_ty: field_ty.clone(),
            });
            emit_cleanup_glue_value(interface, builder, field_value, field_ty)?;
            filtered_index += 1;
        }
        builder.terminate(Terminator::Jump(join));
        builder.select_block(next_block);
    }
    builder.terminate(Terminator::Jump(join));
    builder.select_block(join);
    Ok(())
}

impl<'a> Lowerer<'a> {
    #[allow(clippy::too_many_arguments)]
    fn new(
        interface: &'a ModuleInterface,
        typed: &'a TypedProgram,
        mono: &'a MonoProgram,
        constants: &'a BTreeMap<String, &'a Expression>,
        closures: &'a ClosureEnvironmentProgram,
        pending_closures: &'a mut BTreeMap<String, PendingClosure>,
        name: &str,
        result: &Type,
        substitutions: Vec<(String, Type)>,
    ) -> Self {
        Self {
            interface,
            typed,
            mono,
            constants,
            closures,
            pending_closures,
            builder: FunctionBuilder::new(name.to_owned(), result.clone()),
            scopes: vec![LowerScope::default()],
            loops: Vec::new(),
            lowering_constant: Vec::new(),
            drop_info: BTreeMap::new(),
            dead_places: BTreeMap::new(),
            substitutions,
            enclosing_symbol: name.to_owned(),
            closure_slots: BTreeMap::new(),
            function_slots: BTreeSet::new(),
            captures: BTreeMap::new(),
            closure_environment: None,
            text_expression_depth: 0,
            text_temporaries: Vec::new(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn new_closure(
        interface: &'a ModuleInterface,
        typed: &'a TypedProgram,
        mono: &'a MonoProgram,
        constants: &'a BTreeMap<String, &'a Expression>,
        closures: &'a ClosureEnvironmentProgram,
        pending_closures: &'a mut BTreeMap<String, PendingClosure>,
        body_symbol: &str,
        enclosing_symbol: &str,
        signature: &FunctionSignature,
        substitutions: &[(String, Type)],
        definition_id: &str,
        environment_id: &str,
        environment: &sushi_closures::ClosureEnvironment,
    ) -> Self {
        let mut builder = FunctionBuilder::new(body_symbol.to_owned(), signature.result.clone());
        let environment_parameter = builder
            .closure_environment_parameter(definition_id.to_owned(), environment_id.to_owned());
        let captures = environment
            .fields
            .iter()
            .map(|field| {
                (
                    field.name.clone(),
                    CaptureBinding {
                        field_index: field.field_index as u32,
                        ty: field.ty.clone(),
                    },
                )
            })
            .collect();
        Self {
            interface,
            typed,
            mono,
            constants,
            closures,
            pending_closures,
            builder,
            scopes: vec![LowerScope::default()],
            loops: Vec::new(),
            lowering_constant: Vec::new(),
            drop_info: BTreeMap::new(),
            dead_places: BTreeMap::new(),
            substitutions: substitutions.to_vec(),
            enclosing_symbol: enclosing_symbol.to_owned(),
            closure_slots: BTreeMap::new(),
            function_slots: BTreeSet::new(),
            captures,
            closure_environment: Some((environment_id.to_owned(), environment_parameter)),
            text_expression_depth: 0,
            text_temporaries: Vec::new(),
        }
    }

    fn fresh(&mut self) -> ValueId {
        self.builder.fresh_value()
    }

    fn register_text_temporary(&mut self, value: ValueId) {
        self.text_temporaries.push(value);
    }

    fn take_text_temporary(&mut self, value: ValueId) -> bool {
        let Some(index) = self
            .text_temporaries
            .iter()
            .rposition(|temporary| *temporary == value)
        else {
            return false;
        };
        self.text_temporaries.remove(index);
        true
    }

    fn clone_problem_into(
        &mut self,
        source: ValueId,
        destination: ValueId,
        ty: &Type,
    ) -> Result<(), String> {
        let fields = self
            .structure_fields(ty)
            .ok_or_else(|| "Problem has no native structure layout".to_owned())?;
        let source_slot = self.fresh();
        self.builder.emit(Instruction::Alloca {
            dest: source_slot,
            ty: ty.clone(),
        });
        self.builder.emit(Instruction::Store {
            pointer: source_slot,
            value: source,
        });
        let destination_slot = self.fresh();
        self.builder.emit(Instruction::Alloca {
            dest: destination_slot,
            ty: ty.clone(),
        });
        for (index, (_, field_ty)) in fields.iter().enumerate() {
            if *field_ty == Type::Nothing {
                continue;
            }
            let source_pointer = self.fresh();
            self.builder.emit(Instruction::FieldPtr {
                dest: source_pointer,
                base: source_slot,
                index: index as u32,
                field_ty: field_ty.clone(),
            });
            let field_value = self.fresh();
            self.builder.emit(Instruction::Load {
                dest: field_value,
                pointer: source_pointer,
            });
            let cloned = self.fresh();
            if *field_ty == Type::Text {
                self.builder.emit(Instruction::TextClone {
                    dest: cloned,
                    source: field_value,
                });
            } else if self.is_copy(field_ty) {
                self.builder.emit(Instruction::Copy {
                    dest: cloned,
                    source: field_value,
                });
            } else {
                return Err(format!(
                    "native deep clone is not yet supported for Problem field `{field_ty}`"
                ));
            }
            let destination_pointer = self.fresh();
            self.builder.emit(Instruction::FieldPtr {
                dest: destination_pointer,
                base: destination_slot,
                index: index as u32,
                field_ty: field_ty.clone(),
            });
            self.builder.emit(Instruction::Store {
                pointer: destination_pointer,
                value: cloned,
            });
        }
        self.builder.emit(Instruction::Load {
            dest: destination,
            pointer: destination_slot,
        });
        Ok(())
    }

    fn drop_text_temporaries_except(&mut self, keep: Option<ValueId>) {
        let temporaries = std::mem::take(&mut self.text_temporaries);
        let mut retained = false;
        for temporary in temporaries.into_iter().rev() {
            if Some(temporary) == keep {
                retained = true;
            } else {
                self.builder
                    .emit(Instruction::TextDrop { value: temporary });
            }
        }
        if retained {
            self.text_temporaries
                .push(keep.expect("retained Text temporary"));
        }
    }

    fn lower_closure_body(
        &mut self,
        closure: &ast::ClosureExpression,
        signature: &FunctionSignature,
    ) -> Result<(), String> {
        for (parameter, ty) in closure.parameters.iter().zip(&signature.parameters) {
            let value = self.builder.parameter(ty.clone());
            let is_view = matches!(ty, Type::Borrowed(_) | Type::Changing(_));
            let storage_ty = self.strip_views(ty);
            let slot = self.declare_parameter(&parameter.name.name, storage_ty.clone(), value);
            self.record_variable(parameter.name.id, slot, storage_ty.clone());
            if !is_view {
                if matches!(storage_ty, Type::Function { .. }) {
                    self.function_slots.insert(slot);
                } else {
                    self.configure_drops(slot, &storage_ty, true);
                }
            }
        }
        match &closure.body {
            ast::ClosureBody::Expression(expression) => {
                if signature.result == Type::Nothing {
                    let _ = self.lower_expression(expression)?;
                    self.emit_drop_scope(0);
                    self.builder.terminate(Terminator::Return(None));
                } else {
                    let value = self.lower_owned_value(expression)?;
                    self.emit_drop_scope(0);
                    self.builder.terminate(Terminator::Return(Some(value)));
                }
            }
            ast::ClosureBody::Block(block) => {
                let falls = self.lower_block(block)?;
                if falls {
                    self.emit_drop_scope(0);
                    if signature.result == Type::Nothing {
                        self.builder.terminate(Terminator::Return(None));
                    } else {
                        self.builder.terminate(Terminator::Trap {
                            message: "closure body reached end without returning".to_owned(),
                        });
                    }
                }
            }
        }
        Ok(())
    }

    fn declare_parameter(&mut self, name: &str, ty: Type, value: ValueId) -> ValueId {
        let slot = self.fresh();
        self.builder.emit(Instruction::Alloca {
            dest: slot,
            ty: ty.clone(),
        });
        self.builder.emit(Instruction::Reinitialize {
            pointer: slot,
            value,
        });
        self.declare(name, slot, ty);
        slot
    }

    fn declare(&mut self, name: &str, slot: ValueId, ty: Type) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.locals.insert(name.to_owned(), (slot, ty));
            scope.order.push(name.to_owned());
        }
    }

    fn record_variable(&mut self, id: sushi_syntax::ast::NodeId, slot: ValueId, ty: Type) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.variables.insert(id, (slot, ty));
        }
    }

    fn declare_variable(
        &mut self,
        name: &str,
        id: sushi_syntax::ast::NodeId,
        slot: ValueId,
        ty: Type,
    ) {
        self.declare(name, slot, ty.clone());
        self.record_variable(id, slot, ty);
    }

    fn local_by_variable(&self, variable: VariableId) -> Option<(ValueId, Type)> {
        let target = variable.node_id();
        for scope in self.scopes.iter().rev() {
            if let Some(slot) = scope.variables.get(&target) {
                return Some(slot.clone());
            }
        }
        None
    }

    fn unwrap_parenthesized<'b>(&self, mut expression: &'b Expression) -> &'b Expression {
        while let ExpressionKind::Parenthesized(inner) = &expression.kind {
            expression = inner;
        }
        expression
    }

    fn lower_closure_value(
        &mut self,
        expression: &Expression,
        closure: &ast::ClosureExpression,
    ) -> Result<(ValueId, String, FunctionSignature), String> {
        let closure_id = ClosureId(expression.id);
        let Some(environment) = self
            .closures
            .environment_for_closure(&self.enclosing_symbol, closure_id)
        else {
            return Err(format!(
                "missing concrete closure environment for closure {:?} in `{}`",
                closure_id, self.enclosing_symbol
            ));
        };
        let expr_ty = self.expr_type(expression)?;
        let Some(signature) = FunctionSignature::from_function_type(&expr_ty) else {
            return Err(format!(
                "closure expression {:?} does not have a function type, found `{expr_ty}`",
                closure_id
            ));
        };
        if signature.parameters.iter().any(Type::contains_unresolved)
            || signature.result.contains_unresolved()
        {
            return Err(format!(
                "closure expression {:?} in `{}` has unresolved signature `{expr_ty}`",
                closure_id, self.enclosing_symbol
            ));
        }
        if closure.parameters.len() != signature.parameters.len() {
            return Err(format!(
                "closure expression {:?} has {} parameter(s), signature expects {}",
                closure_id,
                closure.parameters.len(),
                signature.parameters.len()
            ));
        }
        let environment_id = environment.environment_id.as_str().to_owned();
        let definition_id = closure_definition_id(&environment_id);
        let body_symbol = closure_body_symbol(&environment_id);
        let generic_instance =
            environment
                .generic_instance
                .as_ref()
                .map(|instance| ClosureGenericInstance {
                    canonical: instance.canonical.clone(),
                    symbol: instance.symbol.clone(),
                    arguments: instance.arguments.clone(),
                    substitutions: instance.substitutions.clone(),
                });
        self.pending_closures
            .entry(definition_id.clone())
            .or_insert_with(|| PendingClosure {
                definition_id: definition_id.clone(),
                environment_id: environment_id.clone(),
                body_symbol,
                enclosing_symbol: environment.enclosing_symbol.clone(),
                closure_id,
                closure: closure.clone(),
                signature: signature.clone(),
                substitutions: self.substitutions.clone(),
                generic_instance,
            });
        let env_value = self.fresh();
        self.builder.emit(Instruction::ClosureEnvironmentCreate {
            dest: env_value,
            environment: environment_id,
        });
        for step in &environment.initialization.steps {
            let operation = convert_closure_operation(step.operation);
            let source = match &step.source {
                sushi_closures::InitializationSource::Binding { variable, name, .. } => {
                    let Some((slot, slot_ty)) = self.local_by_variable(*variable) else {
                        return Err(format!(
                            "closure capture `{name}` ({variable:?}) cannot be resolved to an enclosing local in `{}`",
                            self.enclosing_symbol
                        ));
                    };
                    if self.closure_slots.contains_key(&slot) {
                        return Err(format!(
                            "unsupported closure capture `{name}`: concrete closure slots cannot be captured into an environment"
                        ));
                    }
                    if self.strip_views(&slot_ty) != self.strip_views(&step.field_type) {
                        return Err(format!(
                            "closure capture `{name}` has local type `{slot_ty}`, expected environment field type `{}`",
                            step.field_type
                        ));
                    }
                    let value = match operation {
                        ClosureCaptureOperation::Copy => {
                            let dest = self.fresh();
                            self.builder.emit(Instruction::Load {
                                dest,
                                pointer: slot,
                            });
                            dest
                        }
                        ClosureCaptureOperation::Move => {
                            let dest = self.fresh();
                            self.builder.emit(Instruction::MoveOut {
                                dest,
                                pointer: slot,
                            });
                            self.clear_drop_flags(slot, &[]);
                            self.mark_dead(slot, &[]);
                            dest
                        }
                    };
                    ClosureCaptureSource::Value(value)
                }
                sushi_closures::InitializationSource::EnclosingField {
                    environment_id: source_env_id,
                    field_index: source_field_index,
                    ..
                } => {
                    let Some((current_env_id, current_env_param)) = &self.closure_environment
                    else {
                        return Err(format!(
                            "nested closure capture `{}` requires enclosing environment `{}`",
                            step.field_name,
                            source_env_id.as_str()
                        ));
                    };
                    if current_env_id != source_env_id.as_str() {
                        return Err(format!(
                            "nested closure capture `{}` expects enclosing environment `{}`, found `{current_env_id}`",
                            step.field_name,
                            source_env_id.as_str()
                        ));
                    }
                    ClosureCaptureSource::EnclosingField {
                        environment: *current_env_param,
                        field_index: *source_field_index as u32,
                    }
                }
            };
            self.builder
                .emit(Instruction::ClosureEnvironmentInitializeField {
                    environment: env_value,
                    field_index: step.field_index as u32,
                    operation,
                    source,
                });
        }
        self.builder.emit(Instruction::ClosureEnvironmentFinish {
            environment: env_value,
        });
        let closure_value = self.fresh();
        self.builder.emit(Instruction::ClosureConstruct {
            dest: closure_value,
            definition: definition_id.clone(),
            environment: env_value,
        });
        Ok((closure_value, definition_id, signature))
    }

    fn subst_ty(&self, ty: &Type) -> Type {
        ty.substitute(&self.substitutions)
    }

    fn binding_type(&self, id: &sushi_syntax::ast::NodeId) -> Option<Type> {
        self.typed
            .binding_types
            .get(id)
            .cloned()
            .map(|ty| self.subst_ty(&ty))
    }

    fn expr_type(&self, expression: &Expression) -> Result<Type, String> {
        self.typed
            .type_of(expression.id)
            .cloned()
            .map(|ty| self.subst_ty(&ty))
            .ok_or_else(|| {
                format!(
                    "missing inferred type for expression at {:?}",
                    expression.span
                )
            })
    }

    fn local(&self, name: &str) -> Option<(ValueId, Type)> {
        for scope in self.scopes.iter().rev() {
            if let Some(slot) = scope.locals.get(name) {
                return Some(slot.clone());
            }
        }
        None
    }

    fn local_type_by_slot(&self, slot: ValueId) -> Option<Type> {
        for scope in self.scopes.iter().rev() {
            for (candidate, ty) in scope.locals.values() {
                if *candidate == slot {
                    return Some(ty.clone());
                }
            }
        }
        None
    }

    fn strip_views(&self, ty: &Type) -> Type {
        match ty {
            Type::Borrowed(inner) | Type::Changing(inner) => self.strip_views(inner),
            other => other.clone(),
        }
    }

    fn find_structure(&self, ty: &Type) -> Option<StructureInfo> {
        let Type::Named { name, .. } = self.strip_views(ty) else {
            return None;
        };
        self.interface
            .structures
            .values()
            .find(|structure| structure.canonical == name)
            .cloned()
            .or_else(|| {
                sushi_hir::interface::prelude_interface()
                    .structures
                    .remove(&name)
            })
    }

    fn find_impl(&self, contract: &str, ty: &Type) -> Option<ImplementationInfo> {
        let base = self.strip_views(ty);
        self.interface
            .implementations
            .iter()
            .find(|implementation| {
                implementation.contract == contract
                    && self.strip_views(&implementation.target) == base
            })
            .cloned()
    }

    fn find_method_impl(&self, ty: &Type, method: &str) -> Option<(String, MethodInfo)> {
        let base = self.strip_views(ty);
        for implementation in &self.interface.implementations {
            if self.strip_views(&implementation.target) != base {
                continue;
            }
            if let Some(info) = implementation
                .methods
                .iter()
                .find(|candidate| candidate.name == method)
            {
                return Some((implementation.contract.clone(), info.clone()));
            }
        }
        None
    }

    /// Lowers a compiler-known contract method on a concrete built-in type.
    /// Returns `Ok(None)` when the method is not a built-in contract operation.
    fn lower_builtin_contract_method(
        &mut self,
        method: &str,
        base: &Type,
        receiver_expr: &Expression,
        arguments: &[ast::Argument],
        tokens: &mut Vec<ValueId>,
    ) -> Result<Option<ValueId>, String> {
        let numeric = matches!(
            base,
            Type::WholeNumber
                | Type::NaturalNumber
                | Type::SmallWholeNumber
                | Type::Byte
                | Type::Decimal
        );
        match method {
            "to_text" => {
                let value = self.lower_view_value(receiver_expr, false, tokens)?;
                match base {
                    Type::WholeNumber
                    | Type::NaturalNumber
                    | Type::SmallWholeNumber
                    | Type::Byte
                    | Type::Decimal
                    | Type::Truth => {
                        let dest = self.fresh();
                        self.builder.emit(Instruction::Convert {
                            dest,
                            value,
                            target: Type::Text,
                        });
                        self.register_text_temporary(dest);
                        Ok(Some(dest))
                    }
                    Type::Text => {
                        let dest = self.fresh();
                        self.builder.emit(Instruction::TextClone {
                            dest,
                            source: value,
                        });
                        self.register_text_temporary(dest);
                        Ok(Some(dest))
                    }
                    _ => Ok(None),
                }
            }
            "clone" => {
                if !arguments.is_empty() {
                    return Ok(None);
                }
                let cloneable = *base == Type::Text || self.is_copy(base);
                if !cloneable {
                    return Ok(None);
                }
                let value = self.lower_view_value(receiver_expr, false, tokens)?;
                let dest = self.fresh();
                if *base == Type::Text {
                    self.builder.emit(Instruction::TextClone {
                        dest,
                        source: value,
                    });
                    self.register_text_temporary(dest);
                } else {
                    self.builder.emit(Instruction::Copy {
                        dest,
                        source: value,
                    });
                }
                Ok(Some(dest))
            }
            "equals" | "add" | "subtract" | "multiply" | "divide" | "remainder" => {
                let Some(argument) = arguments.first() else {
                    return Ok(None);
                };
                if arguments.len() != 1 {
                    return Ok(None);
                }
                let supported = match method {
                    "equals" => {
                        numeric
                            || matches!(
                                base,
                                Type::Truth | Type::Text | Type::Nothing | Type::Handle(_)
                            )
                    }
                    _ => numeric,
                };
                if !supported {
                    return Ok(None);
                }
                let left = self.lower_view_value(receiver_expr, false, tokens)?;
                let right = self.lower_view_value(&argument.value, false, tokens)?;
                let op = match method {
                    "equals" => BinaryOp::Equal,
                    "add" => BinaryOp::Add,
                    "subtract" => BinaryOp::Subtract,
                    "multiply" => BinaryOp::Multiply,
                    "divide" => BinaryOp::Divide,
                    "remainder" => BinaryOp::Remainder,
                    _ => unreachable!("handled methods"),
                };
                Ok(Some(self.builder.binary(op, left, right)))
            }
            "negate" | "invert" => {
                if !arguments.is_empty() || !numeric && method == "negate" {
                    return Ok(None);
                }
                if method == "invert" && !base.is_integer() {
                    return Ok(None);
                }
                let value = self.lower_view_value(receiver_expr, false, tokens)?;
                let dest = self.fresh();
                let op = if method == "negate" {
                    UnaryOp::Negate
                } else {
                    UnaryOp::BitwiseNot
                };
                self.builder.emit(Instruction::Unary {
                    dest,
                    op,
                    operand: value,
                });
                Ok(Some(dest))
            }
            _ => Ok(None),
        }
    }

    fn is_copy(&self, ty: &Type) -> bool {
        match ty {
            Type::WholeNumber
            | Type::NaturalNumber
            | Type::SmallWholeNumber
            | Type::Byte
            | Type::Decimal
            | Type::Truth
            | Type::Nothing
            | Type::RawPointer(_)
            | Type::Handle(_)
            | Type::Error => true,
            Type::Array(inner, _)
            | Type::Option(inner)
            | Type::Borrowed(inner)
            | Type::Changing(inner) => self.is_copy(inner),
            Type::Result(a, b) => self.is_copy(a) && self.is_copy(b),
            Type::Named { name, .. } => {
                if let Some(implementation) = self.find_impl("Cleanup", ty) {
                    let _ = implementation;
                    return false;
                }
                if let Some(structure) = self
                    .interface
                    .structures
                    .values()
                    .find(|structure| &structure.canonical == name)
                {
                    structure.fields.iter().all(|field| self.is_copy(&field.ty))
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    fn structure_fields(&self, ty: &Type) -> Option<Vec<(String, Type)>> {
        let Type::Named { arguments, .. } = self.strip_views(ty) else {
            return None;
        };
        let structure = self.find_structure(ty)?;
        let substitutions: Vec<(String, Type)> = structure
            .generics
            .iter()
            .map(|generic| generic.name.clone())
            .zip(arguments.iter().cloned())
            .collect();
        Some(
            structure
                .fields
                .iter()
                .map(|field| (field.name.clone(), field.ty.substitute(&substitutions)))
                .collect(),
        )
    }

    fn find_choice(&self, canonical: &str) -> Option<sushi_hir::ChoiceInfo> {
        self.interface
            .choices
            .values()
            .find(|choice| choice.canonical == canonical)
            .cloned()
    }

    fn algebraic_variants(&self, ty: &Type) -> Option<Vec<Vec<Type>>> {
        match self.strip_views(ty) {
            Type::Option(inner) => Some(vec![vec![*inner], Vec::new()]),
            Type::Result(success, failure) => Some(vec![vec![*success], vec![*failure]]),
            Type::Named { name, arguments } => {
                let choice = self.find_choice(&name)?;
                let substitutions: Vec<(String, Type)> = choice
                    .generics
                    .iter()
                    .map(|generic| generic.name.clone())
                    .zip(arguments)
                    .collect();
                Some(
                    choice
                        .cases
                        .iter()
                        .map(|case| {
                            case.fields
                                .iter()
                                .map(|field| field.ty.substitute(&substitutions))
                                .collect()
                        })
                        .collect(),
                )
            }
            _ => None,
        }
    }

    fn make_variant(
        &mut self,
        expression: &Expression,
        tag: u32,
        fields: Vec<ValueId>,
    ) -> Result<ValueId, String> {
        let ty = self.expr_type(expression)?;
        let dest = self.fresh();
        self.builder.emit(Instruction::MakeVariant {
            dest,
            ty,
            tag,
            fields,
        });
        Ok(dest)
    }

    fn resolve_choice_case_path(
        &self,
        expression: &Expression,
    ) -> Option<(sushi_hir::ChoiceInfo, u32, Vec<Type>)> {
        let ExpressionKind::Field { receiver, field } = &expression.kind else {
            return None;
        };
        let ExpressionKind::Identifier(root) = &receiver.kind else {
            return None;
        };
        if self.local(&root.name).is_some() || self.constants.contains_key(&root.name) {
            return None;
        }
        let choice = self.interface.choices.get(&root.name)?.clone();
        let (index, case) = choice
            .cases
            .iter()
            .enumerate()
            .find(|(_, case)| case.name == field.name)?;
        let arguments = match self.typed.type_of(expression.id) {
            Some(Type::Named { arguments, .. }) => {
                arguments.iter().map(|ty| self.subst_ty(ty)).collect()
            }
            _ => Vec::new(),
        };
        let substitutions: Vec<(String, Type)> = choice
            .generics
            .iter()
            .map(|generic| generic.name.clone())
            .zip(arguments)
            .collect();
        let fields = case
            .fields
            .iter()
            .map(|field| field.ty.substitute(&substitutions))
            .collect();
        Some((choice, index as u32, fields))
    }

    fn type_needs_cleanup(&self, ty: &Type, depth: u32) -> bool {
        if depth > 32 {
            return false;
        }
        let base = self.strip_views(ty);
        if matches!(
            base,
            Type::Text | Type::Boxed(_) | Type::List(_) | Type::Map(_, _)
        ) {
            return true;
        }
        if self.find_impl("Cleanup", &base).is_some() {
            return true;
        }
        if let Some(fields) = self.structure_fields(&base) {
            return fields
                .iter()
                .any(|(_, field_ty)| self.type_needs_cleanup(field_ty, depth + 1));
        }
        if let Some(variants) = self.algebraic_variants(&base) {
            return variants.iter().any(|fields| {
                fields
                    .iter()
                    .any(|field_ty| self.type_needs_cleanup(field_ty, depth + 1))
            });
        }
        false
    }

    fn collect_cleanup_actions(
        &self,
        ty: &Type,
        path: &mut Vec<String>,
        out: &mut Vec<(Vec<String>, Type)>,
    ) {
        let base = self.strip_views(ty);
        if matches!(
            base,
            Type::Text | Type::Boxed(_) | Type::List(_) | Type::Map(_, _)
        ) {
            out.push((path.clone(), base));
            return;
        }
        if self.algebraic_variants(&base).is_some() {
            if self.type_needs_cleanup(&base, 0) {
                out.push((path.clone(), base));
            }
            return;
        }
        if self.find_impl("Cleanup", &base).is_some() {
            out.push((path.clone(), base.clone()));
        }
        if let Some(fields) = self.structure_fields(&base) {
            for (name, field_ty) in fields {
                path.push(name);
                self.collect_cleanup_actions(&field_ty, path, out);
                path.pop();
            }
        }
    }

    fn emit_cleanup_complete(&mut self, value: ValueId, ty: &Type) -> Result<(), String> {
        emit_cleanup_glue_value(self.interface, &mut self.builder, value, ty)
    }

    fn configure_drops(&mut self, slot: ValueId, ty: &Type, initialized: bool) {
        let mut raw_actions = Vec::new();
        self.collect_cleanup_actions(ty, &mut Vec::new(), &mut raw_actions);
        if raw_actions.is_empty() {
            return;
        }
        let alive = self.fresh();
        self.builder.emit(Instruction::Alloca {
            dest: alive,
            ty: Type::Truth,
        });
        let value = self.builder.const_truth(initialized);
        self.builder.emit(Instruction::Store {
            pointer: alive,
            value,
        });
        let mut actions = Vec::new();
        for (path, action_ty) in raw_actions {
            let flag = self.fresh();
            self.builder.emit(Instruction::Alloca {
                dest: flag,
                ty: Type::Truth,
            });
            let value = self.builder.const_truth(initialized);
            self.builder.emit(Instruction::Store {
                pointer: flag,
                value,
            });
            actions.push(DropFlag {
                path,
                ty: action_ty,
                flag,
            });
        }
        self.drop_info
            .insert(slot, LocalDropInfo { alive, actions });
    }

    fn store_flag(&mut self, flag: ValueId, value: bool) {
        let constant = self.builder.const_truth(value);
        self.builder.emit(Instruction::Store {
            pointer: flag,
            value: constant,
        });
    }

    fn place_pointer(
        &mut self,
        slot: ValueId,
        ty: &Type,
        path: &[String],
    ) -> Result<ValueId, String> {
        let mut pointer = slot;
        let mut current_ty = self.strip_views(ty);
        for field_name in path {
            let fields = self
                .structure_fields(&current_ty)
                .ok_or_else(|| format!("drop path through non-structure `{current_ty}`"))?;
            let (index, (_, field_ty)) = fields
                .iter()
                .enumerate()
                .find(|(_, (name, _))| name == field_name)
                .map(|(index, (name, ty))| (index, (name.clone(), ty.clone())))
                .ok_or_else(|| format!("unknown field `{field_name}` in drop path"))?;
            let next = self.fresh();
            self.builder.emit(Instruction::FieldPtr {
                dest: next,
                base: pointer,
                index: index as u32,
                field_ty: field_ty.clone(),
            });
            pointer = next;
            current_ty = field_ty;
        }
        Ok(pointer)
    }

    fn mark_dead(&mut self, slot: ValueId, path: &[String]) {
        self.dead_places
            .entry(slot)
            .or_default()
            .insert(path.to_vec());
    }

    fn mark_alive(&mut self, slot: ValueId, path: &[String]) {
        if path.is_empty() {
            self.dead_places.remove(&slot);
            return;
        }
        if let Some(set) = self.dead_places.get_mut(&slot) {
            set.retain(|dead| {
                !(dead.starts_with(path) || path.starts_with(dead.as_slice())) && !dead.is_empty()
            });
        }
    }

    fn is_dead(&self, slot: ValueId, path: &[String]) -> bool {
        self.dead_places.get(&slot).is_some_and(|set| {
            set.iter()
                .any(|dead| dead.is_empty() || path.starts_with(dead.as_slice()))
        })
    }

    fn action_dead(&self, slot: ValueId, path: &[String]) -> bool {
        self.dead_places.get(&slot).is_some_and(|set| {
            set.iter().any(|dead| {
                dead.is_empty() || path.starts_with(dead.as_slice()) || dead.starts_with(path)
            })
        })
    }

    fn merge_dead_states(
        &mut self,
        base: &BTreeMap<ValueId, BTreeSet<Vec<String>>>,
        states: &[BTreeMap<ValueId, BTreeSet<Vec<String>>>],
    ) {
        if states.is_empty() {
            self.dead_places = base.clone();
            return;
        }
        let mut merged: BTreeMap<ValueId, BTreeSet<Vec<String>>> = BTreeMap::new();
        for slot in states[0].keys() {
            let mut intersection = states[0].get(slot).cloned().unwrap_or_default();
            for state in states.iter().skip(1) {
                if let Some(other) = state.get(slot) {
                    intersection.retain(|path| other.contains(path));
                } else {
                    intersection.clear();
                }
            }
            if !intersection.is_empty() {
                merged.insert(*slot, intersection);
            }
        }
        self.dead_places = merged;
    }

    fn emit_action_drop(&mut self, slot: ValueId, ty: &Type, action: &DropFlag) {
        let condition = self.fresh();
        self.builder.emit(Instruction::Load {
            dest: condition,
            pointer: action.flag,
        });
        let drop_block = self.builder.create_block("drop_action");
        let cont_block = self.builder.create_block("drop_action_cont");
        self.builder.terminate(Terminator::Branch {
            condition,
            then_block: drop_block,
            else_block: cont_block,
        });
        self.builder.select_block(drop_block);
        if let Ok(pointer) = self.place_pointer(slot, ty, &action.path) {
            let value = self.fresh();
            self.builder.emit(Instruction::Load {
                dest: value,
                pointer,
            });
            let _ = self.emit_cleanup_complete(value, &action.ty);
        }
        self.store_flag(action.flag, false);
        self.builder.terminate(Terminator::Jump(cont_block));
        self.builder.select_block(cont_block);
    }

    fn emit_drop_slot(&mut self, slot: ValueId, ty: &Type) {
        if self.is_dead(slot, &[]) {
            return;
        }
        if self.closure_slots.contains_key(&slot) {
            self.builder
                .emit(Instruction::ClosureDropPlace { pointer: slot });
            self.mark_dead(slot, &[]);
            return;
        }
        if self.function_slots.contains(&slot) {
            let value = self.fresh();
            self.builder.emit(Instruction::MoveOut {
                dest: value,
                pointer: slot,
            });
            self.builder.emit(Instruction::FunctionValueDrop { value });
            self.mark_dead(slot, &[]);
            return;
        }
        let Some(info) = self.drop_info.get(&slot).cloned() else {
            return;
        };
        let actions: Vec<DropFlag> = info
            .actions
            .iter()
            .filter(|action| !self.action_dead(slot, &action.path))
            .cloned()
            .collect();
        if actions.is_empty() {
            return;
        }
        let condition = self.fresh();
        self.builder.emit(Instruction::Load {
            dest: condition,
            pointer: info.alive,
        });
        let cleanup_block = self.builder.create_block("drop_local");
        let cont_block = self.builder.create_block("drop_local_cont");
        self.builder.terminate(Terminator::Branch {
            condition,
            then_block: cleanup_block,
            else_block: cont_block,
        });
        self.builder.select_block(cleanup_block);
        for action in &actions {
            self.emit_action_drop(slot, ty, action);
        }
        self.builder.emit(Instruction::DropPlace { pointer: slot });
        self.store_flag(info.alive, false);
        self.builder.terminate(Terminator::Jump(cont_block));
        self.builder.select_block(cont_block);
    }

    fn emit_drop_scope(&mut self, scope_index: usize) {
        let entries: Vec<(ValueId, Type)> = self
            .scopes
            .get(scope_index)
            .map(|scope| {
                scope
                    .order
                    .iter()
                    .rev()
                    .filter_map(|name| scope.locals.get(name).cloned())
                    .collect()
            })
            .unwrap_or_default();
        for (slot, ty) in entries {
            self.emit_drop_slot(slot, &ty);
        }
    }

    fn emit_drop_all_scopes(&mut self) {
        self.drop_text_temporaries_except(None);
        let count = self.scopes.len();
        for scope_index in (0..count).rev() {
            self.emit_drop_scope(scope_index);
        }
    }

    fn clear_drop_flags(&mut self, slot: ValueId, path: &[String]) {
        let Some(info) = self.drop_info.get(&slot).cloned() else {
            return;
        };
        if path.is_empty() {
            self.store_flag(info.alive, false);
            for action in &info.actions {
                self.store_flag(action.flag, false);
            }
        } else {
            for action in &info.actions {
                if action.path.starts_with(path) || path.starts_with(&action.path) {
                    self.store_flag(action.flag, false);
                }
            }
        }
    }

    fn set_drop_flags(&mut self, slot: ValueId, path: &[String]) {
        let Some(info) = self.drop_info.get(&slot).cloned() else {
            return;
        };
        if path.is_empty() {
            self.store_flag(info.alive, true);
            for action in &info.actions {
                self.store_flag(action.flag, true);
            }
        } else {
            self.store_flag(info.alive, true);
            for action in &info.actions {
                if action.path.starts_with(path) || path.starts_with(&action.path) {
                    self.store_flag(action.flag, true);
                }
            }
        }
    }

    fn lower_block(&mut self, block: &Block) -> Result<bool, String> {
        self.scopes.push(LowerScope::default());
        let mut falls = true;
        for statement in &block.statements {
            if !falls {
                break;
            }
            falls = self.lower_statement(statement)?;
        }
        if falls {
            self.emit_drop_scope(self.scopes.len() - 1);
        }
        self.scopes.pop();
        Ok(falls)
    }

    fn pattern_literal_value(
        &mut self,
        literal: &PatternLiteral,
        ty: &Type,
    ) -> Result<ValueId, String> {
        match literal {
            PatternLiteral::Integer { negative, value } => {
                let raw = if *negative {
                    (value.wrapping_neg()) as i64
                } else {
                    *value as i64
                };
                Ok(self.builder.const_int(raw, ty.clone()))
            }
            PatternLiteral::Decimal { negative, value } => {
                let mut number = value.to_f64();
                if *negative {
                    number = -number;
                }
                let dest = self.fresh();
                self.builder.emit(Instruction::ConstDecimal {
                    dest,
                    bits: number.to_bits(),
                });
                Ok(dest)
            }
            PatternLiteral::Text(text) => Ok(self.builder.const_text(text.clone())),
            PatternLiteral::Truth(value) => Ok(self.builder.const_truth(*value)),
        }
    }

    fn branch_on_tag(
        &mut self,
        value: ValueId,
        expected: u32,
        fail_block: BlockId,
    ) -> Result<(), String> {
        let tag = self.fresh();
        self.builder
            .emit(Instruction::VariantTag { dest: tag, value });
        let expected_value = self
            .builder
            .const_int(i64::from(expected), Type::WholeNumber);
        let condition = self.builder.binary(BinaryOp::Equal, tag, expected_value);
        let pass_block = self.builder.create_block("pattern_match");
        self.builder.terminate(Terminator::Branch {
            condition,
            then_block: pass_block,
            else_block: fail_block,
        });
        self.builder.select_block(pass_block);
        Ok(())
    }

    fn extract_payload_field(
        &mut self,
        value: ValueId,
        tag: u32,
        index: usize,
        payload_types: &[Type],
        field_ty: &Type,
    ) -> Result<ValueId, String> {
        if field_ty == &Type::Nothing {
            // Zero-sized fields are never materialized as SSA values.
            return Ok(ValueId(u32::MAX));
        }
        let filtered_index = payload_types[..index]
            .iter()
            .filter(|ty| **ty != Type::Nothing)
            .count();
        let field = self.fresh();
        self.builder.emit(Instruction::VariantField {
            dest: field,
            value,
            tag,
            index: filtered_index as u32,
            field_ty: field_ty.clone(),
        });
        Ok(field)
    }

    #[allow(clippy::too_many_arguments)]
    fn lower_pattern_check(
        &mut self,
        pattern: &Pattern,
        value: ValueId,
        scrutinee_ty: &Type,
        moving: bool,
        fail_block: BlockId,
        bindings: &mut Vec<(sushi_syntax::ast::NodeId, String, ValueId, Type, bool)>,
        frees: &mut Vec<ValueId>,
    ) -> Result<(), String> {
        let base = self.strip_views(scrutinee_ty);
        match &pattern.kind {
            PatternKind::Missing => Err("missing pattern".to_owned()),
            PatternKind::Box(inner) => {
                let Type::Boxed(payload) = &base else {
                    return Err(format!("box pattern on non-box scrutinee `{scrutinee_ty}`"));
                };
                let inner_value = self.fresh();
                self.builder.emit(Instruction::Load {
                    dest: inner_value,
                    pointer: value,
                });
                if moving {
                    // The box allocation is freed only after the whole pattern
                    // (and any guard) succeeds, so a failed subpattern never
                    // frees or destroys payloads that later cases may match.
                    frees.push(value);
                }
                self.lower_pattern_check(
                    inner,
                    inner_value,
                    payload,
                    moving,
                    fail_block,
                    bindings,
                    frees,
                )
            }
            PatternKind::None => {
                if !matches!(base, Type::Option(_)) {
                    return Err("`none` pattern on non-option value".to_owned());
                }
                self.branch_on_tag(value, 1, fail_block)
            }
            PatternKind::Some(inner) => {
                let Type::Option(payload) = base else {
                    return Err("`some` pattern on non-option value".to_owned());
                };
                self.branch_on_tag(value, 0, fail_block)?;
                let field_ty = *payload;
                let payload_types = vec![field_ty.clone()];
                let field = self.extract_payload_field(value, 0, 0, &payload_types, &field_ty)?;
                self.lower_pattern_check(
                    inner, field, &field_ty, moving, fail_block, bindings, frees,
                )
            }
            PatternKind::Success(inner) => {
                let Type::Result(success, _) = base else {
                    return Err("`success` pattern on non-result value".to_owned());
                };
                self.branch_on_tag(value, 0, fail_block)?;
                let field_ty = *success;
                let payload_types = vec![field_ty.clone()];
                let field = self.extract_payload_field(value, 0, 0, &payload_types, &field_ty)?;
                self.lower_pattern_check(
                    inner, field, &field_ty, moving, fail_block, bindings, frees,
                )
            }
            PatternKind::Failure(inner) => {
                let Type::Result(_, failure) = base else {
                    return Err("`failure` pattern on non-result value".to_owned());
                };
                self.branch_on_tag(value, 1, fail_block)?;
                let field_ty = *failure;
                let payload_types = vec![field_ty.clone()];
                let field = self.extract_payload_field(value, 1, 0, &payload_types, &field_ty)?;
                self.lower_pattern_check(
                    inner, field, &field_ty, moving, fail_block, bindings, frees,
                )
            }
            PatternKind::Constructor { name, arguments } => {
                let Type::Named {
                    name: canonical,
                    arguments: type_arguments,
                } = &base
                else {
                    return Err(format!(
                        "choice pattern on non-choice value `{scrutinee_ty}`"
                    ));
                };
                let choice = self
                    .find_choice(canonical)
                    .ok_or_else(|| format!("unknown or imported choice `{canonical}`"))?;
                let case_name = name
                    .segments
                    .last()
                    .map(|segment| segment.name.as_str())
                    .unwrap_or("");
                let (tag, case) = choice
                    .cases
                    .iter()
                    .enumerate()
                    .find(|(_, case)| case.name == case_name)
                    .ok_or_else(|| format!("unknown case `{case_name}`"))?;
                let substitutions: Vec<(String, Type)> = choice
                    .generics
                    .iter()
                    .map(|generic| generic.name.clone())
                    .zip(type_arguments.iter().cloned())
                    .collect();
                self.branch_on_tag(value, tag as u32, fail_block)?;
                let payload_types: Vec<Type> = case
                    .fields
                    .iter()
                    .map(|field| field.ty.substitute(&substitutions))
                    .collect();
                for (index, argument) in arguments.iter().enumerate() {
                    let field_ty = payload_types
                        .get(index)
                        .cloned()
                        .ok_or_else(|| "pattern has too many payload subpatterns".to_owned())?;
                    let field = self.extract_payload_field(
                        value,
                        tag as u32,
                        index,
                        &payload_types,
                        &field_ty,
                    )?;
                    self.lower_pattern_check(
                        argument, field, &field_ty, moving, fail_block, bindings, frees,
                    )?;
                }
                Ok(())
            }
            PatternKind::Literal(literal) => {
                let literal_value = self.pattern_literal_value(literal, &base)?;
                let condition = self.builder.binary(BinaryOp::Equal, value, literal_value);
                let pass_block = self.builder.create_block("pattern_literal");
                self.builder.terminate(Terminator::Branch {
                    condition,
                    then_block: pass_block,
                    else_block: fail_block,
                });
                self.builder.select_block(pass_block);
                Ok(())
            }
            PatternKind::Identifier(identifier) => {
                let binding_ty = self.binding_type(&identifier.id).unwrap_or_else(|| {
                    if moving || self.is_copy(&base) {
                        base.clone()
                    } else {
                        Type::Borrowed(Box::new(base.clone()))
                    }
                });
                let owned = !matches!(binding_ty, Type::Borrowed(_) | Type::Changing(_));
                let storage_ty = self.strip_views(&binding_ty);
                bindings.push((
                    identifier.id,
                    identifier.name.clone(),
                    value,
                    storage_ty,
                    owned,
                ));
                Ok(())
            }
        }
    }

    fn lower_statement(&mut self, statement: &Statement) -> Result<bool, String> {
        match &statement.kind {
            StatementKind::Remember(remember) => {
                let unwrapped = self.unwrap_parenthesized(&remember.value);
                if let ExpressionKind::Closure(closure) = &unwrapped.kind {
                    let (closure_value, definition_id, signature) =
                        self.lower_closure_value(unwrapped, closure)?;
                    let expected_ty = signature.as_function_type();
                    let ty = self
                        .binding_type(&remember.name.id)
                        .unwrap_or_else(|| expected_ty.clone());
                    if self.strip_views(&ty) != expected_ty {
                        return Err(format!(
                            "closure binding `{}` has type `{ty}`, expected `{expected_ty}`",
                            remember.name.name
                        ));
                    }
                    let slot = self.fresh();
                    self.builder.emit(Instruction::ClosureAlloca {
                        dest: slot,
                        definition: definition_id.clone(),
                    });
                    self.builder.emit(Instruction::ClosureStore {
                        pointer: slot,
                        value: closure_value,
                    });
                    self.closure_slots.insert(slot, definition_id);
                    self.declare_variable(&remember.name.name, remember.name.id, slot, ty);
                    return Ok(true);
                }
                let value = self.lower_owned_value(&remember.value)?;
                let ty = self.binding_type(&remember.name.id).unwrap_or_else(|| {
                    self.expr_type(&remember.value).unwrap_or(Type::WholeNumber)
                });
                let slot = self.fresh();
                self.builder.emit(Instruction::Alloca {
                    dest: slot,
                    ty: ty.clone(),
                });
                self.builder.emit(Instruction::Reinitialize {
                    pointer: slot,
                    value,
                });
                if !matches!(ty, Type::Borrowed(_) | Type::Changing(_)) {
                    if matches!(ty, Type::Function { .. }) {
                        self.function_slots.insert(slot);
                    } else {
                        self.configure_drops(slot, &ty, true);
                    }
                }
                self.declare_variable(&remember.name.name, remember.name.id, slot, ty);
                Ok(true)
            }
            StatementKind::Set(set) => {
                if let PlaceKind::Identifier(identifier) = &set.target.kind {
                    if let Some((slot, ty)) = self.local(&identifier.name) {
                        if let Some(expected_def) = self.closure_slots.get(&slot).cloned() {
                            let unwrapped = self.unwrap_parenthesized(&set.value);
                            if let ExpressionKind::Closure(closure) = &unwrapped.kind {
                                let (closure_value, actual_def, _) =
                                    self.lower_closure_value(unwrapped, closure)?;
                                if actual_def != expected_def {
                                    return Err(format!(
                                        "cannot reassign concrete closure slot `{}` (`{expected_def}`) to a different closure `{actual_def}`",
                                        identifier.name
                                    ));
                                }
                                self.emit_drop_slot(slot, &ty);
                                self.builder.emit(Instruction::ClosureStore {
                                    pointer: slot,
                                    value: closure_value,
                                });
                                self.mark_alive(slot, &[]);
                                return Ok(true);
                            }
                            return Err(format!(
                                "cannot assign non-closure expression to concrete closure slot `{}`",
                                identifier.name
                            ));
                        }
                        let value = self.lower_owned_value(&set.value)?;
                        self.emit_drop_slot(slot, &ty);
                        self.builder.emit(Instruction::Reinitialize {
                            pointer: slot,
                            value,
                        });
                        self.set_drop_flags(slot, &[]);
                        self.mark_alive(slot, &[]);
                        return Ok(true);
                    }
                }
                let value = self.lower_owned_value(&set.value)?;
                if matches!(&set.target.kind, PlaceKind::Index { .. }) {
                    let (pointer, element, _, _) = self.lower_place_with_info(&set.target)?;
                    let previous = self.fresh();
                    self.builder.emit(Instruction::Load {
                        dest: previous,
                        pointer,
                    });
                    self.emit_cleanup_complete(previous, &element)?;
                    self.builder
                        .emit(Instruction::Reinitialize { pointer, value });
                    return Ok(true);
                }
                let (pointer, _placed_ty, root_slot, path) =
                    self.lower_place_with_info(&set.target)?;
                let root_ty = self
                    .local_type_by_slot(root_slot)
                    .ok_or_else(|| "assignment target root has no type".to_owned())?;
                if !path.is_empty() {
                    self.emit_drop_field_entries(root_slot, &root_ty, &path);
                }
                self.builder
                    .emit(Instruction::Reinitialize { pointer, value });
                self.set_drop_flags(root_slot, &path);
                self.mark_alive(root_slot, &path);
                Ok(true)
            }
            StatementKind::Show(expression) => {
                let value = self.lower_expression(expression)?;
                let ty = self
                    .typed
                    .type_of(expression.id)
                    .cloned()
                    .map(|ty| self.subst_ty(&ty))
                    .ok_or_else(|| "missing show expression type".to_owned())?;
                let base = self.strip_views(&ty);
                if let Some(implementation) = self.find_impl("Displayable", &base) {
                    let symbol =
                        impl_symbol(&implementation.contract, &implementation.target, "to_text");
                    let text = self.fresh();
                    self.builder.emit(Instruction::Call {
                        dest: Some(text),
                        callee: symbol,
                        arguments: vec![value],
                        result: Type::Text,
                    });
                    self.builder.emit(Instruction::Call {
                        dest: None,
                        callee: "sushi_show_text".to_owned(),
                        arguments: vec![text],
                        result: Type::Nothing,
                    });
                    self.builder.emit(Instruction::TextDrop { value: text });
                    return Ok(true);
                }
                let (callee, argument) = match base {
                    Type::WholeNumber => ("sushi_show_whole", value),
                    Type::NaturalNumber => ("sushi_show_natural", value),
                    Type::SmallWholeNumber => ("sushi_show_small", value),
                    Type::Byte => ("sushi_show_byte", value),
                    Type::Decimal => ("sushi_show_decimal", value),
                    Type::Text => ("sushi_show_text", value),
                    Type::Truth => {
                        let byte = self.fresh();
                        self.builder.emit(Instruction::Convert {
                            dest: byte,
                            value,
                            target: Type::Byte,
                        });
                        ("sushi_show_truth", byte)
                    }
                    other => {
                        return Err(format!(
                            "`show` of `{other}` is not supported by the native subset"
                        ));
                    }
                };
                self.builder.emit(Instruction::Call {
                    dest: None,
                    callee: callee.to_owned(),
                    arguments: vec![argument],
                    result: Type::Nothing,
                });
                if self.expr_type(expression)? == Type::Text {
                    self.drop_text_temporaries_except(None);
                }
                Ok(true)
            }
            StatementKind::GiveBack(expression) => {
                match expression {
                    Some(expression) => {
                        if self.expr_type(expression)? == Type::Nothing {
                            self.emit_drop_all_scopes();
                            self.builder.terminate(Terminator::Return(None));
                        } else {
                            let value = self.lower_owned_value(expression)?;
                            self.emit_drop_all_scopes();
                            self.builder.terminate(Terminator::Return(Some(value)));
                        }
                    }
                    None => {
                        self.emit_drop_all_scopes();
                        self.builder.terminate(Terminator::Return(None));
                    }
                }
                Ok(false)
            }
            StatementKind::When(when) => {
                let join = self.builder.create_block("when_end");
                let base_dead = self.dead_places.clone();
                let mut falling_dead = Vec::new();
                for branch in &when.branches {
                    self.dead_places = base_dead.clone();
                    let condition = self.lower_expression(&branch.condition)?;
                    let then_block = self.builder.create_block("when_then");
                    let next_block = self.builder.create_block("when_next");
                    self.builder.terminate(Terminator::Branch {
                        condition,
                        then_block,
                        else_block: next_block,
                    });
                    self.builder.select_block(then_block);
                    if self.lower_block(&branch.block)? {
                        self.builder.terminate(Terminator::Jump(join));
                        falling_dead.push(self.dead_places.clone());
                    }
                    self.builder.select_block(next_block);
                }
                let branch_falls = if let Some(otherwise) = &when.otherwise {
                    self.dead_places = base_dead.clone();
                    let falls = self.lower_block(otherwise)?;
                    if falls {
                        self.builder.terminate(Terminator::Jump(join));
                        falling_dead.push(self.dead_places.clone());
                    }
                    falls
                } else {
                    self.builder.terminate(Terminator::Jump(join));
                    falling_dead.push(base_dead.clone());
                    true
                };
                if falling_dead.is_empty() {
                    self.dead_places = base_dead;
                } else {
                    self.merge_dead_states(&base_dead, &falling_dead);
                }
                self.builder.select_block(join);
                Ok(branch_falls)
            }
            StatementKind::Repeat(repeat) => match &repeat.clause {
                RepeatClause::While { condition } => {
                    let condition_block = self.builder.create_block("while_condition");
                    let body_block = self.builder.create_block("while_body");
                    let exit_block = self.builder.create_block("while_exit");
                    self.builder.terminate(Terminator::Jump(condition_block));
                    self.builder.select_block(condition_block);
                    let condition_value = self.lower_expression(condition)?;
                    self.builder.terminate(Terminator::Branch {
                        condition: condition_value,
                        then_block: body_block,
                        else_block: exit_block,
                    });
                    self.builder.select_block(body_block);
                    let loop_depth_scope = self.scopes.len();
                    let saved_dead = self.dead_places.clone();
                    self.loops
                        .push((exit_block, condition_block, loop_depth_scope));
                    let body_falls = self.lower_block(&repeat.body)?;
                    self.loops.pop();
                    self.dead_places = saved_dead;
                    if body_falls {
                        self.builder.terminate(Terminator::Jump(condition_block));
                    }
                    self.builder.select_block(exit_block);
                    Ok(true)
                }
                RepeatClause::Range { variable, from, to } => {
                    let from_value = self.lower_expression(from)?;
                    let to_value = self.lower_expression(to)?;
                    let slot = self.fresh();
                    self.builder.emit(Instruction::Alloca {
                        dest: slot,
                        ty: Type::WholeNumber,
                    });
                    self.builder.emit(Instruction::Reinitialize {
                        pointer: slot,
                        value: from_value,
                    });
                    let condition_block = self.builder.create_block("range_condition");
                    let body_block = self.builder.create_block("range_body");
                    let increment_block = self.builder.create_block("range_increment");
                    let exit_block = self.builder.create_block("range_exit");
                    self.builder.terminate(Terminator::Jump(condition_block));
                    self.builder.select_block(condition_block);
                    let current = self.fresh();
                    self.builder.emit(Instruction::Load {
                        dest: current,
                        pointer: slot,
                    });
                    let comparison = self.builder.binary(BinaryOp::AtMost, current, to_value);
                    self.builder.terminate(Terminator::Branch {
                        condition: comparison,
                        then_block: body_block,
                        else_block: exit_block,
                    });
                    self.builder.select_block(body_block);
                    let loop_depth_scope = self.scopes.len();
                    let saved_dead = self.dead_places.clone();
                    self.scopes.push(LowerScope::default());
                    self.declare_variable(&variable.name, variable.id, slot, Type::WholeNumber);
                    self.loops
                        .push((exit_block, increment_block, loop_depth_scope));
                    let body_falls = self.lower_block(&repeat.body)?;
                    self.loops.pop();
                    self.dead_places = saved_dead;
                    self.scopes.pop();
                    if body_falls {
                        self.builder.terminate(Terminator::Jump(increment_block));
                    }
                    self.builder.select_block(increment_block);
                    let loaded = self.fresh();
                    self.builder.emit(Instruction::Load {
                        dest: loaded,
                        pointer: slot,
                    });
                    let one = self.builder.const_int(1, Type::WholeNumber);
                    let next = self.builder.binary(BinaryOp::Add, loaded, one);
                    self.builder.emit(Instruction::Store {
                        pointer: slot,
                        value: next,
                    });
                    self.builder.terminate(Terminator::Jump(condition_block));
                    self.builder.select_block(exit_block);
                    Ok(true)
                }
                RepeatClause::ForEach {
                    changing,
                    variable,
                    moving,
                    collection,
                } => {
                    let collection_ty = self.strip_views(&self.expr_type(collection)?);
                    let Type::List(element) = collection_ty else {
                        return Err("native for-each currently requires a list".to_owned());
                    };
                    let element = *element;
                    if *moving {
                        let list = self.lower_owned_value(collection)?;
                        return self.lower_moving_list_iteration(
                            list,
                            element,
                            variable,
                            &repeat.body,
                        );
                    }
                    let list = self.lower_expression(collection)?;
                    let index_slot = self.fresh();
                    self.builder.emit(Instruction::Alloca {
                        dest: index_slot,
                        ty: Type::WholeNumber,
                    });
                    let zero = self.builder.const_int(0, Type::WholeNumber);
                    self.builder.emit(Instruction::Reinitialize {
                        pointer: index_slot,
                        value: zero,
                    });
                    let condition_block = self.builder.create_block("list_each_condition");
                    let body_block = self.builder.create_block("list_each_body");
                    let increment_block = self.builder.create_block("list_each_increment");
                    let exit_block = self.builder.create_block("list_each_exit");
                    self.builder.terminate(Terminator::Jump(condition_block));
                    self.builder.select_block(condition_block);
                    let index = self.fresh();
                    self.builder.emit(Instruction::Load {
                        dest: index,
                        pointer: index_slot,
                    });
                    let length = self.fresh();
                    self.builder.emit(Instruction::ListLen {
                        dest: length,
                        list,
                        element: element.clone(),
                    });
                    let signed_length = self.fresh();
                    self.builder.emit(Instruction::Convert {
                        dest: signed_length,
                        value: length,
                        target: Type::WholeNumber,
                    });
                    let in_bounds = self
                        .builder
                        .binary(BinaryOp::LessThan, index, signed_length);
                    self.builder.terminate(Terminator::Branch {
                        condition: in_bounds,
                        then_block: body_block,
                        else_block: exit_block,
                    });
                    self.builder.select_block(body_block);
                    let element_pointer = self.fresh();
                    self.builder.emit(Instruction::ListGetPtr {
                        dest: element_pointer,
                        list,
                        index,
                        element: element.clone(),
                    });
                    let loop_depth_scope = self.scopes.len();
                    let saved_dead = self.dead_places.clone();
                    self.scopes.push(LowerScope::default());
                    let binding_ty = self
                        .typed
                        .binding_types
                        .get(&variable.id)
                        .cloned()
                        .unwrap_or_else(|| {
                            if *changing {
                                Type::Changing(Box::new(element.clone()))
                            } else if self.is_copy(&element) {
                                element.clone()
                            } else {
                                Type::Borrowed(Box::new(element.clone()))
                            }
                        });
                    self.declare_variable(&variable.name, variable.id, element_pointer, binding_ty);
                    self.loops
                        .push((exit_block, increment_block, loop_depth_scope));
                    let body_falls = self.lower_block(&repeat.body)?;
                    self.loops.pop();
                    self.dead_places = saved_dead;
                    self.scopes.pop();
                    if body_falls {
                        self.builder.terminate(Terminator::Jump(increment_block));
                    }
                    self.builder.select_block(increment_block);
                    let current = self.fresh();
                    self.builder.emit(Instruction::Load {
                        dest: current,
                        pointer: index_slot,
                    });
                    let one = self.builder.const_int(1, Type::WholeNumber);
                    let next = self.builder.binary(BinaryOp::Add, current, one);
                    self.builder.emit(Instruction::Store {
                        pointer: index_slot,
                        value: next,
                    });
                    self.builder.terminate(Terminator::Jump(condition_block));
                    self.builder.select_block(exit_block);
                    Ok(true)
                }
                RepeatClause::ForEachMap {
                    key,
                    changing_value,
                    value,
                    moving,
                    collection,
                } => {
                    let collection_ty = self.strip_views(&self.expr_type(collection)?);
                    let Type::Map(key_element, value_element) = collection_ty else {
                        return Err("native map iteration requires a map".to_owned());
                    };
                    let (key_element, value_element) = (*key_element, *value_element);
                    if *moving {
                        let map = self.lower_owned_value(collection)?;
                        return self.lower_moving_map_iteration(
                            map,
                            key_element,
                            value_element,
                            key,
                            value,
                            &repeat.body,
                        );
                    }
                    let map = self.lower_expression(collection)?;
                    let index_slot = self.fresh();
                    self.builder.emit(Instruction::Alloca {
                        dest: index_slot,
                        ty: Type::WholeNumber,
                    });
                    let zero = self.builder.const_int(0, Type::WholeNumber);
                    self.builder.emit(Instruction::Reinitialize {
                        pointer: index_slot,
                        value: zero,
                    });
                    let condition_block = self.builder.create_block("map_each_condition");
                    let body_block = self.builder.create_block("map_each_body");
                    let increment_block = self.builder.create_block("map_each_increment");
                    let exit_block = self.builder.create_block("map_each_exit");
                    self.builder.terminate(Terminator::Jump(condition_block));
                    self.builder.select_block(condition_block);
                    let index = self.fresh();
                    self.builder.emit(Instruction::Load {
                        dest: index,
                        pointer: index_slot,
                    });
                    let capacity = self.fresh();
                    self.builder.emit(Instruction::MapCapacity {
                        dest: capacity,
                        map,
                        key: key_element.clone(),
                        value: value_element.clone(),
                    });
                    let signed_capacity = self.fresh();
                    self.builder.emit(Instruction::Convert {
                        dest: signed_capacity,
                        value: capacity,
                        target: Type::WholeNumber,
                    });
                    let in_bounds = self
                        .builder
                        .binary(BinaryOp::LessThan, index, signed_capacity);
                    self.builder.terminate(Terminator::Branch {
                        condition: in_bounds,
                        then_block: body_block,
                        else_block: exit_block,
                    });
                    self.builder.select_block(body_block);
                    let state = self.fresh();
                    self.builder.emit(Instruction::MapSlotState {
                        dest: state,
                        map,
                        index,
                        key: key_element.clone(),
                        value: value_element.clone(),
                    });
                    let occupied = self.builder.const_int(1, Type::Byte);
                    let is_occupied = self.builder.binary(BinaryOp::Equal, state, occupied);
                    let entry_block = self.builder.create_block("map_each_entry");
                    self.builder.terminate(Terminator::Branch {
                        condition: is_occupied,
                        then_block: entry_block,
                        else_block: increment_block,
                    });
                    self.builder.select_block(entry_block);
                    let key_pointer = self.fresh();
                    self.builder.emit(Instruction::MapSlotKeyPtr {
                        dest: key_pointer,
                        map,
                        index,
                        key: key_element.clone(),
                        value: value_element.clone(),
                    });
                    let value_pointer = self.fresh();
                    self.builder.emit(Instruction::MapSlotValuePtr {
                        dest: value_pointer,
                        map,
                        index,
                        key: key_element.clone(),
                        value: value_element.clone(),
                    });
                    let loop_depth_scope = self.scopes.len();
                    let saved_dead = self.dead_places.clone();
                    self.scopes.push(LowerScope::default());
                    let key_binding_ty = self
                        .typed
                        .binding_types
                        .get(&key.id)
                        .cloned()
                        .unwrap_or_else(|| {
                            if self.is_copy(&key_element) {
                                key_element.clone()
                            } else {
                                Type::Borrowed(Box::new(key_element.clone()))
                            }
                        });
                    let value_binding_ty = self
                        .typed
                        .binding_types
                        .get(&value.id)
                        .cloned()
                        .unwrap_or_else(|| {
                            if *changing_value {
                                Type::Changing(Box::new(value_element.clone()))
                            } else if self.is_copy(&value_element) {
                                value_element.clone()
                            } else {
                                Type::Borrowed(Box::new(value_element.clone()))
                            }
                        });
                    self.declare_variable(&key.name, key.id, key_pointer, key_binding_ty);
                    self.declare_variable(&value.name, value.id, value_pointer, value_binding_ty);
                    self.loops
                        .push((exit_block, increment_block, loop_depth_scope));
                    let body_falls = self.lower_block(&repeat.body)?;
                    self.loops.pop();
                    self.dead_places = saved_dead;
                    self.scopes.pop();
                    if body_falls {
                        self.builder.terminate(Terminator::Jump(increment_block));
                    }
                    self.builder.select_block(increment_block);
                    let current = self.fresh();
                    self.builder.emit(Instruction::Load {
                        dest: current,
                        pointer: index_slot,
                    });
                    let one = self.builder.const_int(1, Type::WholeNumber);
                    let next = self.builder.binary(BinaryOp::Add, current, one);
                    self.builder.emit(Instruction::Store {
                        pointer: index_slot,
                        value: next,
                    });
                    self.builder.terminate(Terminator::Jump(condition_block));
                    self.builder.select_block(exit_block);
                    Ok(true)
                }
            },
            StatementKind::Inspect(inspect) => {
                let scrutinee_raw = self.expr_type(&inspect.value)?;
                let scrutinee_ty = self.strip_views(&scrutinee_raw);
                let mut is_place = false;
                let value = if inspect.moving {
                    self.lower_owned_value(&inspect.value)?
                } else if let Some((pointer, _, _, _)) =
                    self.lower_place_expression(&inspect.value)?
                {
                    is_place = true;
                    let dest = self.fresh();
                    self.builder.emit(Instruction::Load { dest, pointer });
                    dest
                } else {
                    self.lower_expression(&inspect.value)?
                };
                let temp_slot =
                    if inspect.moving || (!is_place && self.type_needs_cleanup(&scrutinee_ty, 0)) {
                        self.scopes.push(LowerScope::default());
                        let slot = self.fresh();
                        self.builder.emit(Instruction::Alloca {
                            dest: slot,
                            ty: scrutinee_ty.clone(),
                        });
                        self.builder.emit(Instruction::Reinitialize {
                            pointer: slot,
                            value,
                        });
                        self.configure_drops(slot, &scrutinee_ty, true);
                        let hidden = format!("__inspect_temporary_{}", slot.0);
                        self.declare(&hidden, slot, scrutinee_ty.clone());
                        Some(slot)
                    } else {
                        None
                    };
                let join = self.builder.create_block("inspect_end");
                let mut any_falls = false;
                for case in &inspect.cases {
                    let body_block = self.builder.create_block("inspect_case_body");
                    let fail_block = self.builder.create_block("inspect_case_next");
                    let mut bindings = Vec::new();
                    let mut frees = Vec::new();
                    self.lower_pattern_check(
                        &case.pattern,
                        value,
                        &scrutinee_ty,
                        inspect.moving,
                        fail_block,
                        &mut bindings,
                        &mut frees,
                    )?;
                    // Pattern matched. Bind values into case slots, but defer
                    // ownership/drop activation until a guard (if any) succeeds:
                    // a failed guard must leave the scrutinee intact for later cases.
                    self.scopes.push(LowerScope::default());
                    let mut owned_bindings = Vec::new();
                    for (id, name, binding_value, storage_ty, owned) in bindings {
                        if storage_ty == Type::Nothing {
                            // Zero-sized bindings carry no storage or value.
                            self.declare_variable(&name, id, ValueId(u32::MAX), storage_ty);
                            continue;
                        }
                        let slot = self.fresh();
                        self.builder.emit(Instruction::Alloca {
                            dest: slot,
                            ty: storage_ty.clone(),
                        });
                        self.builder.emit(Instruction::Reinitialize {
                            pointer: slot,
                            value: binding_value,
                        });
                        self.declare_variable(&name, id, slot, storage_ty.clone());
                        if owned {
                            owned_bindings.push((slot, storage_ty));
                        }
                    }
                    if let Some(guard) = &case.guard {
                        let guard_value = self.lower_expression(guard)?;
                        let guard_pass = self.builder.create_block("inspect_guard_pass");
                        let guard_fail = self.builder.create_block("inspect_guard_fail");
                        self.builder.terminate(Terminator::Branch {
                            condition: guard_value,
                            then_block: guard_pass,
                            else_block: guard_fail,
                        });
                        self.builder.select_block(guard_fail);
                        // Bindings were only read-only aliases during guard
                        // evaluation; discard them without dropping payloads.
                        self.builder.terminate(Terminator::Jump(fail_block));
                        self.builder.select_block(guard_pass);
                    }
                    // A fully matched moving box pattern transfers ownership of
                    // the inner payload out of the heap; free the allocation now
                    // that the pattern and guard have succeeded.
                    if inspect.moving {
                        for box_value in &frees {
                            self.builder
                                .emit(Instruction::FreeBox { value: *box_value });
                        }
                    }
                    for (slot, storage_ty) in &owned_bindings {
                        if matches!(storage_ty, Type::Function { .. }) {
                            self.function_slots.insert(*slot);
                        } else {
                            self.configure_drops(*slot, storage_ty, true);
                        }
                    }
                    if inspect.moving {
                        if let Some(temp) = temp_slot {
                            self.clear_drop_flags(temp, &[]);
                        }
                    }
                    self.builder.terminate(Terminator::Jump(body_block));
                    self.builder.select_block(body_block);
                    let body_falls = self.lower_block(&case.block)?;
                    if body_falls {
                        self.emit_drop_scope(self.scopes.len() - 1);
                        self.scopes.pop();
                        if let Some(temp) = temp_slot {
                            if !inspect.moving {
                                self.emit_drop_slot(temp, &scrutinee_ty);
                            }
                        }
                        self.builder.terminate(Terminator::Jump(join));
                        any_falls = true;
                    } else {
                        self.scopes.pop();
                    }
                    self.builder.select_block(fail_block);
                }
                if let Some(otherwise) = &inspect.otherwise {
                    let falls = self.lower_block(otherwise)?;
                    if falls {
                        if let Some(temp) = temp_slot {
                            self.emit_drop_slot(temp, &scrutinee_ty);
                        }
                        self.builder.terminate(Terminator::Jump(join));
                        any_falls = true;
                    }
                } else {
                    if let Some(temp) = temp_slot {
                        self.emit_drop_slot(temp, &scrutinee_ty);
                    }
                    self.builder.terminate(Terminator::Jump(join));
                }
                if temp_slot.is_some() {
                    self.scopes.pop();
                }
                self.builder.select_block(join);
                Ok(any_falls)
            }
            StatementKind::Attempt(attempt) => {
                let value_ty = self.expr_type(&attempt.value)?;
                let base = self.strip_views(&value_ty);
                let (success_ty, failure_ty) = match base {
                    Type::Result(success, failure) => (*success, *failure),
                    _ => {
                        return Err(format!(
                            "`attempt` requires a result value, found `{value_ty}`"
                        ));
                    }
                };
                let result_value = self.lower_owned_value(&attempt.value)?;
                let success_binding = attempt.binding.as_ref().map(|binding| {
                    let ty = self
                        .binding_type(&binding.id)
                        .unwrap_or_else(|| success_ty.clone());
                    let storage_ty = self.strip_views(&ty);
                    if storage_ty == Type::Nothing {
                        self.declare_variable(
                            &binding.name,
                            binding.id,
                            ValueId(u32::MAX),
                            storage_ty,
                        );
                        return None;
                    }
                    let slot = self.fresh();
                    self.builder.emit(Instruction::Alloca {
                        dest: slot,
                        ty: storage_ty.clone(),
                    });
                    if matches!(storage_ty, Type::Function { .. }) {
                        self.function_slots.insert(slot);
                        self.mark_dead(slot, &[]);
                    } else {
                        self.configure_drops(slot, &storage_ty, false);
                    }
                    self.declare_variable(&binding.name, binding.id, slot, storage_ty.clone());
                    Some((slot, storage_ty))
                });
                let tag = self.fresh();
                self.builder.emit(Instruction::VariantTag {
                    dest: tag,
                    value: result_value,
                });
                let zero = self.builder.const_int(0, Type::WholeNumber);
                let condition = self.builder.binary(BinaryOp::Equal, tag, zero);
                let success_block = self.builder.create_block("attempt_success");
                let failure_block = self.builder.create_block("attempt_failure");
                let join = self.builder.create_block("attempt_end");
                self.builder.terminate(Terminator::Branch {
                    condition,
                    then_block: success_block,
                    else_block: failure_block,
                });
                self.builder.select_block(success_block);
                if let Some(Some((slot, _storage_ty))) = success_binding {
                    let payload = self.fresh();
                    self.builder.emit(Instruction::VariantField {
                        dest: payload,
                        value: result_value,
                        tag: 0,
                        index: 0,
                        field_ty: success_ty.clone(),
                    });
                    self.builder.emit(Instruction::Reinitialize {
                        pointer: slot,
                        value: payload,
                    });
                    self.set_drop_flags(slot, &[]);
                    self.mark_alive(slot, &[]);
                }
                self.builder.terminate(Terminator::Jump(join));
                self.builder.select_block(failure_block);
                let failure_value = if failure_ty == Type::Nothing {
                    ValueId(u32::MAX)
                } else {
                    let value = self.fresh();
                    self.builder.emit(Instruction::VariantField {
                        dest: value,
                        value: result_value,
                        tag: 1,
                        index: 0,
                        field_ty: failure_ty.clone(),
                    });
                    value
                };
                self.scopes.push(LowerScope::default());
                let handler_ty = self
                    .binding_type(&attempt.handler.id)
                    .unwrap_or_else(|| failure_ty.clone());
                let handler_storage = self.strip_views(&handler_ty);
                let handler_slot = if handler_storage == Type::Nothing {
                    self.declare_variable(
                        &attempt.handler.name,
                        attempt.handler.id,
                        ValueId(u32::MAX),
                        handler_storage,
                    );
                    None
                } else {
                    let slot = self.fresh();
                    self.builder.emit(Instruction::Alloca {
                        dest: slot,
                        ty: handler_storage.clone(),
                    });
                    self.builder.emit(Instruction::Reinitialize {
                        pointer: slot,
                        value: failure_value,
                    });
                    if matches!(handler_storage, Type::Function { .. }) {
                        self.function_slots.insert(slot);
                    } else {
                        self.configure_drops(slot, &handler_storage, true);
                    }
                    self.declare_variable(
                        &attempt.handler.name,
                        attempt.handler.id,
                        slot,
                        handler_storage.clone(),
                    );
                    Some(slot)
                };
                let _ = handler_slot;
                let handler_falls = self.lower_block(&attempt.otherwise)?;
                if handler_falls {
                    self.emit_drop_scope(self.scopes.len() - 1);
                    self.scopes.pop();
                    self.builder.terminate(Terminator::Jump(join));
                } else {
                    self.scopes.pop();
                }
                self.builder.select_block(join);
                Ok(true)
            }
            StatementKind::StopRepeating | StatementKind::ContinueRepeating => {
                let Some((exit, continue_target, scope_depth)) = self.loops.last().copied() else {
                    return Err("loop control outside loop".to_owned());
                };
                let target = if matches!(statement.kind, StatementKind::StopRepeating) {
                    exit
                } else {
                    continue_target
                };
                let count = self.scopes.len();
                for index in (scope_depth..count).rev() {
                    self.emit_drop_scope(index);
                }
                self.builder.terminate(Terminator::Jump(target));
                Ok(false)
            }
            StatementKind::WithinScratch(block) | StatementKind::Unsafe(block) => {
                self.lower_block(block)
            }
            StatementKind::Expression(expression) => {
                let _ = self.lower_expression(expression)?;
                Ok(true)
            }
            other => Err(format!(
                "statement form {other:?} is not supported by the native subset yet"
            )),
        }
    }

    fn lower_moving_list_iteration(
        &mut self,
        list: ValueId,
        element: Type,
        variable: &ast::Identifier,
        body: &Block,
    ) -> Result<bool, String> {
        let outer_depth = self.scopes.len();
        self.scopes.push(LowerScope::default());
        let list_slot = self.fresh();
        let list_ty = Type::List(Box::new(element.clone()));
        self.builder.emit(Instruction::Alloca {
            dest: list_slot,
            ty: list_ty.clone(),
        });
        self.builder.emit(Instruction::Reinitialize {
            pointer: list_slot,
            value: list,
        });
        self.configure_drops(list_slot, &list_ty, true);
        self.declare(
            &format!("__moving_list_{}", list_slot.0),
            list_slot,
            list_ty,
        );

        let condition_block = self.builder.create_block("list_move_condition");
        let body_block = self.builder.create_block("list_move_body");
        let exit_block = self.builder.create_block("list_move_exit");
        self.builder.terminate(Terminator::Jump(condition_block));
        self.builder.select_block(condition_block);
        let length = self.fresh();
        self.builder.emit(Instruction::ListLen {
            dest: length,
            list,
            element: element.clone(),
        });
        let zero = self.builder.const_int(0, Type::NaturalNumber);
        let nonempty = self.builder.binary(BinaryOp::GreaterThan, length, zero);
        self.builder.terminate(Terminator::Branch {
            condition: nonempty,
            then_block: body_block,
            else_block: exit_block,
        });

        self.builder.select_block(body_block);
        let zero_index = self.builder.const_int(0, Type::WholeNumber);
        let owned_element = self.fresh();
        self.builder.emit(Instruction::ListRemoveAt {
            dest: owned_element,
            list,
            index: zero_index,
            element: element.clone(),
        });
        let variable_scope = self.scopes.len();
        self.scopes.push(LowerScope::default());
        let variable_slot = self.fresh();
        self.builder.emit(Instruction::Alloca {
            dest: variable_slot,
            ty: element.clone(),
        });
        self.builder.emit(Instruction::Reinitialize {
            pointer: variable_slot,
            value: owned_element,
        });
        self.configure_drops(variable_slot, &element, true);
        self.declare_variable(&variable.name, variable.id, variable_slot, element);
        let saved_dead = self.dead_places.clone();
        self.loops.push((exit_block, condition_block, outer_depth));
        let body_falls = self.lower_block(body)?;
        self.loops.pop();
        if body_falls {
            self.emit_drop_scope(variable_scope);
            self.builder.terminate(Terminator::Jump(condition_block));
        }
        self.dead_places = saved_dead;
        self.scopes.pop();

        self.builder.select_block(exit_block);
        self.emit_drop_scope(outer_depth);
        self.scopes.pop();
        Ok(true)
    }

    fn lower_moving_map_iteration(
        &mut self,
        map: ValueId,
        key: Type,
        value: Type,
        key_binding: &ast::Identifier,
        value_binding: &ast::Identifier,
        body: &Block,
    ) -> Result<bool, String> {
        let outer_depth = self.scopes.len();
        self.scopes.push(LowerScope::default());
        let map_slot = self.fresh();
        let map_ty = Type::Map(Box::new(key.clone()), Box::new(value.clone()));
        self.builder.emit(Instruction::Alloca {
            dest: map_slot,
            ty: map_ty.clone(),
        });
        self.builder.emit(Instruction::Reinitialize {
            pointer: map_slot,
            value: map,
        });
        self.configure_drops(map_slot, &map_ty, true);
        self.declare(&format!("__moving_map_{}", map_slot.0), map_slot, map_ty);

        let index_slot = self.fresh();
        self.builder.emit(Instruction::Alloca {
            dest: index_slot,
            ty: Type::WholeNumber,
        });
        let zero = self.builder.const_int(0, Type::WholeNumber);
        self.builder.emit(Instruction::Reinitialize {
            pointer: index_slot,
            value: zero,
        });
        let condition_block = self.builder.create_block("map_move_condition");
        let check_block = self.builder.create_block("map_move_check_slot");
        let entry_block = self.builder.create_block("map_move_entry");
        let increment_block = self.builder.create_block("map_move_increment");
        let exit_block = self.builder.create_block("map_move_exit");
        self.builder.terminate(Terminator::Jump(condition_block));

        self.builder.select_block(condition_block);
        let index = self.fresh();
        self.builder.emit(Instruction::Load {
            dest: index,
            pointer: index_slot,
        });
        let capacity = self.fresh();
        self.builder.emit(Instruction::MapCapacity {
            dest: capacity,
            map,
            key: key.clone(),
            value: value.clone(),
        });
        let signed_capacity = self.fresh();
        self.builder.emit(Instruction::Convert {
            dest: signed_capacity,
            value: capacity,
            target: Type::WholeNumber,
        });
        let in_bounds = self
            .builder
            .binary(BinaryOp::LessThan, index, signed_capacity);
        self.builder.terminate(Terminator::Branch {
            condition: in_bounds,
            then_block: check_block,
            else_block: exit_block,
        });

        self.builder.select_block(check_block);
        let state = self.fresh();
        self.builder.emit(Instruction::MapSlotState {
            dest: state,
            map,
            index,
            key: key.clone(),
            value: value.clone(),
        });
        let occupied = self.builder.const_int(1, Type::Byte);
        let is_occupied = self.builder.binary(BinaryOp::Equal, state, occupied);
        self.builder.terminate(Terminator::Branch {
            condition: is_occupied,
            then_block: entry_block,
            else_block: increment_block,
        });

        self.builder.select_block(entry_block);
        let owned_key = self.fresh();
        self.builder.emit(Instruction::MapTakeSlotKey {
            dest: owned_key,
            map,
            index,
            key: key.clone(),
            value: value.clone(),
        });
        let owned_value = self.fresh();
        self.builder.emit(Instruction::MapTakeSlotValue {
            dest: owned_value,
            map,
            index,
            key: key.clone(),
            value: value.clone(),
        });
        let variable_scope = self.scopes.len();
        self.scopes.push(LowerScope::default());
        let key_slot = self.fresh();
        self.builder.emit(Instruction::Alloca {
            dest: key_slot,
            ty: key.clone(),
        });
        self.builder.emit(Instruction::Reinitialize {
            pointer: key_slot,
            value: owned_key,
        });
        self.configure_drops(key_slot, &key, true);
        self.declare_variable(&key_binding.name, key_binding.id, key_slot, key.clone());
        let value_slot = self.fresh();
        self.builder.emit(Instruction::Alloca {
            dest: value_slot,
            ty: value.clone(),
        });
        self.builder.emit(Instruction::Reinitialize {
            pointer: value_slot,
            value: owned_value,
        });
        self.configure_drops(value_slot, &value, true);
        self.declare_variable(
            &value_binding.name,
            value_binding.id,
            value_slot,
            value.clone(),
        );
        let saved_dead = self.dead_places.clone();
        self.loops.push((exit_block, increment_block, outer_depth));
        let body_falls = self.lower_block(body)?;
        self.loops.pop();
        if body_falls {
            self.emit_drop_scope(variable_scope);
            self.builder.terminate(Terminator::Jump(increment_block));
        }
        self.dead_places = saved_dead;
        self.scopes.pop();

        self.builder.select_block(increment_block);
        let current = self.fresh();
        self.builder.emit(Instruction::Load {
            dest: current,
            pointer: index_slot,
        });
        let one = self.builder.const_int(1, Type::WholeNumber);
        let next = self.builder.binary(BinaryOp::Add, current, one);
        self.builder.emit(Instruction::Store {
            pointer: index_slot,
            value: next,
        });
        self.builder.terminate(Terminator::Jump(condition_block));

        self.builder.select_block(exit_block);
        self.emit_drop_scope(outer_depth);
        self.scopes.pop();
        Ok(true)
    }

    #[allow(clippy::type_complexity)]
    fn lower_place_with_info(
        &mut self,
        place: &Place,
    ) -> Result<(ValueId, Type, ValueId, Vec<String>), String> {
        match &place.kind {
            PlaceKind::Identifier(identifier) => {
                let (slot, ty) = self
                    .local(&identifier.name)
                    .ok_or_else(|| format!("unknown local `{}`", identifier.name))?;
                if self.closure_slots.contains_key(&slot) {
                    return Err(format!(
                        "concrete closure slot `{}` cannot be used as an ordinary assignable place",
                        identifier.name
                    ));
                }
                Ok((slot, ty, slot, Vec::new()))
            }
            PlaceKind::This => {
                let (slot, ty) = self
                    .local("this")
                    .ok_or_else(|| "`this` is not available".to_owned())?;
                Ok((slot, ty, slot, Vec::new()))
            }
            PlaceKind::Field { base, field } => {
                let (base_pointer, base_ty, root_slot, mut path) =
                    self.lower_place_with_info(base)?;
                let fields = self
                    .structure_fields(&base_ty)
                    .ok_or_else(|| format!("field access on non-structure `{base_ty}`"))?;
                let (index, field_ty) = fields
                    .iter()
                    .enumerate()
                    .find(|(_, (name, _))| name == &field.name)
                    .map(|(index, (_, ty))| (index, ty.clone()))
                    .ok_or_else(|| format!("unknown field `{}`", field.name))?;
                let dest = self.fresh();
                self.builder.emit(Instruction::FieldPtr {
                    dest,
                    base: base_pointer,
                    index: index as u32,
                    field_ty: field_ty.clone(),
                });
                path.push(field.name.clone());
                Ok((dest, field_ty, root_slot, path))
            }
            PlaceKind::Index { base, index } => {
                let (base_pointer, base_ty, root_slot, path) = self.lower_place_with_info(base)?;
                let base_ty = self.strip_views(&base_ty);
                let Type::List(element) = base_ty else {
                    return Err(format!(
                        "native indexed place requires a list, found `{base_ty}`"
                    ));
                };
                let list = self.fresh();
                self.builder.emit(Instruction::Load {
                    dest: list,
                    pointer: base_pointer,
                });
                let index_value = self.lower_expression(index)?;
                let pointer = self.fresh();
                self.builder.emit(Instruction::ListGetPtr {
                    dest: pointer,
                    list,
                    index: index_value,
                    element: (*element).clone(),
                });
                Ok((pointer, *element, root_slot, path))
            }
            PlaceKind::Missing => Err("missing place".to_owned()),
        }
    }

    #[allow(clippy::type_complexity)]
    fn lower_place_expression(
        &mut self,
        expression: &Expression,
    ) -> Result<Option<(ValueId, Type, ValueId, Vec<String>)>, String> {
        match &expression.kind {
            ExpressionKind::Identifier(identifier) => {
                let Some((slot, ty)) = self.local(&identifier.name) else {
                    return Ok(None);
                };
                if self.closure_slots.contains_key(&slot) {
                    return Ok(None);
                }
                Ok(Some((slot, ty, slot, Vec::new())))
            }
            ExpressionKind::This => {
                let Some((slot, ty)) = self.local("this") else {
                    return Ok(None);
                };
                Ok(Some((slot, ty, slot, Vec::new())))
            }
            ExpressionKind::Field { receiver, field } => {
                let Some((base_pointer, base_ty, root_slot, mut path)) =
                    self.lower_place_expression(receiver)?
                else {
                    return Ok(None);
                };
                let Some(fields) = self.structure_fields(&base_ty) else {
                    return Ok(None);
                };
                let Some((index, field_ty)) = fields
                    .iter()
                    .enumerate()
                    .find(|(_, (name, _))| name == &field.name)
                    .map(|(index, (_, ty))| (index, ty.clone()))
                else {
                    return Ok(None);
                };
                let dest = self.fresh();
                self.builder.emit(Instruction::FieldPtr {
                    dest,
                    base: base_pointer,
                    index: index as u32,
                    field_ty: field_ty.clone(),
                });
                path.push(field.name.clone());
                Ok(Some((dest, field_ty, root_slot, path)))
            }
            ExpressionKind::Index { receiver, index } => {
                let base_ty = self.strip_views(&self.expr_type(receiver)?);
                let Type::List(element) = base_ty else {
                    return Ok(None);
                };
                let receiver_place = self.lower_place_expression(receiver)?;
                let (list, root_slot, path) = if let Some((pointer, _, root, path)) = receiver_place
                {
                    let list = self.fresh();
                    self.builder.emit(Instruction::Load {
                        dest: list,
                        pointer,
                    });
                    (list, root, path)
                } else {
                    (
                        self.lower_expression(receiver)?,
                        ValueId(u32::MAX),
                        Vec::new(),
                    )
                };
                let index_value = self.lower_expression(index)?;
                let pointer = self.fresh();
                self.builder.emit(Instruction::ListGetPtr {
                    dest: pointer,
                    list,
                    index: index_value,
                    element: (*element).clone(),
                });
                Ok(Some((pointer, *element, root_slot, path)))
            }
            ExpressionKind::Parenthesized(inner) => self.lower_place_expression(inner),
            _ => Ok(None),
        }
    }

    fn lower_owned_value(&mut self, expression: &Expression) -> Result<ValueId, String> {
        let unwrapped = self.unwrap_parenthesized(expression);
        if let ExpressionKind::Identifier(identifier) = &unwrapped.kind {
            if let Some(capture) = self.captures.get(&identifier.name) {
                if !self.is_copy(&capture.ty)
                    && type_needs_cleanup_cleanup(self.interface, &capture.ty, 0)
                {
                    return Err(format!(
                        "moving non-Copy capture `{}` out of a closure is unsupported because its environment has no moved-field state",
                        identifier.name
                    ));
                }
            }
            if let Some((slot, _)) = self.local(&identifier.name) {
                if self.closure_slots.contains_key(&slot) {
                    let owned_closure = self.fresh();
                    self.builder.emit(Instruction::ClosureMoveOut {
                        dest: owned_closure,
                        pointer: slot,
                    });
                    self.mark_dead(slot, &[]);
                    let fn_value = self.fresh();
                    self.builder.emit(Instruction::FunctionValueFromClosure {
                        dest: fn_value,
                        closure: owned_closure,
                    });
                    return Ok(fn_value);
                }
            }
        }
        if let ExpressionKind::Closure(closure) = &unwrapped.kind {
            let (closure_value, _, _) = self.lower_closure_value(unwrapped, closure)?;
            let fn_value = self.fresh();
            self.builder.emit(Instruction::FunctionValueFromClosure {
                dest: fn_value,
                closure: closure_value,
            });
            return Ok(fn_value);
        }
        if let Some((pointer, ty, root_slot, path)) = self.lower_place_expression(expression)? {
            if !self.is_copy(&ty) {
                let dest = self.fresh();
                self.builder.emit(Instruction::MoveOut { dest, pointer });
                self.clear_drop_flags(root_slot, &path);
                self.mark_dead(root_slot, &path);
                return Ok(dest);
            }
        }
        let value = self.lower_expression(expression)?;
        if self.expr_type(expression)? == Type::Text {
            self.take_text_temporary(value);
        }
        Ok(value)
    }

    fn lower_nothing_expression(&mut self, expression: &Expression) -> Result<(), String> {
        if matches!(
            self.unwrap_parenthesized(expression).kind,
            ExpressionKind::Literal(Literal::Nothing)
        ) {
            return Ok(());
        }
        let _ = self.lower_expression(expression)?;
        Ok(())
    }

    fn lower_view_value(
        &mut self,
        expression: &Expression,
        mutable: bool,
        tokens: &mut Vec<ValueId>,
    ) -> Result<ValueId, String> {
        let expr_ty = self.expr_type(expression)?;
        if matches!(self.strip_views(&expr_ty), Type::Boxed(_)) {
            if mutable {
                return Err(
                    "`changing` access through a box is not supported by the native subset yet"
                        .to_owned(),
                );
            }
            // Auto-deref: a box argument to a `borrowed T` parameter reads the
            // inner value. The caller retains ownership of the box, so nothing
            // is freed here.
            let box_value = self.lower_expression(expression)?;
            let inner = self.fresh();
            self.builder.emit(Instruction::Load {
                dest: inner,
                pointer: box_value,
            });
            return Ok(inner);
        }
        if let Some((pointer, ty, _, _)) = self.lower_place_expression(expression)? {
            let token = self.fresh();
            self.builder.emit(Instruction::Borrow {
                dest: token,
                pointer,
                mutable,
            });
            tokens.push(token);
            let value = self.fresh();
            self.builder.emit(Instruction::Load {
                dest: value,
                pointer,
            });
            let _ = ty;
            return Ok(value);
        }
        self.lower_expression(expression)
    }

    fn emit_drop_field_entries(&mut self, slot: ValueId, ty: &Type, path: &[String]) {
        let Some(info) = self.drop_info.get(&slot).cloned() else {
            return;
        };
        let actions: Vec<DropFlag> = info
            .actions
            .into_iter()
            .filter(|action| {
                (action.path.starts_with(path) || path.starts_with(&action.path))
                    && !self.action_dead(slot, &action.path)
            })
            .collect();
        for action in actions {
            self.emit_action_drop(slot, ty, &action);
        }
    }

    fn lower_expression(&mut self, expression: &Expression) -> Result<ValueId, String> {
        let outermost = self.text_expression_depth == 0;
        self.text_expression_depth += 1;
        let result = self.lower_expression_inner(expression);
        self.text_expression_depth -= 1;
        if outermost {
            let keep = match &result {
                Ok(value) if self.expr_type(expression)? == Type::Text => Some(*value),
                _ => None,
            };
            self.drop_text_temporaries_except(keep);
        }
        result
    }

    fn lower_expression_inner(&mut self, expression: &Expression) -> Result<ValueId, String> {
        match &expression.kind {
            ExpressionKind::Parenthesized(inner) => self.lower_expression(inner),
            ExpressionKind::Literal(literal) => match literal {
                Literal::Integer(value) => {
                    let ty = self.expr_type(expression)?;
                    Ok(self.builder.const_int(*value as i64, ty))
                }
                Literal::Decimal(value) => {
                    let dest = self.fresh();
                    self.builder.emit(Instruction::ConstDecimal {
                        dest,
                        bits: value.to_f64().to_bits(),
                    });
                    Ok(dest)
                }
                Literal::Text(value) => {
                    let text = self.builder.const_text(value.clone());
                    self.register_text_temporary(text);
                    Ok(text)
                }
                Literal::Truth(value) => Ok(self.builder.const_truth(*value)),
                Literal::None => self.make_variant(expression, 1, Vec::new()),
                Literal::Nothing => Err(
                    "`nothing` values are not supported in this native expression subset"
                        .to_owned(),
                ),
            },
            ExpressionKind::This => {
                let (slot, _) = self
                    .local("this")
                    .ok_or_else(|| "`this` is not available".to_owned())?;
                let dest = self.fresh();
                self.builder.emit(Instruction::Load {
                    dest,
                    pointer: slot,
                });
                Ok(dest)
            }
            ExpressionKind::Identifier(identifier) => {
                if let Some((slot, _)) = self.local(&identifier.name) {
                    if self.closure_slots.contains_key(&slot) {
                        return Err(format!(
                            "concrete closure `{}` cannot be read as an ordinary value without moving or invoking it",
                            identifier.name
                        ));
                    }
                    let dest = self.fresh();
                    self.builder.emit(Instruction::Load {
                        dest,
                        pointer: slot,
                    });
                    return Ok(dest);
                }
                if let Some(binding) = self.captures.get(&identifier.name).cloned() {
                    let Some((_, environment)) = self.closure_environment.clone() else {
                        return Err(format!(
                            "closure capture `{}` has no hidden environment parameter in `{}`",
                            identifier.name, self.enclosing_symbol
                        ));
                    };
                    let dest = self.fresh();
                    self.builder.emit(Instruction::ClosureEnvironmentReadField {
                        dest,
                        environment,
                        field_index: binding.field_index,
                        field_ty: binding.ty,
                    });
                    return Ok(dest);
                }
                if let Some(constant) = self.constants.get(&identifier.name).copied() {
                    if self
                        .lowering_constant
                        .iter()
                        .any(|name| name == &identifier.name)
                    {
                        return Err(format!("cyclic constant `{}`", identifier.name));
                    }
                    self.lowering_constant.push(identifier.name.clone());
                    let result = self.lower_expression(constant);
                    self.lowering_constant.pop();
                    return result;
                }
                Err(format!(
                    "native lowering cannot resolve identifier `{}`",
                    identifier.name
                ))
            }
            ExpressionKind::Closure(closure) => {
                let (closure_value, _, _) = self.lower_closure_value(expression, closure)?;
                let fn_value = self.fresh();
                self.builder.emit(Instruction::FunctionValueFromClosure {
                    dest: fn_value,
                    closure: closure_value,
                });
                Ok(fn_value)
            }
            ExpressionKind::Field { receiver, field } => {
                if let Some((choice, tag, case_fields)) = self.resolve_choice_case_path(expression)
                {
                    if !case_fields.is_empty() {
                        return Err(format!(
                            "choice case `{}.{}` requires {} payload argument(s)",
                            choice.name,
                            field.name,
                            case_fields.len()
                        ));
                    }
                    return self.make_variant(expression, tag, Vec::new());
                }
                if let Some((pointer, _, _, _)) = self.lower_place_expression(expression)? {
                    let dest = self.fresh();
                    self.builder.emit(Instruction::Load { dest, pointer });
                    return Ok(dest);
                }
                let receiver_value = self.lower_expression(receiver)?;
                let receiver_ty = self.expr_type(receiver)?;
                let base = self.strip_views(&receiver_ty);
                let structure = self
                    .find_structure(&base)
                    .ok_or_else(|| format!("field access on non-structure `{receiver_ty}`"))?;
                let index = structure
                    .fields
                    .iter()
                    .position(|candidate| candidate.name == field.name)
                    .ok_or_else(|| format!("unknown field `{}`", field.name))?;
                let field_ty = self.expr_type(expression)?;
                let temp = self.fresh();
                self.builder.emit(Instruction::Alloca {
                    dest: temp,
                    ty: base,
                });
                self.builder.emit(Instruction::Store {
                    pointer: temp,
                    value: receiver_value,
                });
                let ptr = self.fresh();
                self.builder.emit(Instruction::FieldPtr {
                    dest: ptr,
                    base: temp,
                    index: index as u32,
                    field_ty,
                });
                let dest = self.fresh();
                self.builder.emit(Instruction::Load { dest, pointer: ptr });
                Ok(dest)
            }
            ExpressionKind::Index { .. } => {
                let Some((pointer, _, _, _)) = self.lower_place_expression(expression)? else {
                    return Err("native indexing currently requires a list place".to_owned());
                };
                let dest = self.fresh();
                self.builder.emit(Instruction::Load { dest, pointer });
                Ok(dest)
            }
            ExpressionKind::Some(inner) => {
                if self.expr_type(inner)? == Type::Nothing {
                    return self.make_variant(expression, 0, Vec::new());
                }
                let value = self.lower_owned_value(inner)?;
                self.make_variant(expression, 0, vec![value])
            }
            ExpressionKind::Success(inner) => {
                if self.expr_type(inner)? == Type::Nothing {
                    return self.make_variant(expression, 0, Vec::new());
                }
                let value = self.lower_owned_value(inner)?;
                self.make_variant(expression, 0, vec![value])
            }
            ExpressionKind::Failure(inner) => {
                if self.expr_type(inner)? == Type::Nothing {
                    return self.make_variant(expression, 1, Vec::new());
                }
                let value = self.lower_owned_value(inner)?;
                self.make_variant(expression, 1, vec![value])
            }
            ExpressionKind::Boxed(inner) => {
                let inner_ty = self.expr_type(inner)?;
                let value = self.lower_owned_value(inner)?;
                let dest = self.fresh();
                self.builder.emit(Instruction::AllocBox {
                    dest,
                    ty: inner_ty,
                    value,
                });
                Ok(dest)
            }
            ExpressionKind::Unboxed(inner) => {
                let box_value = self.lower_owned_value(inner)?;
                let inner_ty = match self.strip_views(&self.expr_type(inner)?) {
                    Type::Boxed(inner) => *inner,
                    other => {
                        return Err(format!("`unbox` requires a boxed value, found `{other}`"));
                    }
                };
                let dest = self.fresh();
                self.builder.emit(Instruction::Load {
                    dest,
                    pointer: box_value,
                });
                self.builder.emit(Instruction::FreeBox { value: box_value });
                let _ = inner_ty;
                Ok(dest)
            }
            ExpressionKind::Unary { operator, operand } => {
                let operand = self.lower_expression(operand)?;
                let dest = self.fresh();
                let op = match operator {
                    UnaryOperator::Not => UnaryOp::Not,
                    UnaryOperator::Negate => UnaryOp::Negate,
                    UnaryOperator::BitwiseNot => UnaryOp::BitwiseNot,
                };
                self.builder.emit(Instruction::Unary { dest, op, operand });
                Ok(dest)
            }
            ExpressionKind::Binary {
                operator,
                left,
                right,
            } => {
                let left_value = self.lower_expression(left)?;
                let right_value = self.lower_expression(right)?;
                let left_ty = self.strip_views(&self.expr_type(left)?);
                let result_ty = self.expr_type(expression)?;
                if let Type::Named { .. } = left_ty {
                    let contract = match operator {
                        BinaryOperator::Add => Some(("Addable", "add")),
                        BinaryOperator::Subtract => Some(("Subtractable", "subtract")),
                        BinaryOperator::Multiply => Some(("Multipliable", "multiply")),
                        BinaryOperator::Divide => Some(("Dividable", "divide")),
                        BinaryOperator::Modulo => Some(("Remainderable", "remainder")),
                        BinaryOperator::Equal | BinaryOperator::NotEqual => {
                            Some(("Equal", "equals"))
                        }
                        BinaryOperator::LessThan
                        | BinaryOperator::GreaterThan
                        | BinaryOperator::AtMost
                        | BinaryOperator::AtLeast => Some(("Ordered", "compare")),
                        _ => None,
                    };
                    if let Some((contract, method)) = contract {
                        let implementation =
                            self.find_impl(contract, &left_ty).ok_or_else(|| {
                                format!("missing implementation of `{contract}` for `{left_ty}`")
                            })?;
                        let symbol =
                            impl_symbol(&implementation.contract, &implementation.target, method);
                        let call_ty = if method == "compare" {
                            Type::WholeNumber
                        } else if method == "equals" {
                            Type::Truth
                        } else {
                            result_ty.clone()
                        };
                        let call = self.fresh();
                        self.builder.emit(Instruction::Call {
                            dest: Some(call),
                            callee: symbol,
                            arguments: vec![left_value, right_value],
                            result: call_ty.clone(),
                        });
                        if method == "equals" {
                            if matches!(operator, BinaryOperator::NotEqual) {
                                let dest = self.fresh();
                                self.builder.emit(Instruction::Unary {
                                    dest,
                                    op: UnaryOp::Not,
                                    operand: call,
                                });
                                return Ok(dest);
                            }
                            return Ok(call);
                        }
                        if method == "compare" {
                            let zero = self.builder.const_int(0, Type::WholeNumber);
                            let op = match operator {
                                BinaryOperator::LessThan => BinaryOp::LessThan,
                                BinaryOperator::GreaterThan => BinaryOp::GreaterThan,
                                BinaryOperator::AtMost => BinaryOp::AtMost,
                                BinaryOperator::AtLeast => BinaryOp::AtLeast,
                                _ => BinaryOp::Equal,
                            };
                            return Ok(self.builder.binary(op, call, zero));
                        }
                        return Ok(call);
                    }
                }
                let op = match operator {
                    BinaryOperator::Or => BinaryOp::Or,
                    BinaryOperator::And => BinaryOp::And,
                    BinaryOperator::BitwiseOr => BinaryOp::BitOr,
                    BinaryOperator::BitwiseExclusiveOr => BinaryOp::BitXor,
                    BinaryOperator::BitwiseAnd => BinaryOp::BitAnd,
                    BinaryOperator::ShiftLeft => BinaryOp::ShiftLeft,
                    BinaryOperator::ShiftRight => BinaryOp::ShiftRight,
                    BinaryOperator::JoinedWith => BinaryOp::JoinText,
                    BinaryOperator::Add => BinaryOp::Add,
                    BinaryOperator::Subtract => BinaryOp::Subtract,
                    BinaryOperator::Multiply => BinaryOp::Multiply,
                    BinaryOperator::Divide => BinaryOp::Divide,
                    BinaryOperator::Modulo => BinaryOp::Remainder,
                    BinaryOperator::Equal => BinaryOp::Equal,
                    BinaryOperator::NotEqual => BinaryOp::NotEqual,
                    BinaryOperator::LessThan => BinaryOp::LessThan,
                    BinaryOperator::GreaterThan => BinaryOp::GreaterThan,
                    BinaryOperator::AtMost => BinaryOp::AtMost,
                    BinaryOperator::AtLeast => BinaryOp::AtLeast,
                };
                let value = self.builder.binary(op, left_value, right_value);
                if result_ty == Type::Text {
                    self.register_text_temporary(value);
                }
                Ok(value)
            }
            ExpressionKind::Convert { value, .. } => {
                let source_ty = self.expr_type(value)?;
                let value = self.lower_expression(value)?;
                let target = self.expr_type(expression)?;
                let dest = self.fresh();
                if source_ty == Type::Text && target == Type::Text {
                    self.builder.emit(Instruction::TextClone {
                        dest,
                        source: value,
                    });
                } else {
                    self.builder.emit(Instruction::Convert {
                        dest,
                        value,
                        target: target.clone(),
                    });
                }
                if target == Type::Text {
                    self.register_text_temporary(dest);
                }
                Ok(dest)
            }
            ExpressionKind::Collection(entries) => {
                let collection_ty = self.expr_type(expression)?;
                match collection_ty {
                    Type::List(element) => {
                        if entries.iter().any(|entry| entry.value.is_some()) {
                            return Err("list literal contains a map entry".to_owned());
                        }
                        let list = self.fresh();
                        self.builder.emit(Instruction::ListNew {
                            dest: list,
                            element: (*element).clone(),
                        });
                        for entry in entries {
                            let value = self.lower_owned_value(&entry.element)?;
                            let dest = self.fresh();
                            self.builder.emit(Instruction::ListPush {
                                dest,
                                list,
                                value,
                                element: (*element).clone(),
                            });
                        }
                        Ok(list)
                    }
                    Type::Map(key, value_ty) => {
                        let map = self.fresh();
                        self.builder.emit(Instruction::MapNew {
                            dest: map,
                            key: (*key).clone(),
                            value: (*value_ty).clone(),
                        });
                        for entry in entries {
                            let Some(value_expression) = &entry.value else {
                                return Err("map literal entry is missing its value".to_owned());
                            };
                            let key_value = self.lower_owned_value(&entry.element)?;
                            let value = self.lower_owned_value(value_expression)?;
                            let previous = self.fresh();
                            self.builder.emit(Instruction::MapInsert {
                                dest: previous,
                                map,
                                key_operand: key_value,
                                value_operand: value,
                                key: (*key).clone(),
                                value: (*value_ty).clone(),
                                hash_callback: map_hash_callback_symbol(&key),
                                eq_callback: map_eq_callback_symbol(&key),
                                key_drop_callback: collection_drop_callback_symbol(&key),
                            });
                            self.emit_cleanup_complete(previous, &Type::Option(value_ty.clone()))?;
                        }
                        Ok(map)
                    }
                    other => Err(format!("collection literal has unsupported type `{other}`")),
                }
            }
            ExpressionKind::Call { callee, arguments } => {
                let Some(call) = self.typed.calls.get(&expression.id).cloned() else {
                    return Err("missing resolved call during lowering".to_owned());
                };
                match call {
                    ResolvedCall::ChoiceCase {
                        choice: choice_canonical,
                        case: case_name,
                        ..
                    } => {
                        let choice = self
                            .find_choice(&choice_canonical)
                            .ok_or_else(|| format!("unknown choice `{choice_canonical}`"))?;
                        let (tag, case) = choice
                            .cases
                            .iter()
                            .enumerate()
                            .find(|(_, case)| case.name == case_name)
                            .ok_or_else(|| format!("unknown case `{case_name}`"))?;
                        let result_ty = self.expr_type(expression)?;
                        let arguments_types = match &result_ty {
                            Type::Named { arguments, .. } => arguments.clone(),
                            _ => Vec::new(),
                        };
                        let substitutions: Vec<(String, Type)> = choice
                            .generics
                            .iter()
                            .map(|generic| generic.name.clone())
                            .zip(arguments_types)
                            .collect();
                        let mut values = Vec::new();
                        for (index, argument) in arguments.iter().enumerate() {
                            let field_ty = case
                                .fields
                                .get(index)
                                .map(|field| field.ty.substitute(&substitutions));
                            let Some(field_ty) = field_ty else {
                                continue;
                            };
                            if field_ty == Type::Nothing {
                                continue;
                            }
                            let value = match field_ty {
                                Type::Borrowed(_) => {
                                    let mut tokens = Vec::new();
                                    let value =
                                        self.lower_view_value(&argument.value, false, &mut tokens)?;
                                    for token in tokens.into_iter().rev() {
                                        self.builder.emit(Instruction::EndBorrow { borrow: token });
                                    }
                                    value
                                }
                                _ => self.lower_owned_value(&argument.value)?,
                            };
                            values.push(value);
                        }
                        let dest = self.fresh();
                        self.builder.emit(Instruction::MakeVariant {
                            dest,
                            ty: result_ty,
                            tag: tag as u32,
                            fields: values,
                        });
                        Ok(dest)
                    }
                    ResolvedCall::Structure { canonical, .. } => {
                        let expr_ty = self.expr_type(expression)?;
                        let Type::Named { name, .. } = &expr_ty else {
                            return Err(
                                "structure construction did not have a named type".to_owned()
                            );
                        };
                        let _ = canonical;
                        let mut values = Vec::new();
                        let fields = self
                            .structure_fields(&expr_ty)
                            .ok_or_else(|| format!("unknown structure `{name}`"))?;
                        for argument in arguments {
                            let argument_name = argument
                                .name
                                .as_ref()
                                .map(|name| name.name.clone())
                                .ok_or_else(|| {
                                    "positional argument in structure constructor".to_owned()
                                })?;
                            let field_ty = fields
                                .iter()
                                .find(|(field_name, _)| field_name == &argument_name)
                                .map(|(_, field_ty)| field_ty)
                                .ok_or_else(|| {
                                    format!("unknown field `{argument_name}` in `{name}`")
                                })?;
                            let value = if field_ty == &Type::Nothing {
                                self.lower_nothing_expression(&argument.value)?;
                                None
                            } else {
                                Some(self.lower_owned_value(&argument.value)?)
                            };
                            values.push((argument_name, value));
                        }
                        let slot = self.fresh();
                        self.builder.emit(Instruction::Alloca {
                            dest: slot,
                            ty: expr_ty.clone(),
                        });
                        for (index, (field_name, field_ty)) in fields.iter().enumerate() {
                            if field_ty == &Type::Nothing {
                                continue;
                            }
                            let value = values
                                .iter()
                                .find(|(name, _)| name == field_name)
                                .and_then(|(_, value)| *value)
                                .ok_or_else(|| format!("missing field `{field_name}`"))?;
                            let ptr = self.fresh();
                            self.builder.emit(Instruction::FieldPtr {
                                dest: ptr,
                                base: slot,
                                index: index as u32,
                                field_ty: field_ty.clone(),
                            });
                            self.builder.emit(Instruction::Store {
                                pointer: ptr,
                                value,
                            });
                        }
                        let dest = self.fresh();
                        self.builder.emit(Instruction::Load {
                            dest,
                            pointer: slot,
                        });
                        Ok(dest)
                    }
                    ResolvedCall::Method {
                        name: method,
                        receiver,
                    } => {
                        let receiver = self.subst_ty(&receiver);
                        let ExpressionKind::Field {
                            receiver: receiver_expr,
                            ..
                        } = &callee.kind
                        else {
                            return Err("method call without receiver".to_owned());
                        };
                        match self.strip_views(&receiver) {
                            Type::List(element) => {
                                let element = *element;
                                let list = self.lower_expression(receiver_expr)?;
                                let dest = self.fresh();
                                match method.as_str() {
                                    "length" if arguments.is_empty() => {
                                        self.builder.emit(Instruction::ListLen {
                                            dest,
                                            list,
                                            element,
                                        });
                                        return Ok(dest);
                                    }
                                    "capacity" if arguments.is_empty() => {
                                        self.builder.emit(Instruction::ListCapacity {
                                            dest,
                                            list,
                                            element,
                                        });
                                        return Ok(dest);
                                    }
                                    "is_empty" if arguments.is_empty() => {
                                        let length = self.fresh();
                                        self.builder.emit(Instruction::ListLen {
                                            dest: length,
                                            list,
                                            element,
                                        });
                                        let zero = self.builder.const_int(0, Type::NaturalNumber);
                                        return Ok(self.builder.binary(
                                            BinaryOp::Equal,
                                            length,
                                            zero,
                                        ));
                                    }
                                    "push" if arguments.len() == 1 => {
                                        let value = self.lower_owned_value(&arguments[0].value)?;
                                        self.builder.emit(Instruction::ListPush {
                                            dest,
                                            list,
                                            value,
                                            element,
                                        });
                                        return Ok(dest);
                                    }
                                    "get" if arguments.len() == 1 => {
                                        let index = self.lower_expression(&arguments[0].value)?;
                                        self.builder.emit(Instruction::ListGetOption {
                                            dest,
                                            list,
                                            index,
                                            element,
                                        });
                                        return Ok(dest);
                                    }
                                    "pop" if arguments.is_empty() => {
                                        self.builder.emit(Instruction::ListPop {
                                            dest,
                                            list,
                                            element,
                                        });
                                        return Ok(dest);
                                    }
                                    "insert_at" if arguments.len() == 2 => {
                                        let index = self.lower_expression(&arguments[0].value)?;
                                        let value = self.lower_owned_value(&arguments[1].value)?;
                                        self.builder.emit(Instruction::ListInsertAt {
                                            dest,
                                            list,
                                            index,
                                            value,
                                            element,
                                        });
                                        return Ok(dest);
                                    }
                                    "remove_at" if arguments.len() == 1 => {
                                        let index = self.lower_expression(&arguments[0].value)?;
                                        self.builder.emit(Instruction::ListRemoveAt {
                                            dest,
                                            list,
                                            index,
                                            element,
                                        });
                                        return Ok(dest);
                                    }
                                    "clear" if arguments.is_empty() => {
                                        self.builder.emit(Instruction::ListClear {
                                            dest,
                                            list,
                                            element: element.clone(),
                                            drop_callback: collection_drop_callback_symbol(
                                                &element,
                                            ),
                                        });
                                        return Ok(dest);
                                    }
                                    _ => {}
                                }
                            }
                            Type::Map(key, value) => {
                                let map = self.lower_expression(receiver_expr)?;
                                if method == "length" && arguments.is_empty() {
                                    let dest = self.fresh();
                                    self.builder.emit(Instruction::MapLen {
                                        dest,
                                        map,
                                        key: *key,
                                        value: *value,
                                    });
                                    return Ok(dest);
                                }
                                if method == "is_empty" && arguments.is_empty() {
                                    let length = self.fresh();
                                    self.builder.emit(Instruction::MapLen {
                                        dest: length,
                                        map,
                                        key: *key,
                                        value: *value,
                                    });
                                    let zero = self.builder.const_int(0, Type::NaturalNumber);
                                    return Ok(self.builder.binary(BinaryOp::Equal, length, zero));
                                }
                                if method == "contains" && arguments.len() == 1 {
                                    let mut tokens = Vec::new();
                                    let key_operand = self.lower_view_value(
                                        &arguments[0].value,
                                        false,
                                        &mut tokens,
                                    )?;
                                    let dest = self.fresh();
                                    self.builder.emit(Instruction::MapContains {
                                        dest,
                                        map,
                                        key_operand,
                                        key: *key.clone(),
                                        value: *value.clone(),
                                        hash_callback: map_hash_callback_symbol(&key),
                                        eq_callback: map_eq_callback_symbol(&key),
                                    });
                                    for token in tokens.into_iter().rev() {
                                        self.builder.emit(Instruction::EndBorrow { borrow: token });
                                    }
                                    return Ok(dest);
                                }
                                if method == "get" && arguments.len() == 1 {
                                    let mut tokens = Vec::new();
                                    let key_operand = self.lower_view_value(
                                        &arguments[0].value,
                                        false,
                                        &mut tokens,
                                    )?;
                                    let dest = self.fresh();
                                    self.builder.emit(Instruction::MapGetOption {
                                        dest,
                                        map,
                                        key_operand,
                                        key: *key.clone(),
                                        value: *value.clone(),
                                        hash_callback: map_hash_callback_symbol(&key),
                                        eq_callback: map_eq_callback_symbol(&key),
                                    });
                                    for token in tokens.into_iter().rev() {
                                        self.builder.emit(Instruction::EndBorrow { borrow: token });
                                    }
                                    return Ok(dest);
                                }
                                if method == "insert" && arguments.len() == 2 {
                                    let key_operand =
                                        self.lower_owned_value(&arguments[0].value)?;
                                    let value_operand =
                                        self.lower_owned_value(&arguments[1].value)?;
                                    let dest = self.fresh();
                                    self.builder.emit(Instruction::MapInsert {
                                        dest,
                                        map,
                                        key_operand,
                                        value_operand,
                                        key: *key.clone(),
                                        value: *value.clone(),
                                        hash_callback: map_hash_callback_symbol(&key),
                                        eq_callback: map_eq_callback_symbol(&key),
                                        key_drop_callback: collection_drop_callback_symbol(&key),
                                    });
                                    return Ok(dest);
                                }
                                if method == "remove" && arguments.len() == 1 {
                                    let mut tokens = Vec::new();
                                    let key_operand = self.lower_view_value(
                                        &arguments[0].value,
                                        false,
                                        &mut tokens,
                                    )?;
                                    let dest = self.fresh();
                                    self.builder.emit(Instruction::MapRemove {
                                        dest,
                                        map,
                                        key_operand,
                                        key: *key.clone(),
                                        value: *value.clone(),
                                        hash_callback: map_hash_callback_symbol(&key),
                                        eq_callback: map_eq_callback_symbol(&key),
                                        key_drop_callback: collection_drop_callback_symbol(&key),
                                    });
                                    for token in tokens.into_iter().rev() {
                                        self.builder.emit(Instruction::EndBorrow { borrow: token });
                                    }
                                    return Ok(dest);
                                }
                                if method == "clear" && arguments.is_empty() {
                                    let dest = self.fresh();
                                    self.builder.emit(Instruction::MapClear {
                                        dest,
                                        map,
                                        key: *key.clone(),
                                        value: *value.clone(),
                                        key_drop_callback: collection_drop_callback_symbol(&key),
                                        value_drop_callback: collection_drop_callback_symbol(
                                            &value,
                                        ),
                                    });
                                    return Ok(dest);
                                }
                            }
                            _ => {}
                        }
                        let Some((contract, info)) = self.find_method_impl(&receiver, &method)
                        else {
                            let base = self.strip_views(&receiver);
                            let mut tokens = Vec::new();
                            if let Some(value) = self.lower_builtin_contract_method(
                                &method,
                                &base,
                                receiver_expr,
                                arguments,
                                &mut tokens,
                            )? {
                                for token in tokens.into_iter().rev() {
                                    self.builder.emit(Instruction::EndBorrow { borrow: token });
                                }
                                return Ok(value);
                            }
                            return Err(format!("method `{method}` not found for `{receiver}`"));
                        };
                        let symbol = impl_symbol(&contract, &receiver, &info.name);
                        let mut tokens = Vec::new();
                        let receiver_value = match info.receiver {
                            ReceiverKind::Borrowed => {
                                self.lower_view_value(receiver_expr, false, &mut tokens)?
                            }
                            ReceiverKind::Changing => {
                                self.lower_view_value(receiver_expr, true, &mut tokens)?
                            }
                            ReceiverKind::Owning => self.lower_owned_value(receiver_expr)?,
                        };
                        let mut values = vec![receiver_value];
                        for (index, argument) in arguments.iter().enumerate() {
                            let value = match info.parameters.get(index).map(|p| &p.ty) {
                                Some(Type::Borrowed(_)) => {
                                    self.lower_view_value(&argument.value, false, &mut tokens)?
                                }
                                Some(Type::Changing(_)) => {
                                    self.lower_view_value(&argument.value, true, &mut tokens)?
                                }
                                _ => self.lower_owned_value(&argument.value)?,
                            };
                            values.push(value);
                        }
                        let result_type = self.expr_type(expression)?;
                        let dest = if result_type == Type::Nothing {
                            None
                        } else {
                            Some(self.fresh())
                        };
                        self.builder.emit(Instruction::Call {
                            dest,
                            callee: symbol,
                            arguments: values,
                            result: result_type.clone(),
                        });
                        if result_type == Type::Text {
                            if let Some(dest) = dest {
                                self.register_text_temporary(dest);
                            }
                        }
                        for token in tokens.into_iter().rev() {
                            self.builder.emit(Instruction::EndBorrow { borrow: token });
                        }
                        Ok(dest.unwrap_or(ValueId(u32::MAX)))
                    }
                    ResolvedCall::Builtin { name } if name == "clone" => {
                        let Some(argument) = arguments.first() else {
                            return Err("clone without argument".to_owned());
                        };
                        let mut tokens = Vec::new();
                        let value = self.lower_view_value(&argument.value, false, &mut tokens)?;
                        let source_ty = self.strip_views(&self.expr_type(&argument.value)?);
                        let dest = self.fresh();
                        match &source_ty {
                            Type::Text => {
                                self.builder.emit(Instruction::TextClone {
                                    dest,
                                    source: value,
                                });
                                self.register_text_temporary(dest);
                            }
                            Type::List(element)
                                if **element == Type::Text || self.is_copy(element) =>
                            {
                                self.builder.emit(Instruction::ListClone {
                                    dest,
                                    list: value,
                                    element: (**element).clone(),
                                    clone_callback: collection_clone_callback_symbol(element),
                                });
                            }
                            Type::Map(key, map_value)
                                if (**key == Type::Text || self.is_copy(key))
                                    && (**map_value == Type::Text || self.is_copy(map_value)) =>
                            {
                                self.builder.emit(Instruction::MapClone {
                                    dest,
                                    map: value,
                                    key: (**key).clone(),
                                    value: (**map_value).clone(),
                                    hash_callback: map_hash_callback_symbol(key),
                                    eq_callback: map_eq_callback_symbol(key),
                                    clone_key_callback: collection_clone_callback_symbol(key),
                                    clone_value_callback: collection_clone_callback_symbol(
                                        map_value,
                                    ),
                                });
                            }
                            Type::Named { name, .. } if name == "Problem" => {
                                self.clone_problem_into(value, dest, &source_ty)?;
                            }
                            _ if self.is_copy(&source_ty) => {
                                self.builder.emit(Instruction::Copy {
                                    dest,
                                    source: value,
                                });
                            }
                            _ => {
                                return Err(format!(
                                    "native deep clone is not yet supported for `{source_ty}`"
                                ));
                            }
                        }
                        for token in tokens.into_iter().rev() {
                            self.builder.emit(Instruction::EndBorrow { borrow: token });
                        }
                        Ok(dest)
                    }
                    ResolvedCall::Builtin { name } if name == "new_list" => {
                        let Type::List(element) = self.expr_type(expression)? else {
                            return Err("`new_list` did not resolve to a list type".to_owned());
                        };
                        let dest = self.fresh();
                        if let Some(argument) = arguments.first() {
                            let capacity = self.lower_expression(&argument.value)?;
                            self.builder.emit(Instruction::ListWithCapacity {
                                dest,
                                capacity,
                                element: *element,
                            });
                        } else {
                            self.builder.emit(Instruction::ListNew {
                                dest,
                                element: *element,
                            });
                        }
                        Ok(dest)
                    }
                    ResolvedCall::Builtin { name } if name == "new_map" => {
                        let Type::Map(key, value) = self.expr_type(expression)? else {
                            return Err("`new_map` did not resolve to a map type".to_owned());
                        };
                        let dest = self.fresh();
                        self.builder.emit(Instruction::MapNew {
                            dest,
                            key: *key,
                            value: *value,
                        });
                        Ok(dest)
                    }
                    ResolvedCall::Builtin { name }
                        if name == "option_or" || name == "result_or" =>
                    {
                        if arguments.len() != 2 {
                            return Err(format!("`{name}` expects two arguments"));
                        }
                        let value_ty = self.strip_views(&self.expr_type(&arguments[0].value)?);
                        let (is_result, failure_ty) = match &value_ty {
                            Type::Option(_) if name == "option_or" => (false, None),
                            Type::Result(_, failure) if name == "result_or" => {
                                (true, Some((**failure).clone()))
                            }
                            _ => {
                                return Err(format!(
                                    "`{name}` received unexpected value type `{value_ty}`"
                                ));
                            }
                        };
                        let inner_ty = self.expr_type(expression)?;
                        if inner_ty == Type::Nothing {
                            return Err(
                                "`option_or`/`result_or` over `nothing` is not supported by the native subset yet"
                                    .to_owned(),
                            );
                        }
                        let value = self.lower_owned_value(&arguments[0].value)?;
                        let default = self.lower_owned_value(&arguments[1].value)?;
                        let result_slot = self.fresh();
                        self.builder.emit(Instruction::Alloca {
                            dest: result_slot,
                            ty: inner_ty.clone(),
                        });
                        let tag = self.fresh();
                        self.builder
                            .emit(Instruction::VariantTag { dest: tag, value });
                        let zero = self.builder.const_int(0, Type::WholeNumber);
                        let condition = self.builder.binary(BinaryOp::Equal, tag, zero);
                        let present_block = self.builder.create_block("fallback_present");
                        let fallback_block = self.builder.create_block("fallback_default");
                        let join = self.builder.create_block("fallback_end");
                        self.builder.terminate(Terminator::Branch {
                            condition,
                            then_block: present_block,
                            else_block: fallback_block,
                        });
                        self.builder.select_block(present_block);
                        let payload = self.fresh();
                        self.builder.emit(Instruction::VariantField {
                            dest: payload,
                            value,
                            tag: 0,
                            index: 0,
                            field_ty: inner_ty.clone(),
                        });
                        self.builder.emit(Instruction::Store {
                            pointer: result_slot,
                            value: payload,
                        });
                        self.emit_cleanup_complete(default, &inner_ty)?;
                        self.builder.terminate(Terminator::Jump(join));
                        self.builder.select_block(fallback_block);
                        self.builder.emit(Instruction::Store {
                            pointer: result_slot,
                            value: default,
                        });
                        if is_result {
                            if let Some(failure_ty) = failure_ty {
                                let failure_value = self.fresh();
                                self.builder.emit(Instruction::VariantField {
                                    dest: failure_value,
                                    value,
                                    tag: 1,
                                    index: 0,
                                    field_ty: failure_ty.clone(),
                                });
                                self.emit_cleanup_complete(failure_value, &failure_ty)?;
                            }
                        }
                        self.builder.terminate(Terminator::Jump(join));
                        self.builder.select_block(join);
                        let dest = self.fresh();
                        self.builder.emit(Instruction::Load {
                            dest,
                            pointer: result_slot,
                        });
                        Ok(dest)
                    }
                    ResolvedCall::Function {
                        canonical,
                        type_arguments,
                    } => {
                        let info = self
                            .interface
                            .functions
                            .values()
                            .find(|f| f.canonical == canonical)
                            .cloned();
                        let substituted_args: Vec<Type> =
                            type_arguments.iter().map(|ty| self.subst_ty(ty)).collect();
                        let callee = if info.as_ref().is_some_and(|info| !info.generics.is_empty())
                        {
                            self.mono
                                .symbol_for(&canonical, &substituted_args)
                                .ok_or_else(|| {
                                    format!(
                                        "internal error: no monomorphized instance for `{canonical}` with arguments {substituted_args:?}"
                                    )
                                })?
                                .to_owned()
                        } else {
                            canonical.clone()
                        };
                        let mut tokens = Vec::new();
                        let mut values = Vec::new();
                        for (index, argument) in arguments.iter().enumerate() {
                            let parameter_ty = info
                                .as_ref()
                                .and_then(|info| info.parameters.get(index))
                                .map(|parameter| self.subst_ty(&parameter.ty));
                            let value = match parameter_ty {
                                Some(Type::Borrowed(_)) => {
                                    self.lower_view_value(&argument.value, false, &mut tokens)?
                                }
                                Some(Type::Changing(_)) => {
                                    self.lower_view_value(&argument.value, true, &mut tokens)?
                                }
                                _ => self.lower_owned_value(&argument.value)?,
                            };
                            values.push(value);
                        }
                        let result_type = self.expr_type(expression)?;
                        let dest = if result_type == Type::Nothing {
                            None
                        } else {
                            Some(self.fresh())
                        };
                        self.builder.emit(Instruction::Call {
                            dest,
                            callee,
                            arguments: values,
                            result: result_type.clone(),
                        });
                        if result_type == Type::Text {
                            if let Some(dest) = dest {
                                self.register_text_temporary(dest);
                            }
                        }
                        for token in tokens.into_iter().rev() {
                            self.builder.emit(Instruction::EndBorrow { borrow: token });
                        }
                        Ok(dest.unwrap_or(ValueId(u32::MAX)))
                    }
                    ResolvedCall::FunctionValue => {
                        let callee_ty = self.strip_views(&self.expr_type(callee)?);
                        let Some(signature) = FunctionSignature::from_function_type(&callee_ty)
                        else {
                            return Err(format!(
                                "callable value invocation requires a function type, found `{callee_ty}`"
                            ));
                        };
                        let result_type = self.expr_type(expression)?;
                        let mut tokens = Vec::new();
                        let mut values = Vec::new();
                        for (index, argument) in arguments.iter().enumerate() {
                            let parameter_ty = signature.parameters.get(index);
                            let value = match parameter_ty {
                                Some(Type::Borrowed(_)) => {
                                    self.lower_view_value(&argument.value, false, &mut tokens)?
                                }
                                Some(Type::Changing(_)) => {
                                    self.lower_view_value(&argument.value, true, &mut tokens)?
                                }
                                _ => self.lower_owned_value(&argument.value)?,
                            };
                            values.push(value);
                        }
                        let unwrapped = self.unwrap_parenthesized(callee);
                        let dest = if result_type == Type::Nothing {
                            None
                        } else {
                            Some(self.fresh())
                        };
                        match &unwrapped.kind {
                            ExpressionKind::Identifier(identifier) => {
                                if let Some((slot, _)) = self.local(&identifier.name) {
                                    if self.closure_slots.contains_key(&slot) {
                                        let loaded = self.fresh();
                                        self.builder.emit(Instruction::ClosureLoad {
                                            dest: loaded,
                                            pointer: slot,
                                        });
                                        self.builder.emit(Instruction::ClosureInvoke {
                                            dest,
                                            closure: loaded,
                                            arguments: values,
                                            result: result_type.clone(),
                                        });
                                        if result_type == Type::Text {
                                            if let Some(dest) = dest {
                                                self.register_text_temporary(dest);
                                            }
                                        }
                                        for token in tokens.into_iter().rev() {
                                            self.builder
                                                .emit(Instruction::EndBorrow { borrow: token });
                                        }
                                        return Ok(dest.unwrap_or(ValueId(u32::MAX)));
                                    }
                                }
                                let callable = self.lower_expression(callee)?;
                                self.builder.emit(Instruction::FunctionValueInvoke {
                                    dest,
                                    callable,
                                    arguments: values,
                                    result: result_type.clone(),
                                });
                                if result_type == Type::Text {
                                    if let Some(dest) = dest {
                                        self.register_text_temporary(dest);
                                    }
                                }
                                for token in tokens.into_iter().rev() {
                                    self.builder.emit(Instruction::EndBorrow { borrow: token });
                                }
                                Ok(dest.unwrap_or(ValueId(u32::MAX)))
                            }
                            ExpressionKind::Closure(closure) => {
                                let (closure_value, _, _) =
                                    self.lower_closure_value(unwrapped, closure)?;
                                self.builder.emit(Instruction::ClosureInvoke {
                                    dest,
                                    closure: closure_value,
                                    arguments: values,
                                    result: result_type.clone(),
                                });
                                if result_type == Type::Text {
                                    if let Some(dest) = dest {
                                        self.register_text_temporary(dest);
                                    }
                                }
                                for token in tokens.into_iter().rev() {
                                    self.builder.emit(Instruction::EndBorrow { borrow: token });
                                }
                                self.builder.emit(Instruction::ClosureDrop {
                                    closure: closure_value,
                                });
                                Ok(dest.unwrap_or(ValueId(u32::MAX)))
                            }
                            ExpressionKind::Field { .. } | ExpressionKind::Index { .. } => {
                                let callable = self.lower_expression(callee)?;
                                self.builder.emit(Instruction::FunctionValueInvoke {
                                    dest,
                                    callable,
                                    arguments: values,
                                    result: result_type.clone(),
                                });
                                if result_type == Type::Text {
                                    if let Some(dest) = dest {
                                        self.register_text_temporary(dest);
                                    }
                                }
                                for token in tokens.into_iter().rev() {
                                    self.builder.emit(Instruction::EndBorrow { borrow: token });
                                }
                                Ok(dest.unwrap_or(ValueId(u32::MAX)))
                            }
                            _ => {
                                let callable = self.lower_expression(callee)?;
                                self.builder.emit(Instruction::FunctionValueInvoke {
                                    dest,
                                    callable,
                                    arguments: values,
                                    result: result_type.clone(),
                                });
                                if result_type == Type::Text {
                                    if let Some(dest) = dest {
                                        self.register_text_temporary(dest);
                                    }
                                }
                                for token in tokens.into_iter().rev() {
                                    self.builder.emit(Instruction::EndBorrow { borrow: token });
                                }
                                self.builder
                                    .emit(Instruction::FunctionValueDrop { value: callable });
                                Ok(dest.unwrap_or(ValueId(u32::MAX)))
                            }
                        }
                    }
                    _ => Err("this call form is not supported by the native subset yet".to_owned()),
                }
            }
            other => Err(format!(
                "expression form {other:?} is not supported by the native subset yet"
            )),
        }
    }
}
