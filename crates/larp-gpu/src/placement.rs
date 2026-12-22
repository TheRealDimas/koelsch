//! Unified placement classifier for host-side resource ranges.
//!
//! The classifier is a pure policy step. Host allocation code asks it which
//! memory a range should use, then tries that placement and falls back to the
//! standard path (`shadow` / `objdirect`) when the host refuses it.
//!
//! - CPU-write / GPU-read ranges use `D3D12_HEAP_TYPE_GPU_UPLOAD` only when
//!   `GPUUploadHeapSupported` is true and ReBAR/SAM is active. Otherwise they
//!   stay in standard upload rings.
//! - GPU-write / CPU-read ranges try `OpenExistingHeapFromAddress1` when the
//!   device exposes it and a compatible existing range is supplied. Fresh
//!   allocations stay in write-back system RAM, so CPU reads do not cross the
//!   PCIe BAR.

/// How the title will use the bytes of a page or range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Access {
    /// The CPU fills the bytes and the GPU reads them.
    CpuWriteGpuRead,
    /// The GPU writes the bytes and the CPU reads them.
    GpuWriteCpuRead,
}

/// Host capabilities that constrain placement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Caps {
    /// `D3D12_FEATURE_DATA_D3D12_OPTIONS16::GPUUploadHeapSupported`.
    pub(crate) gpu_upload_heap: bool,
    /// Large BAR / ReBAR / Smart Access Memory is active for the card.
    pub(crate) rebar_active: bool,
    /// The device exposes `ID3D12Device13::OpenExistingHeapFromAddress1`.
    pub(crate) open_existing_heap: bool,
}

/// Where a range should be placed, or that the existing path should handle it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Where {
    /// Device-local `GPU_UPLOAD` heap, mapped by the CPU.
    GpuUploadHeap,
    /// Standard `D3D12_HEAP_TYPE_UPLOAD` ring.
    StandardUploadHeap,
    /// A placed resource over an existing system-memory range.
    OpenExistingHeap,
    /// Write-back system RAM that both the CPU and GPU access.
    WriteBackSystemRam,
    /// Keep the existing `shadow` / `objdirect` placement path.
    Fallback,
}

/// Classifies one page or range of `bytes` with `access`.
pub(crate) fn classify_range(bytes: u64, access: Access, caps: Caps) -> Where {
    if bytes == 0 {
        return Where::Fallback;
    }
    classify(access, caps)
}

/// Classifies a range without a length check.
pub(crate) fn classify(access: Access, caps: Caps) -> Where {
    match access {
        Access::CpuWriteGpuRead => {
            if caps.gpu_upload_heap && caps.rebar_active {
                Where::GpuUploadHeap
            } else {
                Where::StandardUploadHeap
            }
        }
        Access::GpuWriteCpuRead => {
            if caps.open_existing_heap {
                Where::OpenExistingHeap
            } else {
                Where::WriteBackSystemRam
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_write_gpu_read_needs_gpu_upload_and_rebar() {
        let both = Caps { gpu_upload_heap: true, rebar_active: true, open_existing_heap: false };
        assert_eq!(classify(Access::CpuWriteGpuRead, both), Where::GpuUploadHeap);
        assert_eq!(classify_range(4096, Access::CpuWriteGpuRead, both), Where::GpuUploadHeap);

        let no_rebar = Caps { gpu_upload_heap: true, rebar_active: false, open_existing_heap: true };
        assert_eq!(classify(Access::CpuWriteGpuRead, no_rebar), Where::StandardUploadHeap);

        let no_upload = Caps { gpu_upload_heap: false, rebar_active: true, open_existing_heap: true };
        assert_eq!(classify(Access::CpuWriteGpuRead, no_upload), Where::StandardUploadHeap);
    }

    #[test]
    fn gpu_write_cpu_read_tries_existing_heap_else_write_back_ram() {
        let with_heap = Caps { gpu_upload_heap: true, rebar_active: true, open_existing_heap: true };
        assert_eq!(classify(Access::GpuWriteCpuRead, with_heap), Where::OpenExistingHeap);
        assert_eq!(
            classify_range(64 << 10, Access::GpuWriteCpuRead, with_heap),
            Where::OpenExistingHeap
        );

        let none = Caps { gpu_upload_heap: false, rebar_active: false, open_existing_heap: false };
        assert_eq!(classify(Access::GpuWriteCpuRead, none), Where::WriteBackSystemRam);
        let no_heap = Caps { gpu_upload_heap: true, rebar_active: true, open_existing_heap: false };
        assert_eq!(classify(Access::GpuWriteCpuRead, no_heap), Where::WriteBackSystemRam);
    }

    #[test]
    fn empty_ranges_keep_the_fallback() {
        let all = Caps { gpu_upload_heap: true, rebar_active: true, open_existing_heap: true };
        assert_eq!(classify_range(0, Access::CpuWriteGpuRead, all), Where::Fallback);
        assert_eq!(classify_range(0, Access::GpuWriteCpuRead, all), Where::Fallback);
    }
}
