//! Canonical, target-aware data layout for Sushi types.
//!
//! This module is the single source of truth for type sizes, alignments,
//! structure field offsets, shared-payload enum layouts and zero-sized types.
//! The LLVM emitter, the box allocator sizing, and layout tests all consume
//! this module; no other compiler stage recomputes these properties.

use std::collections::BTreeMap;

use sushi_hir::Type;

use crate::{EnumLayout, variants_for_type};

/// A primitive size/alignment pair in bytes.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct PrimLayout {
    /// Size in bytes.
    pub size: u64,
    /// Alignment in bytes.
    pub align: u64,
}

/// Canonical target-aware data layout.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DataLayout {
    /// Canonical target name (for diagnostics).
    pub target: String,
    /// Pointer size and alignment.
    pub pointer: PrimLayout,
    /// 64-bit integers (`whole number`, `natural number`).
    pub integer64: PrimLayout,
    /// 32-bit integers (`small whole number`).
    pub integer32: PrimLayout,
    /// 8-bit integers (`byte`).
    pub integer8: PrimLayout,
    /// IEEE-754 binary64 (`decimal`).
    pub decimal: PrimLayout,
    /// Boolean (`truth`).
    pub truth: PrimLayout,
    /// Nothing (zero-sized).
    pub nothing: PrimLayout,
    /// Discriminant storage width in bits (i32 normally; i64 when any payload
    /// requires > 4-byte alignment).
    pub tag_bits: u64,
}

impl DataLayout {
    /// The x86-64 System V layout used by the current native backend and
    /// benchmark toolchain (LLVM 18 "e-m:e-p270:32:32-p271:32:32-p272:64:64-i64:64:64...").
    #[must_use]
    pub fn x86_64_sysv() -> Self {
        Self {
            target: "x86_64-linux-gnu (System V)".to_owned(),
            pointer: PrimLayout { size: 8, align: 8 },
            integer64: PrimLayout { size: 8, align: 8 },
            integer32: PrimLayout { size: 4, align: 4 },
            integer8: PrimLayout { size: 1, align: 1 },
            decimal: PrimLayout { size: 8, align: 8 },
            truth: PrimLayout { size: 1, align: 1 },
            nothing: PrimLayout { size: 0, align: 1 },
            tag_bits: 32,
        }
    }

    /// Returns whether a target data-layout string is explicitly supported.
    ///
    /// Only x86-64 System V is implemented; anything else is rejected instead
    /// of silently applying an x86-64 layout.
    #[must_use]
    pub fn is_supported(dl_string: &str) -> bool {
        let normalized = dl_string.trim();
        normalized.is_empty()
            || (normalized.contains("-i64:64:64") && normalized.contains("-p:64:64"))
    }

    /// Parses an LLVM target data-layout string, rejecting unsupported targets.
    pub fn from_llvm_string(dl_string: &str) -> Result<Self, String> {
        let normalized = dl_string.trim();
        if !Self::is_supported(normalized) {
            return Err(format!(
                "unsupported target data layout `{dl_string}`: only x86-64 System V is supported"
            ));
        }
        Ok(Self::x86_64_sysv())
    }

    /// Discriminant width in bytes: `i64` when widened for payload alignment,
    /// otherwise `i32`.
    fn tag_width(&self, tag_i64: bool) -> u64 {
        if tag_i64 { 8 } else { self.tag_bits / 8 }
    }

    /// Returns true when shared payload storage must start at an 8-byte offset
    /// (widening the tag to `i64`).
    fn tag_i64(&self, max_align: u64) -> bool {
        max_align > self.integer32.align
    }

    /// Primitive size/alignment for a non-aggregate type.
    fn primitive(&self, ty: &Type) -> Result<PrimLayout, String> {
        match ty {
            Type::WholeNumber | Type::NaturalNumber => Ok(self.integer64),
            Type::SmallWholeNumber => Ok(self.integer32),
            Type::Byte => Ok(self.integer8),
            Type::Decimal => Ok(self.decimal),
            Type::Truth => Ok(self.truth),
            Type::Nothing => Ok(self.nothing),
            Type::Text | Type::RawPointer(_) | Type::Boxed(_) => Ok(self.pointer),
            Type::Borrowed(inner) | Type::Changing(inner) => self.primitive(inner),
            other => Err(format!("type `{other}` has no primitive layout")),
        }
    }

    /// Size and alignment of any type.
    pub fn type_size_align(
        &self,
        ty: &Type,
        structs: &BTreeMap<String, Vec<Type>>,
        enums: &BTreeMap<String, EnumLayout>,
        depth: u32,
    ) -> Result<(u64, u64), String> {
        if depth > 64 {
            return Err(format!("type `{ty}` is recursively sized"));
        }
        if let Ok(prim) = self.primitive(ty) {
            return Ok((prim.size, prim.align));
        }
        match ty {
            Type::Option(_) | Type::Result(_, _) => {
                let variants = variants_for_type(enums, ty)
                    .ok_or_else(|| format!("algebraic type `{ty}` has no layout"))?;
                let (_, max_align) = self.enum_storage(&variants, structs, enums, depth + 1)?;
                let storage = self.enum_max_storage(&variants, structs, enums, depth + 1)?;
                let tag_i64 = self.tag_i64(max_align);
                let tag_size = self.tag_width(tag_i64);
                Ok((((tag_size + storage).div_ceil(8) * 8), 8))
            }
            Type::Named { name, .. } => {
                if let Some(fields) = structs.get(name) {
                    self.struct_size_align(fields, structs, enums, depth + 1)
                } else if let Some(variants) = variants_for_type(enums, ty) {
                    let (_, max_align) = self.enum_storage(&variants, structs, enums, depth + 1)?;
                    let storage = self.enum_max_storage(&variants, structs, enums, depth + 1)?;
                    let tag_i64 = self.tag_i64(max_align);
                    let tag_size = self.tag_width(tag_i64);
                    Ok((((tag_size + storage).div_ceil(8) * 8), 8))
                } else {
                    Err(format!("type `{ty}` has no layout in this native subset"))
                }
            }
            other => Err(format!("type `{other}` has no layout size")),
        }
    }

    /// Size and alignment of a structure with the given fields (natural
    /// struct layout: each field aligned to its alignment, trailing pad).
    pub fn struct_size_align(
        &self,
        fields: &[Type],
        structs: &BTreeMap<String, Vec<Type>>,
        enums: &BTreeMap<String, EnumLayout>,
        depth: u32,
    ) -> Result<(u64, u64), String> {
        let mut size = 0u64;
        let mut align = 1u64;
        for field in fields {
            if matches!(field, Type::Nothing) {
                continue;
            }
            let (field_size, field_align) =
                self.type_size_align(field, structs, enums, depth + 1)?;
            if field_size == 0 {
                continue;
            }
            align = align.max(field_align);
            size = size.div_ceil(field_align) * field_align;
            size += field_size;
        }
        size = size.div_ceil(align) * align;
        Ok((size, align))
    }

    /// Field offsets of a structure (offset, field size, field alignment).
    pub fn struct_field_offsets(
        &self,
        fields: &[Type],
        structs: &BTreeMap<String, Vec<Type>>,
        enums: &BTreeMap<String, EnumLayout>,
        depth: u32,
    ) -> Result<Vec<(u64, u64, u64)>, String> {
        let mut offsets = Vec::with_capacity(fields.len());
        let mut size = 0u64;
        for field in fields {
            let (field_size, field_align) =
                self.type_size_align(field, structs, enums, depth + 1)?;
            if field_size == 0 {
                offsets.push((size, 0, field_align));
                continue;
            }
            size = size.div_ceil(field_align) * field_align;
            offsets.push((size, field_size, field_align));
            size += field_size;
        }
        Ok(offsets)
    }

    /// Max payload size (bytes) over all variants, excluding zero-sized fields.
    pub fn enum_max_storage(
        &self,
        variants: &[Vec<Type>],
        structs: &BTreeMap<String, Vec<Type>>,
        enums: &BTreeMap<String, EnumLayout>,
        depth: u32,
    ) -> Result<u64, String> {
        let mut max = 0u64;
        for variant in variants {
            let (size, _) = self.struct_size_align(variant, structs, enums, depth + 1)?;
            max = max.max(size);
        }
        Ok(max)
    }

    /// (storage bytes, max payload alignment) for an enum's variants.
    pub fn enum_storage(
        &self,
        variants: &[Vec<Type>],
        structs: &BTreeMap<String, Vec<Type>>,
        enums: &BTreeMap<String, EnumLayout>,
        depth: u32,
    ) -> Result<(u64, u64), String> {
        let mut max_size = 0u64;
        let mut max_align = 1u64;
        for variant in variants {
            let (size, align) = self.struct_size_align(variant, structs, enums, depth + 1)?;
            max_size = max_size.max(size);
            max_align = max_align.max(align);
        }
        Ok((max_size, max_align))
    }

    /// Whether a discriminant must be `i64` to keep payload storage aligned
    /// at the given maximum payload alignment.
    #[must_use]
    pub fn discriminant_wide_for_align(&self, max_align: u64) -> bool {
        self.tag_i64(max_align)
    }

    /// Whether an enum needs an `i64` tag so shared payload storage is
    /// 8-byte aligned, given its variants.
    pub fn enum_needs_wide_tag(
        &self,
        variants: &[Vec<Type>],
        structs: &BTreeMap<String, Vec<Type>>,
        enums: &BTreeMap<String, EnumLayout>,
        depth: u32,
    ) -> Result<bool, String> {
        let (_, max_align) = self.enum_storage(variants, structs, enums, depth + 1)?;
        Ok(self.tag_i64(max_align))
    }

    /// Storage type string fragment and field index for a precomputed
    /// (storage size, max alignment) pair.
    #[must_use]
    pub fn storage_type(&self, max_size: u64, max_align: u64) -> (String, Option<usize>) {
        let tag_i64 = self.tag_i64(max_align);
        if max_size == 0 {
            return (
                if tag_i64 {
                    "{ i64 }".to_owned()
                } else {
                    "{ i32 }".to_owned()
                },
                None,
            );
        }
        let tag = if tag_i64 { "i64" } else { "i32" };
        (format!("{{ {tag}, [{max_size} x i8] }}"), Some(1))
    }

    /// Total size and alignment of an enum's tagged shared-payload struct.
    pub fn enum_full_size(
        &self,
        variants: &[Vec<Type>],
        structs: &BTreeMap<String, Vec<Type>>,
        enums: &BTreeMap<String, EnumLayout>,
        depth: u32,
    ) -> Result<(u64, u64), String> {
        let (max_size, max_align) = self.enum_storage(variants, structs, enums, depth + 1)?;
        let tag_i64 = self.tag_i64(max_align);
        let tag_size = self.tag_width(tag_i64);
        Ok((((tag_size + max_size).div_ceil(8) * 8), 8))
    }

    /// Shared-payload storage field descriptor: (type string fragment, storage
    /// field index). Storage is `[N x i8]` when any variant has payload bytes.
    pub fn enum_storage_type(
        &self,
        variants: &[Vec<Type>],
        structs: &BTreeMap<String, Vec<Type>>,
        enums: &BTreeMap<String, EnumLayout>,
    ) -> Result<(String, Option<usize>), String> {
        let (max_size, max_align) = self.enum_storage(variants, structs, enums, 0)?;
        Ok(self.storage_type(max_size, max_align))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_structs() -> BTreeMap<String, Vec<Type>> {
        BTreeMap::new()
    }
    fn empty_enums() -> BTreeMap<String, EnumLayout> {
        BTreeMap::new()
    }

    #[test]
    fn x86_64_primitive_layout_matches_llvm() {
        let dl = DataLayout::x86_64_sysv();
        let structs = empty_structs();
        let enums = empty_enums();
        assert_eq!(
            dl.type_size_align(&Type::WholeNumber, &structs, &enums, 0),
            Ok((8, 8))
        );
        assert_eq!(
            dl.type_size_align(&Type::SmallWholeNumber, &structs, &enums, 0),
            Ok((4, 4))
        );
        assert_eq!(
            dl.type_size_align(&Type::Byte, &structs, &enums, 0),
            Ok((1, 1))
        );
        assert_eq!(
            dl.type_size_align(&Type::Nothing, &structs, &enums, 0),
            Ok((0, 1))
        );
        assert_eq!(
            dl.type_size_align(&Type::Text, &structs, &enums, 0),
            Ok((8, 8))
        );
        assert_eq!(
            dl.type_size_align(&Type::Decimal, &structs, &enums, 0),
            Ok((8, 8))
        );
    }

    #[test]
    fn struct_layout_pads_and_aligns_like_llvm() {
        let dl = DataLayout::x86_64_sysv();
        let structs = empty_structs();
        let enums = empty_enums();
        let fields = vec![Type::Byte, Type::WholeNumber, Type::SmallWholeNumber];
        assert_eq!(
            dl.struct_size_align(&fields, &structs, &enums, 0),
            Ok((24, 8))
        );
        let offsets = dl
            .struct_field_offsets(&fields, &structs, &enums, 0)
            .expect("offsets");
        assert_eq!(offsets[0].0, 0); // byte
        assert_eq!(offsets[1].0, 8); // i64 aligned
        assert_eq!(offsets[2].0, 16); // i32 after i64
    }

    #[test]
    fn option_of_whole_number_uses_shared_storage() {
        let dl = DataLayout::x86_64_sysv();
        let structs = empty_structs();
        let enums = empty_enums();
        let ty = Type::Option(Box::new(Type::WholeNumber));
        assert_eq!(dl.type_size_align(&ty, &structs, &enums, 0), Ok((16, 8)));
        let variants = variants_for_type(&enums, &ty).expect("variants");
        let (ty_string, storage_field) = dl
            .enum_storage_type(&variants, &structs, &enums)
            .expect("storage");
        assert_eq!(ty_string, "{ i64, [8 x i8] }");
        assert_eq!(storage_field, Some(1));
    }

    #[test]
    fn zero_sized_enums_have_no_storage() {
        let dl = DataLayout::x86_64_sysv();
        let structs = empty_structs();
        let enums = empty_enums();
        let ty = Type::Option(Box::new(Type::Nothing));
        let variants = variants_for_type(&enums, &ty).expect("variants");
        let (ty_string, storage_field) = dl
            .enum_storage_type(&variants, &structs, &enums)
            .expect("storage");
        assert_eq!(ty_string, "{ i32 }");
        assert_eq!(storage_field, None);
    }

    #[test]
    fn unsupported_target_is_rejected() {
        assert!(!DataLayout::is_supported("-i32:32:32"));
        assert!(DataLayout::is_supported("-i64:64:64-p:64:64"));
        assert!(DataLayout::from_llvm_string("-i64:64:64-p:64:64").is_ok());
        assert!(DataLayout::from_llvm_string("-i32:32:32").is_err());
    }
}
