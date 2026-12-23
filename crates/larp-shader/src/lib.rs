//! Xbox Series shaders to host shaders.
//!
//! An Xbox Series shader is a standard DXBC container ([`dxbc`]). Its `DXIL`
//! part ([`dxil`]) may carry Xbox additions around the LLVM bitcode: an
//! `XDAT` table before it indexing blobs after it, among them `xbop`
//! (compiler options) and the zlib-compressed GFX10 code. The bitcode may use
//! console-only intrinsics, so the GFX10 code is translated in general.

pub mod bvh;
pub mod dxbc;
pub mod dxil;
pub mod emit;
pub mod gfx10;
pub mod io;
pub mod ir;
pub mod native;
pub mod resource;
pub mod spill;
pub mod structure;
pub mod wide_tiles;

pub use dxbc::{Container, FourCC, Part};
pub use dxil::{DxilHeader, DxilProgram, ShaderKind, XboxExtras};
pub use native::{
    HwStage, NativeProgram, ResourceType, RootParam, RootType, UsedResource, native_programs,
    native_stages,
};

/// A valid DXBC container that is not a translatable graphics program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AuxiliaryKind {
    /// Root-signature-only or metadata container without a DXIL part.
    RootSignatureOrMetadata,
    /// Standalone DXR / `lib_6_x` ray-tracing library or ray-tracing entry point.
    RayTracingLibrary,
    /// Amplification shader (AS).
    Amplification,
    /// Hull, domain or geometry shader blob (HS/DS/GS).
    HullDomainGeometry,
    /// Any other non-graphics container.
    NonStage,
}

impl AuxiliaryKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::RootSignatureOrMetadata => "root signature or metadata",
            Self::RayTracingLibrary => "ray-tracing library",
            Self::Amplification => "amplification shader",
            Self::HullDomainGeometry => "hull, domain or geometry shader",
            Self::NonStage => "non-stage container",
        }
    }
}

/// Result of classifying a container before translation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerClass {
    /// Contains a vertex, pixel, compute or mesh program the translator handles.
    Shader,
    /// A valid non-graphics/auxiliary container to skip, not an error.
    Auxiliary(AuxiliaryKind),
}

/// Classify a DXBC container from its bytes.
pub fn classify_container(data: &[u8]) -> Result<ContainerClass, ShaderError> {
    let container = Container::parse(data)?;
    classify(&container)
}

fn is_graphics_stage(stage: HwStage) -> bool {
    matches!(stage, HwStage::Vs | HwStage::Ps | HwStage::Cs | HwStage::Ms)
}

fn is_hull_domain_geometry_stage(stage: HwStage) -> bool {
    matches!(stage, HwStage::Ls | HwStage::Hs | HwStage::Es | HwStage::Gs)
}

/// Classify a parsed DXBC container.
pub fn classify(container: &Container<'_>) -> Result<ContainerClass, ShaderError> {
    let Some(dxil) = container.part(FourCC::DXIL) else {
        return Ok(ContainerClass::Auxiliary(AuxiliaryKind::RootSignatureOrMetadata));
    };
    // Shipped console containers can strip LLVM bitcode, and some wrappers
    // replace the DXIL header with a stub around their native XDAT programs.
    // Read the header when it exists, but decide from the embedded native
    // stages first so translation reaches the same RDNA2 unwrapper as Play.
    let header = DxilProgram::header(dxil.data);
    let header_auxiliary = match &header {
        Ok(header) => match header.kind {
            ShaderKind::Vertex | ShaderKind::Pixel | ShaderKind::Compute | ShaderKind::Mesh => None,
            ShaderKind::Library
            | ShaderKind::RayGeneration
            | ShaderKind::Intersection
            | ShaderKind::AnyHit
            | ShaderKind::ClosestHit
            | ShaderKind::Miss
            | ShaderKind::Callable => Some(AuxiliaryKind::RayTracingLibrary),
            ShaderKind::Amplification => Some(AuxiliaryKind::Amplification),
            ShaderKind::Geometry | ShaderKind::Hull | ShaderKind::Domain => {
                Some(AuxiliaryKind::HullDomainGeometry)
            }
            _ => Some(AuxiliaryKind::NonStage),
        },
        Err(_) => None,
    };
    // Check the actual native stages too: a blob whose header says Vertex,
    // Pixel, Compute or Mesh can still contain only HS/DS/GS native programs.
    let stages = match native_stages(dxil.data) {
        Ok(stages) => stages,
        Err(error) => {
            // Auxiliary header kinds stay skipped even with unusual XDAT data;
            // a malformed supported-kind container remains a translation error.
            if matches!(header, Ok(_)) {
                if let Some(auxiliary) = header_auxiliary {
                    return Ok(ContainerClass::Auxiliary(auxiliary));
                }
            }
            return Err(error);
        }
    };
    if stages.iter().any(|&stage| is_graphics_stage(stage)) {
        return Ok(ContainerClass::Shader);
    }
    if header.is_ok() {
        if let Some(auxiliary) = header_auxiliary {
            if auxiliary == AuxiliaryKind::NonStage
                && !stages.is_empty()
                && stages.iter().all(|&stage| is_hull_domain_geometry_stage(stage))
            {
                return Ok(ContainerClass::Auxiliary(AuxiliaryKind::HullDomainGeometry));
            }
            return Ok(ContainerClass::Auxiliary(auxiliary));
        }
        // Standard PC DXIL has no native programs; keep it on the shader path.
        if stages.is_empty() {
            return Ok(ContainerClass::Shader);
        }
        let auxiliary = if stages.iter().all(|&stage| is_hull_domain_geometry_stage(stage)) {
            AuxiliaryKind::HullDomainGeometry
        } else {
            AuxiliaryKind::NonStage
        };
        return Ok(ContainerClass::Auxiliary(auxiliary));
    }
    if !stages.is_empty() && stages.iter().all(|&stage| is_hull_domain_geometry_stage(stage)) {
        return Ok(ContainerClass::Auxiliary(AuxiliaryKind::HullDomainGeometry));
    }
    match header {
        Err(error) => Err(error),
        Ok(_) => unreachable!("handled above"),
    }
}


// Adapted from hodenbaer's #1505 (bbc4959765855a2c1938f800e5d4c37eae6aa3af).
/// Pipeline workers catch translation panics and reuse the thread. Restore
/// each temporary mode on unwind too, before another shader can inherit it.
fn with_translation_setting<T: Copy + 'static, R>(
    key: &'static std::thread::LocalKey<std::cell::Cell<T>>,
    value: T,
    f: impl FnOnce() -> R,
) -> R {
    struct Restore<'a, T: Copy>(&'a std::cell::Cell<T>, T);
    impl<T: Copy> Drop for Restore<'_, T> {
        fn drop(&mut self) {
            self.0.set(self.1);
        }
    }

    key.with(|cell| {
        let _restore = Restore(cell, cell.replace(value));
        f()
    })
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ShaderError {
    #[error("not a DXBC container")]
    NotDxbc,
    #[error("malformed shader: {0}")]
    Malformed(&'static str),
    #[error("GFX10 code at {offset:#x}: {reason}")]
    Isa { offset: usize, reason: &'static str },
    /// Valid code the translator cannot handle yet: an opcode name or a construct.
    #[error("GFX10 code at {offset:#x}: {what} is not supported")]
    Unsupported { offset: usize, what: &'static str },
}

/// The translator's own sources, by which translations kept on disk tell
/// whether this translator made them (`larp-gpu` `shader_cache`): a
/// rebuild that changed no file here keeps them (the fork larp-amd,
/// 4436f8f1). Every source file of the crate but the data files of the
/// rules by hash (`emit/by_hash/*.rs` and `emit/sites/table.rs`, the
/// tables read by the code of `emit::by_hash` and `emit::sites`): each
/// translation is kept by what of them applies to its program instead
/// ([`emit::rules_for`]).
pub fn sources() -> &'static [&'static str] {
    &[
        include_str!("bvh.rs"),
        include_str!("dxbc.rs"),
        include_str!("dxil.rs"),
        include_str!("emit/abi.rs"),
        include_str!("emit/alike.rs"),
        include_str!("emit/bitcode.rs"),
        include_str!("emit/bitcode/loops.rs"),
        include_str!("emit/bitcode/opt.rs"),
        include_str!("emit/bitcode/opt/amd_branches.rs"),
        include_str!("emit/bitcode/opt/guarded.rs"),
        include_str!("emit/bitcode/opt/values.rs"),
        include_str!("emit/bitcode/opt/values/audit.rs"),
        // A single-wave compute group with a divergent loop barrier can need
        // lane pairs even without an entry in the rules by hash.
        include_str!("emit/bitcode/pairs.rs"),
        include_str!("emit/by_hash.rs"),
        include_str!("emit/container.rs"),
        include_str!("emit/counted.rs"),
        include_str!("emit/f16native.rs"),
        include_str!("emit/halves.rs"),
        include_str!("emit/host.rs"),
        include_str!("emit/interphigh.rs"),
        include_str!("emit/intersect.rs"),
        include_str!("emit/key.rs"),
        include_str!("emit/lower.rs"),
        include_str!("emit/made.rs"),
        include_str!("emit/meshcounts.rs"),
        include_str!("emit/meshexact.rs"),
        include_str!("emit/mod.rs"),
        include_str!("emit/own_bits.rs"),
        include_str!("emit/postfx.rs"),
        include_str!("emit/rect.rs"),
        include_str!("emit/rayquery.rs"),
        include_str!("emit/sampler.rs"),
        include_str!("emit/shader.rs"),
        include_str!("emit/shader/nonuniform.rs"),
        include_str!("emit/sites.rs"),
        include_str!("emit/threading.rs"),
        include_str!("emit/validator.rs"),
        include_str!("emit/wave.rs"),
        include_str!("gfx10/fields.rs"),
        include_str!("gfx10/mod.rs"),
        include_str!("gfx10/opcodes.rs"),
        include_str!("gfx10/sp3.rs"),
        include_str!("io.rs"),
        include_str!("ir.rs"),
        include_str!("lib.rs"),
        include_str!("native.rs"),
        include_str!("resource.rs"),
        include_str!("spill.rs"),
        include_str!("structure.rs"),
        include_str!("wide_tiles.rs"),
    ]
}

/// The switches the translation of a shader reads (`LARP_...`): part of
/// what a kept translation was made with. The screen effect options
/// (`LARP_DEPTH_OF_FIELD`, `LARP_VIGNETTE`, `LARP_DARK_EDGES` and their `F10`
/// rows) are not among them: the translator reads none of them, `larp-gpu`'s
/// `shader_cache` takes them from the settings and keys only the programs they change
/// ([`emit::with_postfx_strips`]). Both caches include the effective
/// [`emit::shader_opt`] mask directly, so `LARP_AMD_FAST_FP` changes their
/// keys through the raw override as well as the effective mask.
pub const SWITCHES: &[&str] = &[
    "LARP_ABI_WIDE_LOADS",
    "LARP_ADA_FEEDBACK",
    "LARP_BINDLESS_WIDE",
    "LARP_BOUNDED_ROOT_BYTES",
    "LARP_BUNDLE_TABLE_SRVS",
    "LARP_BVH_FENCES",
    "LARP_CLASSIFIER_UINT",
    "LARP_COHERENT_VIEWS",
    "LARP_EARLY_DEPTH_RECOVER",
    "LARP_EXACT_VIEW_ID",
    "LARP_EXEC_CLEANUP",
    "LARP_EXEC_EDGES",
    "LARP_F16_NATIVE",
    "LARP_FORWARD_RAW_LANES",
    "LARP_GFX_REG_OPT",
    "LARP_HALF_INDEX",
    "LARP_HEAP_FIRST_LANE",
    "LARP_HEAP_NONUNIFORM",
    "LARP_INPUT_CASTS",
    "LARP_INTERP_HIGH_HALF",
    "LARP_JOINED_TABLES",
    "LARP_JOIN_EDGES",
    "LARP_LIGHTING_GATES",
    "LARP_LOCAL_INPUTS",
    "LARP_LOCAL_LANE_READS",
    "LARP_LOOP_EXIT",
    "LARP_LOOP_LIGHTING_GATES",
    "LARP_LOOP_REPORT",
    "LARP_LOOP_SHAPE",
    "LARP_LOOP_SHAPE_DEMOTE",
    "LARP_LOOP_SHAPE_OFF",
    "LARP_MATERIAL_READS",
    "LARP_MESH_EDGE_FLAGS",
    "LARP_MESH_EXACT",
    "LARP_MESH_THREAD_BOUNDS",
    "LARP_NEXTGEN_CODEGEN",
    "LARP_NO_LIVE_QUADS",
    "LARP_PACKED_SHIFTS",
    "LARP_PAIRED_SHADOWS",
    "LARP_PINGPONG_EXCHANGE",
    "LARP_PIXEL_WAVE_SKIP",
    "LARP_PLAIN_INTS",
    "LARP_PROMOTED_CBV_SHIFT",
    "LARP_PROMOTE_BINDINGS",
    "LARP_PROMOTE_CBVS",
    "LARP_PROMOTE_SAMPLERS",
    "LARP_PROMOTE_SRVS",
    "LARP_PROMOTE_TABLE_SRVS",
    "LARP_PROMOTE_TABLE_UAVS",
    "LARP_REMATERIALIZE",
    "LARP_ROOT_BUDGET_GUARD",
    "LARP_SCHED_LOADS",
    "LARP_SHADER_LOOP_LIMIT",
    "LARP_SHADER_OPT",
    "LARP_SHADOW_CS_RELIEF",
    "LARP_STAGE_WEIGHTS",
    "LARP_UNIFIED_ABI_PLANNER",
    "LARP_UNIFORM_FIRST_LANE",
    "LARP_WAVE32_INTRINSICS",
    "LARP_WAVE_FAST_SKIP",
    "LARP_WAVE_UNIFORM_OPT",
];

/// Keep the paired-code allocator fallback and the three paired shadow routes
/// independently reversible via `LARP_PAIRED_SHADOWS=0` (adapted from
/// @frizzynero / nerofrizzy/Whiskey v0.1.1).
pub(crate) fn paired_shadows() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| {
        !std::env::var("LARP_PAIRED_SHADOWS")
            .is_ok_and(|s| matches!(s.trim().to_ascii_lowercase().as_str(), "0" | "false" | "off"))
    })
}

#[cfg(test)]
mod container_classification_tests {
    use super::*;

    fn container(parts: &[([u8; 4], &[u8])]) -> Vec<u8> {
        let header = 32;
        let body_at = header + 4 * parts.len();
        let mut offsets = Vec::new();
        let mut body = Vec::new();
        for (fourcc, data) in parts {
            offsets.push((body_at + body.len()) as u32);
            body.extend_from_slice(fourcc);
            body.extend_from_slice(&(data.len() as u32).to_le_bytes());
            body.extend_from_slice(data);
        }
        let size = body_at + body.len();
        let mut out = vec![0u8; size];
        out[..4].copy_from_slice(b"DXBC");
        out[24..28].copy_from_slice(&(size as u32).to_le_bytes());
        out[28..32].copy_from_slice(&(parts.len() as u32).to_le_bytes());
        for (index, offset) in offsets.iter().enumerate() {
            out[header + 4 * index..header + 4 * index + 4]
                .copy_from_slice(&offset.to_le_bytes());
        }
        out[body_at..].copy_from_slice(&body);
        out
    }

    fn dxil(kind: u16) -> Vec<u8> {
        let mut part = vec![0u8; 32];
        let version = (u32::from(kind) << 16) | 0x60;
        part[0..4].copy_from_slice(&version.to_le_bytes());
        part[4..8].copy_from_slice(&8u32.to_le_bytes());
        part[8..12].copy_from_slice(b"DXIL");
        part[16..20].copy_from_slice(&16u32.to_le_bytes());
        part[20..24].copy_from_slice(&4u32.to_le_bytes());
        part[24..28].copy_from_slice(&[0x42, 0x43, 0xC0, 0xDE]);
        part
    }

    fn dxil_with_prefix(kind: u16, prefix: &[u8]) -> Vec<u8> {
        let start = 24 + prefix.len();
        let total = (start + 4).next_multiple_of(4);
        let mut part = vec![0u8; total];
        let version = (u32::from(kind) << 16) | 0x60;
        part[0..4].copy_from_slice(&version.to_le_bytes());
        part[4..8].copy_from_slice(&((total / 4) as u32).to_le_bytes());
        part[8..12].copy_from_slice(b"DXIL");
        part[12..16].copy_from_slice(&16u32.to_le_bytes());
        part[16..20].copy_from_slice(&((start - 8) as u32).to_le_bytes());
        part[20..24].copy_from_slice(&4u32.to_le_bytes());
        part[24..start].copy_from_slice(prefix);
        part[start..start + 4].copy_from_slice(&[0x42, 0x43, 0xC0, 0xDE]);
        part
    }

    // A Vertex-kind DXIL part whose only XDAT native stage is Hs
    // (zlib-compressed XBCH/FSSM payload with the Hs slot present).
    const VERTEX_KIND_HULL_NATIVE: &str = "600001001d0000004458494c1000000067000000040000005844415401000000000000000d000000300000003f00000058424348030000002700000000000000cc0000000000000078da730b0ef665646460d8c300016c50fafdbeb5f74038038d8f0b33a00152c5a9010045892f764243c0de00";

    fn hex(text: &str) -> Vec<u8> {
        text.as_bytes()
            .chunks_exact(2)
            .map(|pair| {
                u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap()
            })
            .collect()
    }

    #[test]
    fn metadata_and_root_signature_containers_are_auxiliary() {
        for fourcc in [*b"RTS0", *b"STAT", *b"HASH"] {
            let bytes = container(&[(fourcc, &[0; 4])]);
            assert_eq!(
                classify_container(&bytes).unwrap(),
                ContainerClass::Auxiliary(AuxiliaryKind::RootSignatureOrMetadata)
            );
        }
    }

    #[test]
    fn graphics_stage_kinds_are_shaders() {
        for kind in [1, 0, 5, 13] {
            let bytes = container(&[(*b"DXIL", &dxil(kind))]);
            assert_eq!(classify_container(&bytes).unwrap(), ContainerClass::Shader, "kind {kind}");
        }
    }

    #[test]
    fn non_stage_and_ray_tracing_kinds_are_auxiliary() {
        for kind in [6, 7, 8, 9, 10, 11, 12] {
            let bytes = container(&[(*b"DXIL", &dxil(kind))]);
            assert_eq!(
                classify_container(&bytes).unwrap(),
                ContainerClass::Auxiliary(AuxiliaryKind::RayTracingLibrary),
                "kind {kind}"
            );
        }
        let amplification = container(&[(*b"DXIL", &dxil(14))]);
        assert_eq!(
            classify_container(&amplification).unwrap(),
            ContainerClass::Auxiliary(AuxiliaryKind::Amplification)
        );
        for kind in [2, 3, 4] {
            let bytes = container(&[(*b"DXIL", &dxil(kind))]);
            assert_eq!(
                classify_container(&bytes).unwrap(),
                ContainerClass::Auxiliary(AuxiliaryKind::HullDomainGeometry),
                "kind {kind}"
            );
        }
        for kind in [15, 99] {
            let bytes = container(&[(*b"DXIL", &dxil(kind))]);
            assert_eq!(
                classify_container(&bytes).unwrap(),
                ContainerClass::Auxiliary(AuxiliaryKind::NonStage),
                "kind {kind}"
            );
        }
    }

    #[test]
    fn supported_header_kind_with_only_hull_native_stage_is_auxiliary() {
        let part = hex(VERTEX_KIND_HULL_NATIVE);
        let bytes = container(&[(*b"DXIL", &part)]);
        assert_eq!(
            classify_container(&bytes).unwrap(),
            ContainerClass::Auxiliary(AuxiliaryKind::HullDomainGeometry)
        );
    }

    #[test]
    fn auxiliary_header_kinds_tolerate_malformed_native_tables() {
        let mut bad_xdat = b"XDAT".to_vec();
        bad_xdat.extend_from_slice(&99u32.to_le_bytes());
        let library = container(&[(*b"DXIL", &dxil_with_prefix(6, &bad_xdat))]);
        assert_eq!(
            classify_container(&library).unwrap(),
            ContainerClass::Auxiliary(AuxiliaryKind::RayTracingLibrary)
        );
        let vertex = container(&[(*b"DXIL", &dxil_with_prefix(1, &bad_xdat))]);
        assert!(matches!(classify_container(&vertex), Err(ShaderError::Malformed(_))));
    }

    #[test]
    fn malformed_dxil_parts_remain_errors() {
        let bytes = container(&[(*b"DXIL", &[0; 8])]);
        assert!(matches!(classify_container(&bytes), Err(ShaderError::Malformed(_))));
        assert!(matches!(classify_container(b"not dxbc"), Err(ShaderError::NotDxbc)));
    }

    // A console shader container with the program header and native XDAT
    // intact but the LLVM bitcode stripped to an empty range. The FSSM slot
    // table marks only the chosen native stage present.
    fn stripped_bitcode_with_native_stage(header_kind: u16, slot: usize) -> Vec<u8> {
        const RECORD_AT: u64 = 0x68;
        const ABSENT: u64 = 0xDEAD_BEEF_DEAD_BEEF;
        let mut payload = vec![0u8; RECORD_AT as usize + 0x54];
        payload[..8].copy_from_slice(&6u64.to_le_bytes());
        for at in [0x08usize, 0x10, 0x18, 0x20, 0x28, 0x30, 0x48, 0x60] {
            payload[at..at + 8].copy_from_slice(&ABSENT.to_le_bytes());
        }
        payload[slot..slot + 8].copy_from_slice(&RECORD_AT.to_le_bytes());
        let mut fssm = b"FSSM".to_vec();
        fssm.extend_from_slice(&0x101u32.to_le_bytes());
        fssm.extend_from_slice(&(payload.len() as u64).to_le_bytes());
        fssm.extend_from_slice(&payload);
        let bound = zlib_rs::compress_bound(fssm.len());
        let mut out = vec![0u8; bound];
        let (packed, rc) = zlib_rs::compress_slice(&mut out, &fssm, zlib_rs::DeflateConfig::new(3));
        assert_eq!(rc, zlib_rs::ReturnCode::Ok);
        let mut xbch = b"XBCH".to_vec();
        xbch.extend_from_slice(&3u32.to_le_bytes());
        xbch.extend_from_slice(&(packed.len() as u64).to_le_bytes());
        xbch.extend_from_slice(&(fssm.len() as u64).to_le_bytes());
        xbch.extend_from_slice(packed);
        let mut part = vec![0u8; 0x30];
        let version = (u32::from(header_kind) << 16) | 0x60;
        part[0..4].copy_from_slice(&version.to_le_bytes());
        part[8..12].copy_from_slice(b"DXIL");
        part[12..16].copy_from_slice(&16u32.to_le_bytes());
        part[16..20].copy_from_slice(&16u32.to_le_bytes());
        part[20..24].copy_from_slice(&0u32.to_le_bytes());
        part[24..28].copy_from_slice(b"XDAT");
        part[28..32].copy_from_slice(&1u32.to_le_bytes());
        part[36..40].copy_from_slice(&0x0du32.to_le_bytes());
        part[40..44].copy_from_slice(&0x30u32.to_le_bytes());
        part[44..48].copy_from_slice(&(xbch.len() as u32).to_le_bytes());
        part.extend_from_slice(&xbch);
        part.resize(part.len().next_multiple_of(4), 0);
        let dwords = (part.len() / 4) as u32;
        part[4..8].copy_from_slice(&dwords.to_le_bytes());
        part
    }

    #[test]
    fn stripped_bitcode_graphics_native_stages_are_shaders() {
        for (kind, slot) in [(1, 0x28), (0, 0x30), (5, 0x60), (13, 0x48)] {
            let part = stripped_bitcode_with_native_stage(kind, slot);
            assert_eq!(
                DxilProgram::parse(&part).unwrap_err(),
                ShaderError::Malformed("bitcode lacks LLVM magic")
            );
            let bytes = container(&[(*b"DXIL", &part)]);
            assert_eq!(
                classify_container(&bytes).unwrap(),
                ContainerClass::Shader,
                "header kind {kind}, native slot {slot:#x}"
            );
        }
    }

    #[test]
    fn stripped_bitcode_auxiliary_native_stages_are_not_malformed() {
        for slot in [0x08, 0x10, 0x18, 0x20] {
            let part = stripped_bitcode_with_native_stage(1, slot);
            let bytes = container(&[(*b"DXIL", &part)]);
            assert_eq!(
                classify_container(&bytes).unwrap(),
                ContainerClass::Auxiliary(AuxiliaryKind::HullDomainGeometry),
                "native slot {slot:#x}"
            );
        }
        let mut part = hex(VERTEX_KIND_HULL_NATIVE);
        let magic = part
            .windows(4)
            .rposition(|w| w == [0x42, 0x43, 0xC0, 0xDE])
            .unwrap();
        part[magic..magic + 4].fill(0);
        assert_eq!(
            DxilProgram::parse(&part).unwrap_err(),
            ShaderError::Malformed("bitcode lacks LLVM magic")
        );
        let bytes = container(&[(*b"DXIL", &part)]);
        assert_eq!(
            classify_container(&bytes).unwrap(),
            ContainerClass::Auxiliary(AuxiliaryKind::HullDomainGeometry)
        );
    }

    // Real stripped console wrappers: their DXIL part starts with a zeroed
    // 24-byte stub instead of a program header and carries only an XDAT
    // XBCH/FSSM compute program. There is no LLVM bitcode to parse.
    const WRAPPED_CONSOLE_COMPUTE_A: &str = "445842430000000000000000000000000000000001000000ac00000001000000240000004458494c800000000000000000000000000000000000000000000000000000005844415401000000240000000d0000003000000050000000584243480300000038000000000000001401000000000000789c730b0ef66564646060616400033608c5f07edfda7ba460a83638c0259e016340ed6341925340574c2300b21a863141e37e00d8763027";
    const WRAPPED_CONSOLE_COMPUTE_B: &str = "445842430000000000000000000000000000000001000000ae00000001000000240000004458494c820000000000000000000000000000000000000000000000000000005844415401000000240000000d000000300000005200000058424348030000003a000000000000001401000000000000789c730b0ef66564646060616400033608c5f07edfda7ba460a83638c0259e016340ed6341925340574c23c004b51eea0434d0b81f00d8963028";

    #[test]
    fn wrapped_stripped_console_shaders_classify_and_translate() {
        for raw in [WRAPPED_CONSOLE_COMPUTE_A, WRAPPED_CONSOLE_COMPUTE_B] {
            let bytes = hex(raw);
            let container = Container::parse(&bytes).unwrap();
            let dxil = container.part(FourCC::DXIL).unwrap();
            assert!(
                DxilProgram::header(dxil.data).is_err(),
                "wrapper has no standard DXIL program header"
            );
            assert_eq!(
                classify_container(&bytes).unwrap(),
                ContainerClass::Shader,
                "wrapped console shader must not be rejected for missing bitcode"
            );
            let translated = crate::emit::translate(&bytes).unwrap();
            assert_eq!(translated.stage, HwStage::Cs);
        }
    }
}


#[cfg(test)]
mod sources_completeness_tests {
    use std::path::{Path, PathBuf};

    fn collect_rs(dir: &Path, root: &Path, out: &mut Vec<String>) {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                collect_rs(&path, root, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let rel = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push(rel);
            }
        }
    }

    #[test]
    fn sources_includes_emit_abi_and_every_non_table_translator_file() {
        let src_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        collect_rs(&src_root, &src_root, &mut files);
        let listed = super::sources();
        // Explicitly verify the new promoted-ABI planner is hashed into shader cache keys.
        let abi_src = std::fs::read_to_string(src_root.join("emit/abi.rs")).unwrap();
        assert!(
            listed.iter().any(|&s| s == abi_src),
            "larp_shader::sources() must include emit/abi.rs"
        );
        for rel in files {
            // Excluded per sources() contract: per-hash rule tables and test-only files.
            if rel.starts_with("emit/by_hash/")
                || rel == "emit/sites/table.rs"
                || rel.ends_with("_tests.rs")
                // rr-raw:begin
                || rel.ends_with("/rr_raw.rs")
                // rr-raw:end
                || rel.ends_with("/tests.rs")
            {
                continue;
            }
            let content = std::fs::read_to_string(src_root.join(&rel)).unwrap();
            assert!(
                listed.iter().any(|&s| s == content),
                "larp_shader::sources() is missing {rel}"
            );
        }
    }
}
