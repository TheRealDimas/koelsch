//! General-profile compatibility switches.
//!
//! The reference title keeps its exact historical behavior. New engines
//! (Unreal Engine 5, Frostbite, Unity and custom titles) opt into the general
//! profile when `larp run` or prewarm selects it from the title scope.

use std::sync::atomic::{AtomicBool, Ordering};

static GENERAL_PROFILE: AtomicBool = AtomicBool::new(false);

/// Sets whether the current process uses the general multi-engine profile.
/// Defaults to `false` so reference-title behavior and all shader
/// replacements stay unchanged.
pub fn set_general_profile(enabled: bool) {
    GENERAL_PROFILE.store(enabled, Ordering::Release);
}

/// Whether the general multi-engine profile is active.
pub fn general_profile() -> bool {
    GENERAL_PROFILE.load(Ordering::Acquire)
}

/// Extracts the exact unsupported opcode from a translator error message.
///
/// `ShaderError::Unsupported` renders as
/// `GFX10 code at 0x...: <what> is not supported`.
pub fn unsupported_opcode(error: &str) -> Option<String> {
    let rest = error.strip_prefix("GFX10 code at ")?;
    let (_offset, what) = rest.split_once(": ")?;
    let what = what.strip_suffix(" is not supported")?;
    Some(what.to_owned())
}

/// Extracts an unsupported opcode or unsupported stage from any translator
/// error, for clean skip/fallback logging.
pub fn unsupported_detail(error: &str) -> Option<String> {
    if let Some(what) = unsupported_opcode(error) {
        return Some(what);
    }
    if error.contains("without a vertex, pixel, compute or mesh program") {
        return Some("geometry/amplification stage".to_owned());
    }
    None
}

/// Whether a translator error is an unsupported-shader refusal that prewarm
/// records as skipped instead of a failed shader.
pub fn translation_unsupported(error: &str) -> bool {
    unsupported_detail(error).is_some() || error.starts_with("unsupported opcode: ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_exact_unsupported_opcode() {
        let error = "GFX10 code at 0x1a4: v_round_f64 is not supported";
        assert_eq!(unsupported_opcode(error).as_deref(), Some("v_round_f64"));
        assert_eq!(unsupported_detail(error).as_deref(), Some("v_round_f64"));
        assert_eq!(unsupported_detail("bytes: truncated"), None);
        assert_eq!(
            unsupported_detail("a container without a vertex, pixel, compute or mesh program")
                .as_deref(),
            Some("geometry/amplification stage")
        );
    }

    #[test]
    fn separates_unsupported_refusals_from_hard_errors() {
        assert!(translation_unsupported(
            "GFX10 code at 0x1a4: v_round_f64 is not supported"
        ));
        assert!(translation_unsupported(
            "GFX10 code at 0x0: a descriptor read only as data is not supported"
        ));
        assert!(translation_unsupported(
            "unsupported opcode: a container without a vertex, pixel, compute or mesh program"
        ));
        assert!(!translation_unsupported(
            "malformed shader: bitcode lacks LLVM magic"
        ));
    }
}
