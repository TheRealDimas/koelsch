//! RTX Memory Utility (RTXMU) style acceleration-structure packing policy.
//!
//! D3D12 requires acceleration structures to be aligned to 64 KiB in their own
//! committed resources, so small BLASes can waste most of every allocation.
//! The layer's prebuilt-structure slabs use this module's policy: shared 64 MiB
//! slabs on 256-byte boundaries when enabled, plus a minimum post-build
//! compaction budget. Only enabled on NVIDIA hosts (`LARP_RTXMU=0` turns it
//! off). No NVIDIA source or binary is bundled: this is the layer's own
//! allocator.

use std::sync::OnceLock;

/// Shared slab size for small BLAS structures (64 MiB, as RTXMU recommends for
/// 8-12 GB cards).
pub const HEAP_BYTES: u64 = 64 << 20;
/// D3D12 acceleration-structure alignment inside a slab.
pub const ALIGNMENT: u64 = 256;

/// Whether RTXMU slab packing is active for this host.
pub fn enabled() -> bool {
    if !crate::nvidia::on_nvidia() {
        return false;
    }
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        let on = match std::env::var("LARP_RTXMU").ok().as_deref().map(str::trim) {
            Some(v) if matches!(v.to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no") => false,
            _ => true,
        };
        if on {
            tracing::info!(
                slab_mib = HEAP_BYTES >> 20,
                alignment = ALIGNMENT,
                "RTXMU: small BLAS structures pack into shared 64 MiB slabs on 256-byte boundaries"
            );
        }
        on
    })
}

/// Slab size for prebuilt structures: shared 64 MiB slabs when RTXMU is on,
/// otherwise the layer's existing fixed 4 MiB slabs.
pub fn slab_bytes(default: u64) -> u64 {
    if enabled() { HEAP_BYTES } else { default }
}

/// At most this many structures are compacted in one pass. RTXMU keeps a
/// small steady budget so post-build compaction never starves frame work.
pub fn compaction_budget(default: usize) -> usize {
    if enabled() { default.max(96) } else { default }
}

/// A new shared slab was made for the given size.
pub fn note_heap(bytes: u64) {
    if enabled() {
        tracing::debug!(bytes, "RTXMU: shared structure slab made");
    }
}
