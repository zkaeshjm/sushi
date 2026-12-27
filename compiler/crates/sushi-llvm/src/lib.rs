#![forbid(unsafe_code)]
//! Textual LLVM IR emitter for SIR.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use sushi_hir::Type;
use sushi_ir::{
    BinaryOp, BlockId, DataLayout, EnumLayout, Function, Instruction, Module, Terminator, UnaryOp,
    ValueId, variants_for_type,
};

/// Mangles a Sushi symbol into a safe LLVM identifier.
#[must_use]
pub fn mangle_symbol(name: &str) -> String {
    let mut result = String::new();
    for character in name.chars() {
        if character.is_ascii_alphanumeric() || character == '_' {
            result.push(character);
        } else {
            result.push('_');
        }
    }
    if result.is_empty() || result.as_bytes()[0].is_ascii_digit() {
        result.insert(0, '_');
    }
    result
}

/// Payload fields with zero-sized `nothing` fields removed; such fields occupy
/// no storage and are never materialized as SSA values.
fn payload_fields(fields: &[Type]) -> Vec<Type> {
    fields
        .iter()
        .filter(|ty| !matches!(ty, Type::Nothing))
        .cloned()
        .collect()
}

fn llvm_payload_type(
    fields: &[Type],
    structs: &BTreeMap<String, Vec<Type>>,
    enums: &BTreeMap<String, EnumLayout>,
) -> Result<String, String> {
    let fields = payload_fields(fields);
    if fields.is_empty() {
        return Ok("{}".to_owned());
    }
    let mut parts = Vec::new();
    for field in &fields {
        parts.push(llvm_type_rec(field, structs, enums)?);
    }
    Ok(format!("{{ {} }}", parts.join(", ")))
}

/// Thin wrappers: all layout algorithms live in `sushi_ir::DataLayout` so the
/// emitter, lowering and tests share one canonical source.
fn type_size_align(
    ty: &Type,
    structs: &BTreeMap<String, Vec<Type>>,
    enums: &BTreeMap<String, EnumLayout>,
    depth: u32,
) -> Result<(u64, u64), String> {
    DataLayout::x86_64_sysv().type_size_align(ty, structs, enums, depth)
}

fn struct_layout_size(
    fields: &[Type],
    structs: &BTreeMap<String, Vec<Type>>,
    enums: &BTreeMap<String, EnumLayout>,
    depth: u32,
) -> Result<(u64, u64), String> {
    DataLayout::x86_64_sysv().struct_size_align(fields, structs, enums, depth)
}

fn enum_layout_size(
    variants: &[Vec<Type>],
    structs: &BTreeMap<String, Vec<Type>>,
    enums: &BTreeMap<String, EnumLayout>,
    depth: u32,
) -> Result<(u64, u64), String> {
    DataLayout::x86_64_sysv().enum_storage(variants, structs, enums, depth)
}

fn enum_tag_i64(max_align: u64) -> bool {
    DataLayout::x86_64_sysv().discriminant_wide_for_align(max_align)
}

fn enum_full_size(
    variants: &[Vec<Type>],
    structs: &BTreeMap<String, Vec<Type>>,
    enums: &BTreeMap<String, EnumLayout>,
    depth: u32,
) -> Result<(u64, u64), String> {
    DataLayout::x86_64_sysv().enum_full_size(variants, structs, enums, depth)
}

fn enum_storage_type(max_size: u64, max_align: u64) -> (String, Option<usize>) {
    DataLayout::x86_64_sysv().storage_type(max_size, max_align)
}

fn llvm_enum_type(
    variants: &[Vec<Type>],
    structs: &BTreeMap<String, Vec<Type>>,
    enums: &BTreeMap<String, EnumLayout>,
) -> Result<String, String> {
    let (_, align) = enum_layout_size(variants, structs, enums, 0)?;
    let mut max_size = 0u64;
    for variant in variants {
        let (size, _) = struct_layout_size(&payload_fields(variant), structs, enums, 0)?;
        max_size = max_size.max(size);
    }
    Ok(enum_storage_type(max_size, align).0)
}

fn llvm_type_rec(
    ty: &Type,
    structs: &BTreeMap<String, Vec<Type>>,
    enums: &BTreeMap<String, EnumLayout>,
) -> Result<String, String> {
    Ok(match ty {
        Type::WholeNumber | Type::NaturalNumber => "i64".to_owned(),
        Type::SmallWholeNumber => "i32".to_owned(),
        Type::Byte => "i8".to_owned(),
        Type::Decimal => "double".to_owned(),
        Type::Truth => "i1".to_owned(),
        Type::Text | Type::RawPointer(_) | Type::Boxed(_) => "ptr".to_owned(),
        Type::Nothing => "void".to_owned(),
        Type::Borrowed(inner) | Type::Changing(inner) => llvm_type_rec(inner, structs, enums)?,
        Type::Option(_) | Type::Result(_, _) => {
            let variants = variants_for_type(enums, ty)
                .ok_or_else(|| format!("algebraic type `{ty}` has no layout"))?;
            llvm_enum_type(&variants, structs, enums)?
        }
        Type::Named { name, .. } => {
            if let Some(fields) = structs.get(name) {
                let mut parts = Vec::new();
                for field in fields {
                    parts.push(llvm_type_rec(field, structs, enums)?);
                }
                format!("{{ {} }}", parts.join(", "))
            } else if let Some(variants) = variants_for_type(enums, ty) {
                llvm_enum_type(&variants, structs, enums)?
            } else {
                return Err(format!(
                    "type `{ty}` has no LLVM layout in this native subset"
                ));
            }
        }
        other => {
            return Err(format!(
                "cannot emit LLVM type for `{other}` in this native subset"
            ));
        }
    })
}

fn is_signed(ty: &Type) -> bool {
    matches!(ty, Type::WholeNumber | Type::SmallWholeNumber)
}

fn int_width(ty: &Type) -> Option<u32> {
    match ty {
        Type::WholeNumber | Type::NaturalNumber => Some(64),
        Type::SmallWholeNumber => Some(32),
        Type::Byte => Some(8),
        _ => None,
    }
}

struct Emitter {
    globals: Vec<String>,
    next_string: u32,
    types_stack: Vec<BTreeMap<ValueId, Type>>,
    structs: BTreeMap<String, Vec<Type>>,
    enums: BTreeMap<String, EnumLayout>,
}

impl Emitter {
    fn llvm_type(&self, ty: &Type) -> Result<String, String> {
        llvm_type_rec(ty, &self.structs, &self.enums)
    }

    fn current_types(&self) -> &BTreeMap<ValueId, Type> {
        self.types_stack.last().expect("function types")
    }

    fn value_ty(&self, value: ValueId) -> Result<Type, String> {
        self.current_types()
            .get(&value)
            .cloned()
            .ok_or_else(|| format!("missing type for value %v{}", value.0))
    }

    fn add_string(&mut self, bytes: &[u8]) -> (String, usize) {
        let name = format!("@.str.{}", self.next_string);
        self.next_string += 1;
        let mut literal = String::new();
        for byte in bytes {
            let _ = write!(literal, "\\{:02X}", byte);
        }
        literal.push_str("\\00");
        let length = bytes.len() + 1;
        self.globals.push(format!(
            "{name} = private unnamed_addr constant [{length} x i8] c\"{literal}\""
        ));
        (name, length)
    }
}

/// Emits a complete LLVM IR program. `entry_symbol` is an optional Sushi `main`
/// function mangled name; when present, a native C `main` wrapper is emitted.
pub fn emit_module(module: &Module, entry_symbol: Option<&str>) -> Result<String, String> {
    let mut emitter = Emitter {
        globals: Vec::new(),
        next_string: 0,
        types_stack: Vec::new(),
        structs: module.structs.clone(),
        enums: module.enums.clone(),
    };
    let mut functions = String::new();
    for function in &module.functions {
        emitter.emit_function(function, &mut functions)?;
    }
    let mut out = String::from("; Generated by Sushi (SIR -> LLVM IR)\n\n");
    // Pin the target so the layout consumed by DataLayout and the LLVM backend
    // agree. Only x86-64 System V is supported; `SUSHI_TARGET` in the driver
    // rejects everything else.
    out.push_str("target datalayout = \"e-m:e-p270:32:32-p271:32:32-p272:64:64-i64:64:64-i128:128:128-f80:128:128-n8:16:32:64-S128\"\n");
    out.push_str("target triple = \"x86_64-pc-linux-gnu\"\n\n");
    for global in &emitter.globals {
        out.push_str(global);
        out.push('\n');
    }
    if !emitter.globals.is_empty() {
        out.push('\n');
    }
    out.push_str(&functions);
    out.push_str(RUNTIME_DECLARATIONS);
    if let Some(entry) = entry_symbol {
        let symbol = mangle_symbol(entry);
        let entry_function = module
            .functions
            .iter()
            .find(|function| mangle_symbol(&function.name) == symbol)
            .ok_or_else(|| format!("entry function `{entry}` not found"))?;
        if entry_function.result != Type::Nothing {
            return Err("native `main` must return nothing".to_owned());
        }
        let _ = writeln!(
            out,
            "define i32 @main() {{\nentry:\n  call void @{symbol}()\n  ret i32 0\n}}"
        );
    }
    Ok(out)
}

const RUNTIME_DECLARATIONS: &str = r#"
declare void @sushi_show_whole(i64)
declare void @sushi_show_natural(i64)
declare void @sushi_show_small(i32)
declare void @sushi_show_byte(i8)
declare void @sushi_show_truth(i8)
declare void @sushi_show_decimal(double)
declare void @sushi_show_text(ptr)
declare ptr @sushi_join_text(ptr, ptr)
declare ptr @sushi_whole_to_text(i64)
declare ptr @sushi_natural_to_text(i64)
declare ptr @sushi_small_to_text(i32)
declare ptr @sushi_byte_to_text(i8)
declare ptr @sushi_decimal_to_text(double)
declare ptr @sushi_truth_to_text(i8)
declare i8 @sushi_text_equal(ptr, ptr)
declare i32 @sushi_text_compare(ptr, ptr)
declare ptr @sushi_alloc_box(i64, i64)
declare void @sushi_free_box(ptr)
declare void @abort()
"#;

impl Emitter {
    fn collect_value_types(&self, function: &Function) -> Result<BTreeMap<ValueId, Type>, String> {
        let mut types: BTreeMap<ValueId, Type> = function
            .parameters
            .iter()
            .map(|(value, ty)| (*value, ty.clone()))
            .collect();
        for block_index in sushi_ir::block_order(function) {
            let block = &function.blocks[block_index];
            for instruction in &block.instructions {
                match instruction {
                    Instruction::ConstInt { dest, ty, .. } => {
                        types.insert(*dest, ty.clone());
                    }
                    Instruction::ConstTruth { dest, .. } => {
                        types.insert(*dest, Type::Truth);
                    }
                    Instruction::ConstText { dest, .. } => {
                        types.insert(*dest, Type::Text);
                    }
                    Instruction::ConstDecimal { dest, .. } => {
                        types.insert(*dest, Type::Decimal);
                    }
                    Instruction::Copy { dest, source } => {
                        if let Some(ty) = types.get(source).cloned() {
                            types.insert(*dest, ty);
                        }
                    }
                    Instruction::Unary { dest, operand, .. } => {
                        if let Some(ty) = types.get(operand).cloned() {
                            types.insert(*dest, ty);
                        }
                    }
                    Instruction::Binary { .. } => {}
                    Instruction::Call {
                        dest: Some(dest),
                        result,
                        ..
                    } => {
                        types.insert(*dest, result.clone());
                    }
                    Instruction::Call { dest: None, .. } => {}
                    Instruction::Load { dest, pointer } => match types.get(pointer) {
                        Some(Type::RawPointer(inner)) | Some(Type::Boxed(inner)) => {
                            types.insert(*dest, (**inner).clone());
                        }
                        _ => {}
                    },
                    Instruction::Alloca { dest, ty } => {
                        types.insert(*dest, Type::RawPointer(Box::new(ty.clone())));
                    }
                    Instruction::MoveOut { dest, pointer } => {
                        if let Some(Type::RawPointer(inner)) = types.get(pointer) {
                            types.insert(*dest, (**inner).clone());
                        }
                    }
                    Instruction::Borrow { dest, pointer, .. } => {
                        if let Some(ty) = types.get(pointer).cloned() {
                            types.insert(*dest, ty);
                        }
                    }
                    Instruction::Convert { dest, target, .. } => {
                        types.insert(*dest, target.clone());
                    }
                    Instruction::FieldPtr { dest, field_ty, .. } => {
                        types.insert(*dest, Type::RawPointer(Box::new(field_ty.clone())));
                    }
                    Instruction::MakeVariant { dest, ty, .. } => {
                        types.insert(*dest, ty.clone());
                    }
                    Instruction::VariantTag { dest, .. } => {
                        types.insert(*dest, Type::WholeNumber);
                    }
                    Instruction::VariantField { dest, field_ty, .. } => {
                        types.insert(*dest, field_ty.clone());
                    }
                    Instruction::AllocBox { dest, ty, .. } => {
                        types.insert(*dest, Type::Boxed(Box::new(ty.clone())));
                    }
                    _ => {}
                }
            }
        }
        Ok(types)
    }

    fn temp_slot_sizes(&self, function: &Function) -> Result<BTreeMap<ValueId, u64>, String> {
        let types = self.collect_value_types(function)?;
        let mut sizes = BTreeMap::new();
        for block in &function.blocks {
            for instruction in &block.instructions {
                match instruction {
                    Instruction::MakeVariant { dest, ty, .. } => {
                        let variants = variants_for_type(&self.enums, ty)
                            .ok_or_else(|| format!("no variant layout for `{ty}`"))?;
                        let (size, _) = enum_full_size(&variants, &self.structs, &self.enums, 0)?;
                        sizes.insert(*dest, size.max(1));
                    }
                    Instruction::VariantField { dest, value, .. } => {
                        if let Some(ty) = types.get(value).cloned() {
                            let variants = variants_for_type(&self.enums, &ty)
                                .ok_or_else(|| format!("no variant layout for `{ty}`"))?;
                            let (size, _) =
                                enum_full_size(&variants, &self.structs, &self.enums, 0)?;
                            sizes.insert(*dest, size.max(1));
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(sizes)
    }

    fn emit_function(&mut self, function: &Function, out: &mut String) -> Result<(), String> {
        let mut value_types = BTreeMap::new();
        for (value, ty) in &function.parameters {
            value_types.insert(*value, ty.clone());
        }
        self.types_stack.push(value_types);
        let return_ty = self.llvm_type(&function.result)?;
        let mut parameters = String::new();
        for (index, (value, ty)) in function.parameters.iter().enumerate() {
            if index > 0 {
                parameters.push_str(", ");
            }
            let _ = write!(parameters, "{} %v{}", self.llvm_type(ty)?, value.0);
        }
        let _ = writeln!(
            out,
            "define {return_ty} @{}({parameters}) {{",
            mangle_symbol(&function.name)
        );
        for block_index in sushi_ir::block_order(function) {
            let block = &function.blocks[block_index];
            let _ = writeln!(out, "bb{}:", block.id.0);
            if block.id == function.entry {
                // LLVM `alloca` in a non-entry block is a dynamic stack
                // allocation executed every time that block runs. Hoisting
                // every local slot to the entry block keeps stack usage
                // constant for locals declared inside loops and branches.
                for candidate in &function.blocks {
                    for instruction in &candidate.instructions {
                        if matches!(instruction, Instruction::Alloca { .. }) {
                            self.emit_instruction(instruction, out)?;
                        }
                    }
                }
                // Variant construction/extraction uses one typed scratch slot
                // per instruction; allocating them up front keeps loop bodies
                // stack-stable.
                for (dest, size) in self.temp_slot_sizes(function)? {
                    let _ = writeln!(out, "  %v{}_slot = alloca [{} x i8], align 8", dest.0, size);
                }
            }
            for instruction in &block.instructions {
                if matches!(instruction, Instruction::Alloca { .. }) {
                    continue;
                }
                self.emit_instruction(instruction, out)?;
            }
            self.emit_terminator(&block.terminator, &function.result, out)?;
        }
        out.push_str("}\n\n");
        self.types_stack.pop();
        Ok(())
    }

    fn record(&mut self, dest: ValueId, ty: Type) {
        self.types_stack
            .last_mut()
            .expect("function types")
            .insert(dest, ty);
    }

    fn emit_instruction(
        &mut self,
        instruction: &Instruction,
        out: &mut String,
    ) -> Result<(), String> {
        match instruction {
            Instruction::ConstInt { dest, value, ty } => {
                let llvm_ty = self.llvm_type(ty)?;
                let immediate = match ty {
                    Type::WholeNumber | Type::NaturalNumber => *value,
                    Type::SmallWholeNumber => i64::from(*value as i32),
                    Type::Byte => i64::from(*value as u8 as i8),
                    _ => return Err(format!("ConstInt with non-integer type {ty}")),
                };
                let _ = writeln!(out, "  %v{} = add {llvm_ty} 0, {immediate}", dest.0);
                self.record(*dest, ty.clone());
            }
            Instruction::ConstDecimal { dest, bits } => {
                let value = f64::from_bits(*bits);
                let _ = writeln!(out, "  %v{} = fadd double 0.0, {:?}", dest.0, value);
                self.record(*dest, Type::Decimal);
            }
            Instruction::ConstTruth { dest, value } => {
                let _ = writeln!(
                    out,
                    "  %v{} = xor i1 false, {}",
                    dest.0,
                    if *value { "true" } else { "false" }
                );
                self.record(*dest, Type::Truth);
            }
            Instruction::ConstText { dest, value } => {
                let (global, length) = self.add_string(value.as_bytes());
                let _ = writeln!(
                    out,
                    "  %v{} = getelementptr inbounds [{length} x i8], ptr {global}, i64 0, i64 0",
                    dest.0
                );
                self.record(*dest, Type::Text);
            }
            Instruction::Copy { dest, source } => {
                let ty = self.value_ty(*source)?;
                let llvm_ty = self.llvm_type(&ty)?;
                let _ = writeln!(out, "  %v{} = freeze {llvm_ty} %v{}", dest.0, source.0);
                self.record(*dest, ty);
            }
            Instruction::Alloca { dest, ty } => {
                let llvm_ty = self.llvm_type(ty)?;
                let _ = writeln!(out, "  %v{} = alloca {llvm_ty}", dest.0);
                self.record(*dest, Type::RawPointer(Box::new(ty.clone())));
            }
            Instruction::Load { dest, pointer } => {
                let pointer_ty = self.value_ty(*pointer)?;
                let inner = match &pointer_ty {
                    Type::RawPointer(inner) | Type::Boxed(inner) => (**inner).clone(),
                    _ => {
                        return Err(format!("load from non-pointer value %v{}", pointer.0));
                    }
                };
                let llvm_ty = self.llvm_type(&inner)?;
                let _ = writeln!(out, "  %v{} = load {llvm_ty}, ptr %v{}", dest.0, pointer.0);
                self.record(*dest, inner);
            }
            Instruction::Store { pointer, value } => {
                let value_ty = self.value_ty(*value)?;
                let llvm_ty = self.llvm_type(&value_ty)?;
                let _ = writeln!(out, "  store {llvm_ty} %v{}, ptr %v{}", value.0, pointer.0);
            }
            Instruction::Unary { dest, op, operand } => {
                let ty = self.value_ty(*operand)?;
                let llvm_ty = self.llvm_type(&ty)?;
                match op {
                    UnaryOp::Not => {
                        let _ = writeln!(out, "  %v{} = xor i1 %v{}, true", dest.0, operand.0);
                        self.record(*dest, Type::Truth);
                    }
                    UnaryOp::Negate if ty == Type::Decimal => {
                        let _ = writeln!(out, "  %v{} = fneg double %v{}", dest.0, operand.0);
                        self.record(*dest, Type::Decimal);
                    }
                    UnaryOp::Negate => {
                        let _ = writeln!(out, "  %v{} = sub {llvm_ty} 0, %v{}", dest.0, operand.0);
                        self.record(*dest, ty);
                    }
                    UnaryOp::BitwiseNot => {
                        let _ = writeln!(out, "  %v{} = xor {llvm_ty} %v{}, -1", dest.0, operand.0);
                        self.record(*dest, ty);
                    }
                }
            }
            Instruction::Binary {
                dest,
                op,
                left,
                right,
            } => {
                let left_ty = self.value_ty(*left)?;
                let right_ty = self.value_ty(*right)?;
                let llvm_ty = self.llvm_type(&left_ty)?;
                let result_ty = op
                    .result_type(&left_ty, &right_ty)
                    .ok_or_else(|| format!("invalid binary operand types for {op:?}"))?;
                if left_ty == Type::Text
                    && matches!(
                        op,
                        BinaryOp::Equal
                            | BinaryOp::NotEqual
                            | BinaryOp::LessThan
                            | BinaryOp::GreaterThan
                            | BinaryOp::AtMost
                            | BinaryOp::AtLeast
                    )
                {
                    match op {
                        BinaryOp::Equal | BinaryOp::NotEqual => {
                            let called = format!("%v{}_textcmp", dest.0);
                            let _ = writeln!(
                                out,
                                "  {called} = call i8 @sushi_text_equal(ptr %v{}, ptr %v{})",
                                left.0, right.0
                            );
                            let predicate = if *op == BinaryOp::Equal { "ne" } else { "eq" };
                            let _ =
                                writeln!(out, "  %v{} = icmp {predicate} i8 {called}, 0", dest.0);
                        }
                        _ => {
                            let called = format!("%v{}_textcmp", dest.0);
                            let _ = writeln!(
                                out,
                                "  {called} = call i32 @sushi_text_compare(ptr %v{}, ptr %v{})",
                                left.0, right.0
                            );
                            let predicate = match op {
                                BinaryOp::LessThan => "slt",
                                BinaryOp::GreaterThan => "sgt",
                                BinaryOp::AtMost => "sle",
                                BinaryOp::AtLeast => "sge",
                                _ => unreachable!(),
                            };
                            let _ =
                                writeln!(out, "  %v{} = icmp {predicate} i32 {called}, 0", dest.0);
                        }
                    }
                    self.record(*dest, Type::Truth);
                    return Ok(());
                }
                if matches!(op, BinaryOp::ShiftLeft | BinaryOp::ShiftRight) {
                    let width = int_width(&left_ty).unwrap_or(64);
                    let right_llvm = self.llvm_type(&right_ty)?;
                    let amt64 = format!("%v{}_amt64", dest.0);
                    if int_width(&right_ty).unwrap_or(64) < 64 {
                        let op_name = if is_signed(&right_ty) { "sext" } else { "zext" };
                        let _ = writeln!(
                            out,
                            "  {amt64} = {op_name} {right_llvm} %v{} to i64",
                            right.0
                        );
                    } else {
                        let _ = writeln!(out, "  {amt64} = freeze i64 %v{}", right.0);
                    }
                    let oob = format!("%v{}_oob", dest.0);
                    let _ = writeln!(out, "  {oob} = icmp uge i64 {amt64}, {width}");
                    let amt = format!("%v{}_amt", dest.0);
                    if width == 64 {
                        let _ = writeln!(out, "  {amt} = add i64 0, {amt64}");
                    } else {
                        let _ = writeln!(out, "  {amt} = trunc i64 {amt64} to {llvm_ty}");
                    }
                    let shifted = format!("%v{}_shifted", dest.0);
                    let shift_op = match op {
                        BinaryOp::ShiftLeft => "shl",
                        BinaryOp::ShiftRight if is_signed(&left_ty) => "ashr",
                        BinaryOp::ShiftRight => "lshr",
                        _ => unreachable!(),
                    };
                    let _ = writeln!(
                        out,
                        "  {shifted} = {shift_op} {llvm_ty} %v{}, {amt}",
                        left.0
                    );
                    if matches!(op, BinaryOp::ShiftRight) && is_signed(&left_ty) {
                        let fill = format!("%v{}_fill", dest.0);
                        let _ =
                            writeln!(out, "  {fill} = ashr {llvm_ty} %v{}, {}", left.0, width - 1);
                        let _ = writeln!(
                            out,
                            "  %v{} = select i1 {oob}, {llvm_ty} {fill}, {llvm_ty} {shifted}",
                            dest.0
                        );
                    } else {
                        let _ = writeln!(
                            out,
                            "  %v{} = select i1 {oob}, {llvm_ty} zeroinitializer, {llvm_ty} {shifted}",
                            dest.0
                        );
                    }
                    self.record(*dest, result_ty);
                    return Ok(());
                }
                let result = self.emit_binary(*op, &left_ty, *left, *right, &llvm_ty)?;
                match result {
                    BinaryResult::Value(line) | BinaryResult::Call(line) => {
                        let _ = writeln!(out, "  %v{} = {line}", dest.0);
                        self.record(*dest, result_ty);
                    }
                }
            }
            Instruction::Convert {
                dest,
                value,
                target,
            } => {
                let source = self.value_ty(*value)?;
                let source_llvm = self.llvm_type(&source)?;
                let target_ty = self.llvm_type(target)?;
                match target {
                    Type::Text => {
                        let runtime = match source {
                            Type::WholeNumber => "sushi_whole_to_text",
                            Type::NaturalNumber => "sushi_natural_to_text",
                            Type::SmallWholeNumber => "sushi_small_to_text",
                            Type::Byte => "sushi_byte_to_text",
                            Type::Decimal => "sushi_decimal_to_text",
                            Type::Truth => "sushi_truth_to_text",
                            _ => return Err(format!("cannot convert {source} to text")),
                        };
                        if source == Type::Truth {
                            let _ =
                                writeln!(out, "  %v{}_byte = zext i1 %v{} to i8", dest.0, value.0);
                            let _ = writeln!(
                                out,
                                "  %v{} = call ptr @{runtime}(i8 %v{}_byte)",
                                dest.0, dest.0
                            );
                        } else {
                            let _ = writeln!(
                                out,
                                "  %v{} = call ptr @{runtime}({source_llvm} %v{})",
                                dest.0, value.0
                            );
                        }
                    }
                    _ => {
                        if source == *target {
                            let _ =
                                writeln!(out, "  %v{} = freeze {target_ty} %v{}", dest.0, value.0);
                        } else if source == Type::Truth {
                            if target.is_integer() {
                                let _ = writeln!(
                                    out,
                                    "  %v{} = zext i1 %v{} to {target_ty}",
                                    dest.0, value.0
                                );
                            } else {
                                return Err(format!("unsupported conversion {source} -> {target}"));
                            }
                        } else if source == Type::Decimal && target.is_integer() {
                            let op = if is_signed(target) {
                                "fptosi"
                            } else {
                                "fptoui"
                            };
                            let _ = writeln!(
                                out,
                                "  %v{} = {op} double %v{} to {target_ty}",
                                dest.0, value.0
                            );
                        } else if source.is_integer() && *target == Type::Decimal {
                            let op = if is_signed(&source) {
                                "sitofp"
                            } else {
                                "uitofp"
                            };
                            let _ = writeln!(
                                out,
                                "  %v{} = {op} {source_llvm} %v{} to double",
                                dest.0, value.0
                            );
                        } else if source.is_integer() && target.is_integer() {
                            let from_w = int_width(&source).unwrap_or(64);
                            let to_w = int_width(target).unwrap_or(64);
                            if from_w == to_w {
                                let _ = writeln!(
                                    out,
                                    "  %v{} = freeze {target_ty} %v{}",
                                    dest.0, value.0
                                );
                            } else if from_w < to_w {
                                let op = if is_signed(&source) { "sext" } else { "zext" };
                                let _ = writeln!(
                                    out,
                                    "  %v{} = {op} {source_llvm} %v{} to {target_ty}",
                                    dest.0, value.0
                                );
                            } else {
                                let _ = writeln!(
                                    out,
                                    "  %v{} = trunc {source_llvm} %v{} to {target_ty}",
                                    dest.0, value.0
                                );
                            }
                        } else {
                            return Err(format!("unsupported conversion {source} -> {target}"));
                        }
                    }
                }
                self.record(*dest, target.clone());
            }
            Instruction::Call {
                dest,
                callee,
                arguments,
                result,
            } => {
                let symbol = if callee.starts_with("sushi_") {
                    callee.clone()
                } else {
                    mangle_symbol(callee)
                };
                let mut args = Vec::new();
                for argument in arguments {
                    let ty = self.value_ty(*argument)?;
                    let llvm_ty = self.llvm_type(&ty)?;
                    args.push(format!("{llvm_ty} %v{}", argument.0));
                }
                let return_ty = self.llvm_type(result)?;
                let call = format!("call {return_ty} @{symbol}({})", args.join(", "));
                if let Some(dest) = dest {
                    let _ = writeln!(out, "  %v{} = {call}", dest.0);
                    self.record(*dest, result.clone());
                } else {
                    let _ = writeln!(out, "  {call}");
                }
            }
            Instruction::MoveOut { dest, pointer } => {
                let pointer_ty = self.value_ty(*pointer)?;
                let Type::RawPointer(inner) = pointer_ty else {
                    return Err("move-out from non-pointer value".to_owned());
                };
                let llvm_ty = self.llvm_type(&inner)?;
                let _ = writeln!(out, "  %v{} = load {llvm_ty}, ptr %v{}", dest.0, pointer.0);
                self.record(*dest, *inner);
            }
            Instruction::Reinitialize { pointer, value } => {
                let value_ty = self.value_ty(*value)?;
                let llvm_ty = self.llvm_type(&value_ty)?;
                let _ = writeln!(out, "  store {llvm_ty} %v{}, ptr %v{}", value.0, pointer.0);
            }
            Instruction::Borrow { dest, pointer, .. } => {
                let pointer_ty = self.value_ty(*pointer)?;
                let _ = writeln!(out, "  %v{} = freeze ptr %v{}", dest.0, pointer.0);
                self.record(*dest, pointer_ty);
            }
            Instruction::EndBorrow { .. } | Instruction::DropPlace { .. } => {}
            Instruction::MakeVariant {
                dest,
                ty,
                tag,
                fields,
            } => {
                let variants = variants_for_type(&self.enums, ty)
                    .ok_or_else(|| format!("no variant layout for `{ty}`"))?;
                let payload_types = variants
                    .get(*tag as usize)
                    .ok_or_else(|| format!("invalid variant tag {tag} for `{ty}`"))?;
                let (max_size, max_align) =
                    enum_layout_size(&variants, &self.structs, &self.enums, 0)?;
                let tag_i64 = enum_tag_i64(max_align);
                let (enum_ty, storage_field) = enum_storage_type(max_size, max_align);
                let payload_ty = llvm_payload_type(payload_types, &self.structs, &self.enums)?;
                let slot = format!("%v{}_slot", dest.0);
                let tag_ptr = format!("%v{}_tagptr", dest.0);
                let _ = writeln!(
                    out,
                    "  {tag_ptr} = getelementptr inbounds {enum_ty}, ptr {slot}, i32 0, i32 0"
                );
                if tag_i64 {
                    let _ = writeln!(out, "  store i64 {tag}, ptr {tag_ptr}");
                } else {
                    let _ = writeln!(out, "  store i32 {tag}, ptr {tag_ptr}");
                }
                if let Some(storage_field) = storage_field {
                    let storage_ptr = format!("%v{}_storage", dest.0);
                    let _ = writeln!(
                        out,
                        "  {storage_ptr} = getelementptr inbounds {enum_ty}, ptr {slot}, i32 0, i32 {storage_field}"
                    );
                    let payload_ptr = format!("%v{}_payloadptr", dest.0);
                    let _ = writeln!(
                        out,
                        "  {payload_ptr} = bitcast ptr {storage_ptr} to {payload_ty}*"
                    );
                    let fields_ty: Vec<Type> = payload_fields(payload_types);
                    if !fields.is_empty() {
                        let mut payload = format!("%v{}_p0", dest.0);
                        let first_ty = self.llvm_type(&fields_ty[0])?;
                        let _ = writeln!(
                            out,
                            "  {payload} = insertvalue {payload_ty} zeroinitializer, {first_ty} %v{}, 0",
                            fields[0].0
                        );
                        for (index, (field, field_ty)) in
                            fields.iter().zip(fields_ty.iter()).enumerate().skip(1)
                        {
                            let field_llvm = self.llvm_type(field_ty)?;
                            let next = format!("%v{}_p{index}", dest.0);
                            let _ = writeln!(
                                out,
                                "  {next} = insertvalue {payload_ty} {payload}, {field_llvm} %v{}, {index}",
                                field.0
                            );
                            payload = next;
                        }
                        let _ = writeln!(out, "  store {payload_ty} {payload}, ptr {payload_ptr}");
                    }
                    let loaded = format!("%v{}_loaded", dest.0);
                    let _ = writeln!(out, "  {loaded} = load {enum_ty}, ptr {slot}");
                    let _ = writeln!(out, "  %v{} = freeze {enum_ty} {loaded}", dest.0);
                } else {
                    let loaded = format!("%v{}_loaded", dest.0);
                    let _ = writeln!(out, "  {loaded} = load {enum_ty}, ptr {slot}");
                    let _ = writeln!(out, "  %v{} = freeze {enum_ty} {loaded}", dest.0);
                }
                self.record(*dest, ty.clone());
            }
            Instruction::VariantTag { dest, value } => {
                let value_ty = self.value_ty(*value)?;
                let variants = variants_for_type(&self.enums, &value_ty)
                    .ok_or_else(|| format!("no variant layout for `{value_ty}`"))?;
                let (_, max_align) = enum_layout_size(&variants, &self.structs, &self.enums, 0)?;
                let tag_i64 = enum_tag_i64(max_align);
                let enum_ty = self.llvm_type(&value_ty)?;
                let raw = format!("%v{}_tag", dest.0);
                let _ = writeln!(out, "  {raw} = extractvalue {enum_ty} %v{}, 0", value.0);
                if tag_i64 {
                    let _ = writeln!(out, "  %v{} = freeze i64 {raw}", dest.0);
                } else {
                    let _ = writeln!(out, "  %v{} = zext i32 {raw} to i64", dest.0);
                }
                self.record(*dest, Type::WholeNumber);
            }
            Instruction::VariantField {
                dest,
                value,
                tag,
                index,
                field_ty,
            } => {
                if *field_ty == Type::Nothing {
                    return Err(
                        "payload extraction of a zero-sized `nothing` field is not supported"
                            .to_owned(),
                    );
                }
                let value_ty = self.value_ty(*value)?;
                let variants = variants_for_type(&self.enums, &value_ty)
                    .ok_or_else(|| format!("no variant layout for `{value_ty}`"))?;
                let payload_types = variants
                    .get(*tag as usize)
                    .ok_or_else(|| format!("invalid variant tag {tag} for `{value_ty}`"))?;
                let (max_size, max_align) =
                    enum_layout_size(&variants, &self.structs, &self.enums, 0)?;
                let (enum_ty, storage_field) = enum_storage_type(max_size, max_align);
                let Some(storage_field) = storage_field else {
                    return Err("payload extraction from a zero-sized variant".to_owned());
                };
                let filtered: Vec<Type> = payload_fields(payload_types);
                let field_index = filtered
                    .iter()
                    .enumerate()
                    .find_map(|(filtered_index, ty)| {
                        if *ty == *field_ty {
                            // Match by position relative to the original index:
                            // count non-nothing fields before `index`.
                            let original = payload_types
                                .iter()
                                .take(*index as usize)
                                .filter(|ty| !matches!(ty, Type::Nothing))
                                .count();
                            (original == filtered_index).then_some(filtered_index)
                        } else {
                            None
                        }
                    });
                let field_index = field_index.unwrap_or_else(|| {
                    // Fall back to positional count (lowering sends filtered indices).
                    payload_types
                        .iter()
                        .take(*index as usize)
                        .filter(|ty| !matches!(ty, Type::Nothing))
                        .count()
                });
                let payload_ty = llvm_payload_type(payload_types, &self.structs, &self.enums)?;
                let slot = format!("%v{}_slot", dest.0);
                let _ = writeln!(out, "  store {enum_ty} %v{}, ptr {slot}", value.0);
                let storage_ptr = format!("%v{}_storage", dest.0);
                let _ = writeln!(
                    out,
                    "  {storage_ptr} = getelementptr inbounds {enum_ty}, ptr {slot}, i32 0, i32 {storage_field}"
                );
                let payload_ptr = format!("%v{}_payloadptr", dest.0);
                let _ = writeln!(
                    out,
                    "  {payload_ptr} = bitcast ptr {storage_ptr} to {payload_ty}*"
                );
                let field_ptr = format!("%v{}_fieldptr", dest.0);
                let _ = writeln!(
                    out,
                    "  {field_ptr} = getelementptr inbounds {payload_ty}, ptr {payload_ptr}, i32 0, i32 {field_index}"
                );
                let field_llvm = self.llvm_type(field_ty)?;
                let _ = writeln!(out, "  %v{} = load {field_llvm}, ptr {field_ptr}", dest.0);
                self.record(*dest, field_ty.clone());
            }
            Instruction::AllocBox { dest, ty, value } => {
                let (size, align) = type_size_align(ty, &self.structs, &self.enums, 0)?;
                let inner_llvm = self.llvm_type(ty)?;
                let size_const = size.max(1) as i64;
                let align_const = align.max(1) as i64;
                let ptr = format!("%v{}_alloc", dest.0);
                let _ = writeln!(
                    out,
                    "  {ptr} = call ptr @sushi_alloc_box(i64 {size_const}, i64 {align_const})"
                );
                let _ = writeln!(out, "  store {inner_llvm} %v{}, ptr {ptr}", value.0);
                let _ = writeln!(out, "  %v{} = freeze ptr {ptr}", dest.0);
                self.record(*dest, Type::Boxed(Box::new(ty.clone())));
            }
            Instruction::FreeBox { value } => {
                let _ = writeln!(out, "  call void @sushi_free_box(ptr %v{})", value.0);
            }
            Instruction::FieldPtr {
                dest,
                base,
                index,
                field_ty,
            } => {
                let base_ty = self.value_ty(*base)?;
                let Type::RawPointer(inner) = base_ty else {
                    return Err("field pointer base is not a pointer".to_owned());
                };
                let struct_ty = self.llvm_type(&inner)?;
                let _ = writeln!(
                    out,
                    "  %v{} = getelementptr inbounds {struct_ty}, ptr %v{}, i32 0, i32 {}",
                    dest.0, base.0, index
                );
                self.record(*dest, Type::RawPointer(Box::new(field_ty.clone())));
            }
            Instruction::Drop { .. } => {}
        }
        Ok(())
    }

    fn emit_binary(
        &self,
        op: BinaryOp,
        left_ty: &Type,
        left: ValueId,
        right: ValueId,
        llvm_ty: &str,
    ) -> Result<BinaryResult, String> {
        let signed = is_signed(left_ty);
        let line = match op {
            BinaryOp::And => format!("and i1 %v{}, %v{}", left.0, right.0),
            BinaryOp::Or => format!("or i1 %v{}, %v{}", left.0, right.0),
            BinaryOp::JoinText => {
                return Ok(BinaryResult::Call(format!(
                    "call ptr @sushi_join_text(ptr %v{}, ptr %v{})",
                    left.0, right.0
                )));
            }
            BinaryOp::Equal
            | BinaryOp::NotEqual
            | BinaryOp::LessThan
            | BinaryOp::GreaterThan
            | BinaryOp::AtMost
            | BinaryOp::AtLeast => {
                if *left_ty == Type::Decimal {
                    let predicate = match op {
                        BinaryOp::Equal => "oeq",
                        BinaryOp::NotEqual => "une",
                        BinaryOp::LessThan => "olt",
                        BinaryOp::GreaterThan => "ogt",
                        BinaryOp::AtMost => "ole",
                        BinaryOp::AtLeast => "oge",
                        _ => unreachable!(),
                    };
                    format!("fcmp {predicate} double %v{}, %v{}", left.0, right.0)
                } else {
                    let predicate = match op {
                        BinaryOp::Equal => "eq",
                        BinaryOp::NotEqual => "ne",
                        BinaryOp::LessThan if signed => "slt",
                        BinaryOp::LessThan => "ult",
                        BinaryOp::GreaterThan if signed => "sgt",
                        BinaryOp::GreaterThan => "ugt",
                        BinaryOp::AtMost if signed => "sle",
                        BinaryOp::AtMost => "ule",
                        BinaryOp::AtLeast if signed => "sge",
                        BinaryOp::AtLeast => "uge",
                        _ => unreachable!(),
                    };
                    format!("icmp {predicate} {llvm_ty} %v{}, %v{}", left.0, right.0)
                }
            }
            BinaryOp::Add if *left_ty == Type::Decimal => {
                format!("fadd double %v{}, %v{}", left.0, right.0)
            }
            BinaryOp::Subtract if *left_ty == Type::Decimal => {
                format!("fsub double %v{}, %v{}", left.0, right.0)
            }
            BinaryOp::Multiply if *left_ty == Type::Decimal => {
                format!("fmul double %v{}, %v{}", left.0, right.0)
            }
            BinaryOp::Divide if *left_ty == Type::Decimal => {
                format!("fdiv double %v{}, %v{}", left.0, right.0)
            }
            BinaryOp::Add => format!("add {llvm_ty} %v{}, %v{}", left.0, right.0),
            BinaryOp::Subtract => format!("sub {llvm_ty} %v{}, %v{}", left.0, right.0),
            BinaryOp::Multiply => format!("mul {llvm_ty} %v{}, %v{}", left.0, right.0),
            BinaryOp::Divide => {
                let op = if signed { "sdiv" } else { "udiv" };
                format!("{op} {llvm_ty} %v{}, %v{}", left.0, right.0)
            }
            BinaryOp::Remainder => {
                let op = if signed { "srem" } else { "urem" };
                format!("{op} {llvm_ty} %v{}, %v{}", left.0, right.0)
            }
            BinaryOp::BitAnd => format!("and {llvm_ty} %v{}, %v{}", left.0, right.0),
            BinaryOp::BitOr => format!("or {llvm_ty} %v{}, %v{}", left.0, right.0),
            BinaryOp::BitXor => format!("xor {llvm_ty} %v{}, %v{}", left.0, right.0),
            BinaryOp::ShiftLeft => format!("shl {llvm_ty} %v{}, %v{}", left.0, right.0),
            BinaryOp::ShiftRight => {
                let op = if signed { "ashr" } else { "lshr" };
                format!("{op} {llvm_ty} %v{}, %v{}", left.0, right.0)
            }
        };
        Ok(BinaryResult::Value(line))
    }

    fn emit_terminator(
        &self,
        terminator: &Terminator,
        result: &Type,
        out: &mut String,
    ) -> Result<(), String> {
        match terminator {
            Terminator::Return(value) => match value {
                Some(value) => {
                    let ty = self.value_ty(*value)?;
                    let _ = writeln!(out, "  ret {} %v{}", self.llvm_type(&ty)?, value.0);
                }
                None => out.push_str("  ret void\n"),
            },
            Terminator::Jump(target) => {
                let _ = writeln!(out, "  br label %bb{}", target.0);
            }
            Terminator::Branch {
                condition,
                then_block,
                else_block,
            } => {
                let _ = writeln!(
                    out,
                    "  br i1 %v{}, label %bb{}, label %bb{}",
                    condition.0, then_block.0, else_block.0
                );
            }
            Terminator::Trap { .. } => {
                out.push_str("  call void @abort()\n  unreachable\n");
            }
        }
        let _ = result;
        let _ = BlockId(0);
        Ok(())
    }
}

enum BinaryResult {
    Value(String),
    Call(String),
}
