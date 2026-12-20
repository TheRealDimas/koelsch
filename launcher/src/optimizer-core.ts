import { state } from './state'
import type { Hardware, OptimizerState, OptimizerTier } from './types'
import { views } from './views'

// Launch options owned by the Auto-Optimizer. Switching tiers clears the
// previous tier's vendor flags before the new plan is assigned.
export const OPTIMIZER_LAUNCH_FLAGS = [
  'nvidiaNtc', 'nvidiaRtxIo', 'nvidiaRebarHeapTuning', 'nvidiaWorkGraphs',
  'nvidiaMegaGeometry', 'nvidiaOmmDmm', 'nvidiaSer', 'nvidiaDirectQueuePso',
  'nvidiaDrsAutoTuning', 'nvidiaFastClearDepthBounds', 'nvidiaAsyncPriority',
  'nvidiaVirtualMemoryAliasing', 'nvidiaVrsTier2', 'nvidiaAftermathDiagnostics',
  'nvidiaDeepDvc',
  'amdFsrFrameGen', 'amdAntiLag2', 'amdRayDenoiserVrs', 'amdAgsWave64',
  'amdAgsDepthBoundsSam', 'amdRgdCrashDiagnostics',
  'intelXessAiUpscaling', 'intelXessMultiFrameGeneration', 'intelXeLowLatency',
  'intelIgclRebarOptimization', 'intelXeWaveSimdScheduling',
  'intelVrsTier2ExecuteIndirect', 'intelDstorageXeDecompression',
  'amdX3dPinning', 'amdZenAvx512', 'intelHybridIsolation', 'cpuBoostTimerLock',
] as const

// Every setting the optimizer can write, including the PS5 Pro detail set.
// A tier switch resets all of these before applying the new tier.
export const OPTIMIZER_MANAGED_SETTINGS = [
  'upscaler', 'upscaler_mode', 'frame_generator', 'frame_generation', 'frame_warp',
  'reflex', 'ray_reconstruction', 'neural_rendering', 'draw_scale', 'lod_scale',
  'crowd_density', 'traffic_density', 'texture_detail', 'texture_streaming_speed',
  'lighting_quality', 'lighting_raytracing_quality', 'vrs_enabled', 'async_compute_enabled',
  'bvh_quality', 'rt_directional_shadows', 'rt_lod_light_shadows', 'rt_dynamic_shadows',
  'global_illumination_quality', 'reflection_quality', 'mirror_quality',
  'directional_shadow_quality', 'local_shadow_quality', 'shadow_soft_shadows',
  'directional_screen_space_shadow_quality', 'particle_quality', 'subsurface_scatter_quality',
  'tessellation', 'texture_quality', 'volumetrics_quality', 'water_quality',
  'damage_models_enabled', 'decal_quality', 'decoration_resolution_shift',
  'deepsurface_quality', 'fur_display_quality', 'hair_gpu_memory_budget',
  'hair_simulation_quality', 'texture_streaming_quality', 'ped_max_texture_quality',
  'ped_prop_max_texture_quality', 'pom_quality', 'shadow_alpha_shadow_quality',
  'shadow_alpha_tinted_shadows', 'shadow_grass_shadows', 'shadow_long_shadows',
  'shadow_particle_shadows', 'tree_tessellation_enabled', 'vehicle_max_texture_quality',
  'vehicle_hd_count', 'volumetrics_lighting_quality',
  'volumetrics_raymarch_resolution_unclamped', 'water_lighting_quality',
  'water_simulation_quality', 'water_surface_wave_sim_quality',
  'weapon_max_texture_quality', 'map_msaa', 'timecycle_quality',
] as const

export function defaultOptimizerState(): OptimizerState {
  return { mode: '', baseTier: '', prewarmVramPercent: null, ramTextureStaging: null, customName: null }
}

export function optimizerState(): OptimizerState {
  const current = state.config?.optimizer
  if (!current) {
    if (state.config) state.config.optimizer = defaultOptimizerState()
    return state.config?.optimizer ?? defaultOptimizerState()
  }
  current.mode ??= ''
  current.baseTier ??= ''
  current.prewarmVramPercent ??= null
  current.ramTextureStaging ??= null
  current.customName ??= null
  return current
}

/** Backend telemetry is authoritative. The identical numeric rule is the fallback. */
export function classifyHardware(hw?: Hardware): { tier: OptimizerTier; reason: string; vramSafeLimitBytes: number | null } {
  if (hw?.tier === 'low' || hw?.tier === 'mid' || hw?.tier === 'high') {
    return { tier: hw.tier, reason: hw.tierReason ?? '', vramSafeLimitBytes: hw.vramSafeLimitBytes ?? null }
  }
  const vram = hw?.vramBytes ?? 0
  const cores = hw?.physicalCores ?? hw?.logicalCores ?? 0
  const ram = hw?.memoryBytes ?? 0
  const safeCap = vram > 0 && vram <= 8_590_000_000 ? Math.floor(vram * 0.75) : null
  const intel = hw?.vendorId === 0x8086 || (hw?.vendorId == null && (hw?.arch === 'arc' || /intel.*arc|arc [ab]\d/i.test(hw?.gpu ?? '')))
  if (intel) {
    if (hw?.handheld) return { tier: 'low', reason: 'Handheld or battery-powered APU', vramSafeLimitBytes: safeCap }
    if ((cores > 0 && cores < 6)) return { tier: 'low', reason: 'CPU has fewer than 6 physical cores', vramSafeLimitBytes: safeCap }
    if (ram > 0 && ram < 14 * 2 ** 30) return { tier: 'low', reason: 'System RAM is below 16 GB', vramSafeLimitBytes: safeCap }
    const name = (hw?.gpu ?? '').toLowerCase()
    const namedLow = ['a310', 'a380', 'a580'].some(model => name.includes(model))
    const namedMid = ['a750', 'a770', 'b570', 'b580', 'a570m', 'a730m', 'a770m'].some(model => name.includes(model))
    if (namedLow || (name.includes('arc') && vram > 0 && vram < 10_000_000_000 && !namedMid)) {
      return { tier: 'low', reason: 'Intel Arc entry-level GPU: safe memory limit applied', vramSafeLimitBytes: safeCap }
    }
    if (namedMid) {
      return { tier: 'mid', reason: 'Intel Arc Mid-End GPU: balanced XeSS, XeLL and Resizable BAR profile', vramSafeLimitBytes: safeCap }
    }
    if (vram >= 15_500_000_000) {
      if (hw?.rebarActive === false) return { tier: 'mid', reason: 'Intel Arc Resizable BAR is off: using Mid-End profile', vramSafeLimitBytes: null }
      if (cores >= 8 && ram >= 30 * 2 ** 30 && hw?.gameDriveType !== 'hdd') {
        return { tier: 'high', reason: 'Intel Arc 16 GB+ VRAM with Resizable BAR, 8+ physical cores, 32 GB+ RAM and solid-state storage', vramSafeLimitBytes: null }
      }
      return { tier: 'mid', reason: 'Intel Arc enthusiast GPU limited by CPU, RAM or storage', vramSafeLimitBytes: null }
    }
    if (vram >= 10_000_000_000) return { tier: 'mid', reason: 'Intel Arc GPU with 10 GB+ VRAM: balanced profile', vramSafeLimitBytes: safeCap }
    return { tier: 'low', reason: 'Intel Arc GPU with less than 10 GB VRAM: safe memory limit applied', vramSafeLimitBytes: safeCap }
  }
  if (hw?.handheld) return { tier: 'low', reason: 'Handheld or battery-powered APU', vramSafeLimitBytes: safeCap }
  if (safeCap != null) return { tier: 'low', reason: '8 GB VRAM bottleneck: safe memory limit applied', vramSafeLimitBytes: safeCap }
  if (cores > 0 && cores < 6) return { tier: 'low', reason: 'CPU has fewer than 6 physical cores', vramSafeLimitBytes: null }
  if (ram > 0 && ram < 14 * 2 ** 30) return { tier: 'low', reason: 'System RAM is below 16 GB', vramSafeLimitBytes: null }
  if (vram >= 15_500_000_000 && cores >= 8 && ram >= 30 * 2 ** 30 && hw?.gameDriveType !== 'hdd') {
    return { tier: 'high', reason: '16 GB+ VRAM, 8+ physical cores, 32 GB+ RAM and solid-state storage', vramSafeLimitBytes: null }
  }
  return { tier: 'mid', reason: 'Balanced GPU, CPU and memory profile', vramSafeLimitBytes: null }
}

/** Switch an applied tier to Custom the moment the user edits any setting. */
export function markOptimizerCustom(): boolean {
  const optimizer = state.config?.optimizer
  if (!optimizer || !['low', 'mid', 'high'].includes(optimizer.mode)) return false
  optimizer.baseTier = optimizer.mode as OptimizerTier
  optimizer.mode = 'custom'
  optimizer.customName = optimizer.customName ?? null
  try { views?.updateOptimizerCards?.() } catch { /* view not mounted yet */ }
  return true
}
