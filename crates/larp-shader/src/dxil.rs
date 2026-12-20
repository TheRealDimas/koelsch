//! The DXIL program inside a container's `DXIL` (or `STAT`) part.
//!
//! ```text
//! 0x00  program version u32   (kind << 16 | major << 4 | minor)
//! 0x04  size in dwords u32
//! 0x08  "DXIL"                <- bitcode offset is relative to here
//! 0x0C  dxil version u32
//! 0x10  bitcode offset u32    (16 in standard PC DXIL)
//! 0x14  bitcode size u32
//! ```
//!
//! Shipped console containers can keep this header and their native XDAT
//! programs while the LLVM bitcode is stripped or empty. [`DxilProgram::header`]
//! validates the fixed header alone; [`DxilProgram::parse`] also validates the
//! declared bitcode range and its LLVM magic.

use crate::ShaderError;
use crate::dxbc::u32_at;

const HEADER_SIZE: usize = 24;
const LLVM_BITCODE_MAGIC: [u8; 4] = [0x42, 0x43, 0xC0, 0xDE];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShaderKind {
    Pixel,
    Vertex,
    Geometry,
    Hull,
    Domain,
    Compute,
    Library,
    RayGeneration,
    Intersection,
    AnyHit,
    ClosestHit,
    Miss,
    Callable,
    Mesh,
    Amplification,
    Node,
    Unknown(u16),
}

impl ShaderKind {
    fn from_raw(v: u16) -> Self {
        use ShaderKind::*;
        match v {
            0 => Pixel,
            1 => Vertex,
            2 => Geometry,
            3 => Hull,
            4 => Domain,
            5 => Compute,
            6 => Library,
            7 => RayGeneration,
            8 => Intersection,
            9 => AnyHit,
            10 => ClosestHit,
            11 => Miss,
            12 => Callable,
            13 => Mesh,
            14 => Amplification,
            15 => Node,
            other => Unknown(other),
        }
    }
}

/// The fixed DXIL program header, without its optional bitcode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DxilHeader {
    pub kind: ShaderKind,
    pub shader_model: (u8, u8),
    pub dxil_version: u32,
}

#[derive(Debug, Clone)]
pub struct DxilProgram<'a> {
    pub kind: ShaderKind,
    pub shader_model: (u8, u8),
    pub dxil_version: u32,
    /// LLVM bitcode (starts with `BC C0 DE`).
    pub bitcode: &'a [u8],
    /// Bytes between the bitcode header and the bitcode. Empty on PC.
    pub prefix: &'a [u8],
    /// Bytes after the bitcode, up to the program size. Empty on PC.
    pub trailer: &'a [u8],
}

/// Xbox additions recognised around the bitcode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct XboxExtras {
    /// The prefix starts with an `XDAT` table.
    pub xdat: bool,
    /// The trailer contains an `xbop` blob (compiler options).
    pub xbop: bool,
}

impl<'a> DxilProgram<'a> {
    /// Parse the fixed program header without requiring LLVM bitcode.
    pub fn header(part: &'a [u8]) -> Result<DxilHeader, ShaderError> {
        header_and_part(part).map(|(header, _)| header)
    }

    pub fn parse(part: &'a [u8]) -> Result<Self, ShaderError> {
        let (header, part) = header_and_part(part)?;
        let offset = u32_at(part, 16)? as usize;
        let len = u32_at(part, 20)? as usize;
        let start = 8usize
            .checked_add(offset)
            .ok_or(ShaderError::Malformed("bitcode offset out of bounds"))?;
        if start < HEADER_SIZE {
            return Err(ShaderError::Malformed("bitcode offset too small"));
        }
        let end = start
            .checked_add(len)
            .ok_or(ShaderError::Malformed("bitcode out of bounds"))?;
        let bitcode = part
            .get(start..end)
            .ok_or(ShaderError::Malformed("bitcode out of bounds"))?;
        if bitcode.get(0..4) != Some(&LLVM_BITCODE_MAGIC) {
            return Err(ShaderError::Malformed("bitcode lacks LLVM magic"));
        }
        Ok(DxilProgram {
            kind: header.kind,
            shader_model: header.shader_model,
            dxil_version: header.dxil_version,
            bitcode,
            prefix: &part[HEADER_SIZE..start],
            trailer: &part[end..],
        })
    }

    /// True for a program laid out exactly like PC DXIL.
    pub fn is_standard_layout(&self) -> bool {
        self.prefix.is_empty() && self.trailer.is_empty()
    }

    pub fn xbox_extras(&self) -> XboxExtras {
        XboxExtras {
            xdat: self.prefix.starts_with(b"XDAT"),
            xbop: self.trailer.windows(4).any(|w| w == b"xbop"),
        }
    }
}

fn header_and_part(part: &[u8]) -> Result<(DxilHeader, &[u8]), ShaderError> {
    let version = u32_at(part, 0)?;
    let size = (u32_at(part, 4)? as usize)
        .checked_mul(4)
        .filter(|&s| s <= part.len() && s >= HEADER_SIZE)
        .ok_or(ShaderError::Malformed(
            "program size disagrees with part size",
        ))?;
    let part = &part[..size];
    if part.get(8..12) != Some(b"DXIL") {
        return Err(ShaderError::Malformed("missing DXIL magic"));
    }
    let dxil_version = u32_at(part, 12)?;
    Ok((
        DxilHeader {
            kind: ShaderKind::from_raw((version >> 16) as u16),
            shader_model: (((version >> 4) & 0xF) as u8, (version & 0xF) as u8),
            dxil_version,
        },
        part,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAGIC: [u8; 4] = LLVM_BITCODE_MAGIC;

    fn program(kind: u16, prefix: &[u8], bitcode: &[u8], trailer: &[u8]) -> Vec<u8> {
        let start = HEADER_SIZE + prefix.len();
        let total = (start + bitcode.len() + trailer.len()).next_multiple_of(4);
        let mut part = vec![0u8; total];
        let version = (u32::from(kind) << 16) | 0x60;
        part[0..4].copy_from_slice(&version.to_le_bytes());
        let dwords = (part.len() / 4) as u32;
        part[4..8].copy_from_slice(&dwords.to_le_bytes());
        part[8..12].copy_from_slice(b"DXIL");
        part[12..16].copy_from_slice(&16u32.to_le_bytes());
        part[16..20].copy_from_slice(&((start - 8) as u32).to_le_bytes());
        part[20..24].copy_from_slice(&(bitcode.len() as u32).to_le_bytes());
        part[HEADER_SIZE..start].copy_from_slice(prefix);
        part[start..start + bitcode.len()].copy_from_slice(bitcode);
        let tail = start + bitcode.len();
        part[tail..tail + trailer.len()].copy_from_slice(trailer);
        part
    }

    #[test]
    fn header_accepts_stripped_bitcode() {
        for kind in [0, 1, 5, 13] {
            let part = program(kind, &[], &[], &[]);
            let header = DxilProgram::header(&part).unwrap();
            assert_eq!(header.kind, ShaderKind::from_raw(kind));
            assert_eq!(header.shader_model, (6, 0));
            assert_eq!(header.dxil_version, 16);
            assert_eq!(
                DxilProgram::parse(&part).unwrap_err(),
                ShaderError::Malformed("bitcode lacks LLVM magic")
            );
        }
    }

    #[test]
    fn standard_and_xbox_layouts_extract_the_exact_bitcode() {
        let bitcode = [MAGIC.as_slice(), &[1, 2, 3, 4]].concat();
        let standard = program(1, &[], &bitcode, &[]);
        let parsed = DxilProgram::parse(&standard).unwrap();
        assert_eq!(parsed.kind, ShaderKind::Vertex);
        assert_eq!(parsed.bitcode, bitcode);
        assert!(parsed.prefix.is_empty());
        assert!(parsed.trailer.is_empty());
        assert!(parsed.is_standard_layout());

        let xbox = program(0, b"XDAT", &bitcode, b"xbop");
        let parsed = DxilProgram::parse(&xbox).unwrap();
        assert_eq!(parsed.kind, ShaderKind::Pixel);
        assert_eq!(parsed.bitcode, bitcode);
        assert_eq!(parsed.prefix, b"XDAT");
        assert_eq!(parsed.trailer, b"xbop");
        assert!(!parsed.is_standard_layout());
        assert_eq!(
            parsed.xbox_extras(),
            XboxExtras {
                xdat: true,
                xbop: true
            }
        );
    }

    #[test]
    fn invalid_bitcode_ranges_and_header_errors_are_kept_distinct() {
        let mut part = program(1, &[], &[MAGIC, [0; 4]].concat(), &[]);
        part[16..20].copy_from_slice(&8u32.to_le_bytes());
        assert_eq!(
            DxilProgram::parse(&part).unwrap_err(),
            ShaderError::Malformed("bitcode offset too small")
        );
        part[16..20].copy_from_slice(&16u32.to_le_bytes());
        part[20..24].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(
            DxilProgram::parse(&part).unwrap_err(),
            ShaderError::Malformed("bitcode out of bounds")
        );
        part[20..24].copy_from_slice(&3u32.to_le_bytes());
        assert_eq!(
            DxilProgram::parse(&part).unwrap_err(),
            ShaderError::Malformed("bitcode lacks LLVM magic")
        );
        let mut bad_magic = program(1, &[], &[0; 4], &[]);
        assert_eq!(
            DxilProgram::parse(&bad_magic).unwrap_err(),
            ShaderError::Malformed("bitcode lacks LLVM magic")
        );
        bad_magic[8..12].copy_from_slice(b"DXIB");
        assert_eq!(
            DxilProgram::header(&bad_magic).unwrap_err(),
            ShaderError::Malformed("missing DXIL magic")
        );
        assert_eq!(
            DxilProgram::header(&[0; 8]).unwrap_err(),
            ShaderError::Malformed("program size disagrees with part size")
        );
        assert_eq!(
            DxilProgram::header(&[]).unwrap_err(),
            ShaderError::Malformed("truncated")
        );
    }
}
