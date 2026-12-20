import { icons } from './controls'
import { setNotice } from './feedback'
import { proDetail, seriesXDetail } from './graphics-presets'
import { t } from './i18n'
import {
  OPTIMIZER_LAUNCH_FLAGS, OPTIMIZER_MANAGED_SETTINGS, classifyHardware, markOptimizerCustom,
  optimizerState,
} from './optimizer-core'
import { flushSettingWrites, forkDefaultProfile, saveConfig } from './persistence'
import { editProfile, profileEditBlocked, runProfileAction } from './profiles'
import { compactGpuName, el, isNvidiaGpu, replaceContent, tx } from './render'
import { isIntelArc } from './runtimePlan'
import { state } from './state'
import type { Hardware, LaunchOptions, OptimizerState, OptimizerTier, Values } from './types'
import { esc } from './ui'
import { currentFit } from './vram-fit'
import { views } from './views'
import './auto-optimizer.css'

export interface TierPlan {
  settings: Values
  launch: Partial<LaunchOptions>
  /** Null keeps Auto: the runtime picks the 38/52/62% tier cap from DXGI budget. */
  prewarmVramPercent: number | null
  /** Null keeps Auto: the runtime stages RAM from 6 GiB free on 12 GB+ tiers. */
  ramTextureStaging: boolean | null
}

type OptimizerUndo = {
  profile: string
  dataDir: string
  launch: LaunchOptions
  values: Values
  optimizer: OptimizerState
  after?: string
}

let optimizerUndo: OptimizerUndo | undefined

function optimizerSignature(): string {
  const values = Object.fromEntries(
    OPTIMIZER_MANAGED_SETTINGS.map(key => [key, state.values[key] ?? 'default']),
  )
  return JSON.stringify([
    state.config.activeProfile,
    state.config.paths.dataDir,
    state.config.launch,
    values,
    optimizerState(),
  ])
}

const TIERS: OptimizerTier[] = ['low', 'mid', 'high']

function tierLabel(tier: OptimizerTier | ''): string {
  switch (tier) {
    case 'low': return t('Low-End')
    case 'mid': return t('Mid-End')
    case 'high': return t('High-End')
    default: return t('Auto')
  }
}

function isNvidia(hw?: Hardware): boolean {
  if (hw?.vendorId === 0x10de) return true
  if (hw?.vendorId != null) return false
  return isNvidiaGpu()
}

function isIntel(hw?: Hardware): boolean {
  if (hw?.vendorId != null && hw.vendorId !== 0x8086) return false
  return isIntelArc(hw)
}

export function buildTierPlan(tier: OptimizerTier, hw: Hardware | undefined = state.hardware): TierPlan {
  const nvidia = isNvidia(hw)
  const intel = isIntel(hw)
  const provider = nvidia ? 'dlss' : intel ? 'xess' : 'fsr'
  const settings: Values = {}
  for (const key of OPTIMIZER_MANAGED_SETTINGS) settings[key] = 'default'
  const launch: Record<string, unknown> = {}
  for (const flag of OPTIMIZER_LAUNCH_FLAGS) launch[flag] = false
  launch.handheldMode = false

  // A fast GPU with 8 GB or less gets a hard budget cap so high textures
  // cannot exhaust DedicatedVideoMemory and crash the driver.
  const safeLimit = classifyHardware(hw).vramSafeLimitBytes
  launch.cardBudget = safeLimit && (tier === 'low' || intel) ? Math.floor(safeLimit / (1024 * 1024)) : null

  // Shared upscaling defaults: Quality upscaling with 2x frame generation.
  settings.upscaler = provider
  settings.frame_generator = provider
  settings.frame_generation = '2x'
  settings.upscaler_mode = 'quality'
  settings.texture_detail = 'full'

  // Tier caps (38/52/62%) and the 6 GiB RAM staging threshold belong to the
  // runtime, which reads the live DXGI budget and free RAM. Leaving both null
  // keeps Auto behavior instead of exporting the old fixed 35/40% overrides.
  const prewarmVramPercent = null
  const ramTextureStaging = null

  if (tier === 'low') {
    launch.console = 'series-s'
    settings.upscaler_mode = 'quality'
    settings.draw_scale = '70%'
    settings.crowd_density = '50%'
    settings.traffic_density = '50%'
    settings.texture_streaming_speed = 'balanced'
    settings.vrs_enabled = 'on'
    if (nvidia) {
      launch.nvidiaNtc = true
      launch.nvidiaVirtualMemoryAliasing = true
      launch.nvidiaVrsTier2 = true
      settings.reflex = 'on'
    } else if (intel) {
      launch.intelXessAiUpscaling = true
      launch.intelXessMultiFrameGeneration = true
      launch.intelXeLowLatency = true
      launch.intelIgclRebarOptimization = true
      launch.intelXeWaveSimdScheduling = true
      launch.intelVrsTier2ExecuteIndirect = true
      settings.reflex = 'default'
    } else {
      launch.amdRayDenoiserVrs = true
      launch.amdAgsDepthBoundsSam = true
      settings.reflex = 'default'
    }
  } else if (tier === 'mid') {
    launch.console = 'series-x'
    Object.assign(settings, seriesXDetail)
    settings.draw_scale = '80%'
    settings.crowd_density = '75%'
    settings.traffic_density = '75%'
    settings.texture_streaming_speed = 'fast / ssd'
    launch.dstorageCacheGb = 8
    if (nvidia) {
      launch.nvidiaSer = true
      launch.nvidiaRtxIo = true
      launch.nvidiaNtc = true
      settings.reflex = 'boost'
      settings.neural_rendering = 'on'
    } else if (intel) {
      launch.intelXessAiUpscaling = true
      launch.intelXessMultiFrameGeneration = true
      launch.intelXeLowLatency = true
      launch.intelIgclRebarOptimization = true
      launch.intelXeWaveSimdScheduling = true
      launch.intelVrsTier2ExecuteIndirect = true
      launch.intelDstorageXeDecompression = true
      settings.reflex = 'default'
    } else {
      launch.amdFsrFrameGen = true
      launch.amdAgsWave64 = true
      launch.amdAntiLag2 = true
      launch.amdAgsDepthBoundsSam = true
      settings.reflex = 'default'
    }
  } else {
    launch.console = 'series-x'
    Object.assign(settings, proDetail)
    settings.lighting_quality = 'ultra'
    settings.draw_scale = '100%'
    settings.crowd_density = '100%'
    settings.traffic_density = '100%'
    const rebar = nvidia || intel ? hw?.rebarActive === true : hw?.samActive === true
    settings.texture_streaming_speed = hw?.gameDriveType === 'nvme-ssd' && rebar
      ? 'ultra / nvme + rebar'
      : 'fast / ssd'
    launch.dstorageCacheGb = 16
    if (nvidia) {
      settings.ray_reconstruction = 'on'
      settings.reflex = 'boost'
      launch.nvidiaMegaGeometry = true
      launch.nvidiaOmmDmm = true
      launch.nvidiaWorkGraphs = true
      launch.nvidiaRtxIo = true
      launch.nvidiaSer = true
      launch.nvidiaNtc = true
      launch.nvidiaDirectQueuePso = true
      launch.nvidiaDrsAutoTuning = true
      launch.nvidiaRebarHeapTuning = hw?.rebarActive === true
    } else if (intel) {
      settings.ray_reconstruction = 'default'
      settings.reflex = 'default'
      launch.intelXessAiUpscaling = true
      launch.intelXessMultiFrameGeneration = true
      launch.intelXeLowLatency = true
      launch.intelIgclRebarOptimization = true
      launch.intelXeWaveSimdScheduling = true
      launch.intelVrsTier2ExecuteIndirect = true
      launch.intelDstorageXeDecompression = true
      settings.frame_generation = '4x'
    } else {
      launch.amdFsrFrameGen = true
      launch.amdAntiLag2 = true
      launch.amdRayDenoiserVrs = true
      launch.amdAgsWave64 = true
      launch.amdAgsDepthBoundsSam = true
      settings.reflex = 'default'
    }
  }
  // Dedicated CPU topology / SIMD flags follow the detected processor on all tiers.
  launch.amdX3dPinning = hw?.cpuVendor === 'amd' && (hw?.cpuZen ?? 0) >= 3
  launch.amdZenAvx512 = hw?.cpuVendor === 'amd' && hw?.cpuAvx512 === true
  launch.intelHybridIsolation = hw?.cpuVendor === 'intel' && hw?.cpuHybrid === true
  launch.cpuBoostTimerLock = true
  return {
    settings,
    launch: launch as Partial<LaunchOptions>,
    prewarmVramPercent,
    ramTextureStaging,
  }
}

function driveLabel(kind?: string): string {
  switch (kind) {
    case 'nvme-ssd': return t('NVMe SSD')
    case 'sata-ssd': return t('SATA SSD')
    case 'ssd': return t('SSD')
    case 'hdd': return t('HDD')
    default: return ''
  }
}

export function hardwareReadout(hw?: Hardware): string {
  const tier = classifyHardware(hw).tier
  const parts: string[] = [t('Detected: {0} PC', tierLabel(tier))]
  if (hw?.gpu) {
    const name = compactGpuName(hw.gpu)
    if (hw.vramBytes) parts.push(t('{0} ({1} GB VRAM)', name, (hw.vramBytes / 2 ** 30).toFixed(1)))
    else parts.push(name)
  } else if (hw?.vramBytes) {
    parts.push(t('{0} GB VRAM', (hw.vramBytes / 2 ** 30).toFixed(1)))
  }
  if (hw?.physicalCores) parts.push(t('{0} Physical Cores', hw.physicalCores))
  else if (hw?.logicalCores) parts.push(t('{0} threads', hw.logicalCores))
  if (hw?.memoryBytes) parts.push(t('{0} GB RAM', Math.round(hw.memoryBytes / 2 ** 30)))
  const gameDrive = driveLabel(hw?.gameDriveType)
  const cacheDrive = driveLabel(hw?.cacheDriveType)
  if (gameDrive && cacheDrive && gameDrive !== cacheDrive) parts.push(t('{0} + {1}', gameDrive, cacheDrive))
  else if (gameDrive || cacheDrive) parts.push(gameDrive || cacheDrive)
  const amd = hw?.vendorId === 0x1002 || hw?.samActive != null
  if (amd) {
    parts.push(hw?.samActive === true ? t('SAM Active') : hw?.samActive === false ? t('SAM Off') : t('SAM Unknown'))
  } else {
    parts.push(hw?.rebarActive === true ? t('ReBAR Active') : hw?.rebarActive === false ? t('ReBAR Off') : t('ReBAR Unknown'))
  }
  if (hw?.raytracingTier && hw.raytracingTier !== '0') parts.push(t('DirectX Raytracing {0}', hw.raytracingTier))
  if (hw?.enhancedBarriers) parts.push(t('Enhanced Barriers'))
  return parts.join(' · ')
}

function tierSummary(tier: OptimizerTier, hw: Hardware | undefined = state.hardware): string {
  if (isIntel(hw)) {
    switch (tier) {
      case 'low':
        return t('Series S look with XeSS upscaling and 2x frame generation, XeLL, IGCL Resizable BAR tuning, Balanced texture streaming, and automatic VRAM prewarm (38/52/62%) and RAM staging.')
      case 'mid':
        return t('Series X look with the Balanced preset and XeSS upscaling, XeSS Multi-Frame Generation, XeLL, IGCL Resizable BAR optimization, Fast / SSD texture streaming, and automatic VRAM prewarm (38/52/62%) and RAM staging.')
      default:
        return t('PS5 Pro detail with XeSS upscaling and 4x Multi-Frame Generation, XeLL, IGCL Resizable BAR heap tuning, hardware VRS Tier 2, DirectStorage Xe decompression, High lighting, Ultra texture streaming, and automatic VRAM prewarm (38/52/62%) and RAM staging.')
    }
  }
  switch (tier) {
    case 'low':
      return t('Series S look with Quality upscaling and 2x frame generation, vendor memory aliasing, Balanced texture streaming, and automatic VRAM prewarm (38/52/62%) and RAM staging.')
    case 'mid':
      return t('Series X look with the Balanced preset and Quality upscaling, NVIDIA Reflex or AMD Anti-Lag 2, SER or AGS Wave64, RTX IO or DirectStorage, Fast / SSD texture streaming, and automatic VRAM prewarm (38/52/62%) and RAM staging.')
    default:
      return t('PS5 Pro detail with Ray Reconstruction or the FidelityFX Ray Denoiser, RTX Mega Geometry, OMM/DMM and Work Graphs, High lighting, Ultra texture streaming, and automatic VRAM prewarm (38/52/62%) and RAM staging.')
  }
}

function summaryText(): string {
  const opt = optimizerState()
  if (opt.mode === 'custom') {
    const base = (opt.baseTier || classifyHardware(state.hardware).tier) as OptimizerTier
    return t('Custom settings based on {0}. Edit any setting; your changes are saved and are never overwritten on restart.', tierLabel(base))
  }
  if (opt.mode === 'low' || opt.mode === 'mid' || opt.mode === 'high') return tierSummary(opt.mode)
  const detected = classifyHardware(state.hardware).tier
  return t('No optimizer settings applied yet. The detected tier is {0}: {1}', tierLabel(detected), tierSummary(detected, state.hardware))
}

function badgeText(): string {
  const opt = optimizerState()
  if (opt.mode === 'custom') {
    const base = (opt.baseTier || classifyHardware(state.hardware).tier) as OptimizerTier
    return t('Custom (Modified from {0})', tierLabel(base))
  }
  if (opt.mode === 'low' || opt.mode === 'mid' || opt.mode === 'high') return tierLabel(opt.mode)
  return t('Not applied')
}

function customProfileName(): string {
  const opt = optimizerState()
  return opt.customName ?? (state.config.activeProfile !== 'Default' ? state.config.activeProfile : '')
}

function profileNameInput(): string {
  return el<HTMLInputElement>('optimizer-profile-name')?.value.trim() ?? ''
}

export function canUndoOptimizer(): boolean {
  if (!optimizerUndo ||
    optimizerUndo.profile !== state.config.activeProfile ||
    optimizerUndo.dataDir !== state.config.paths.dataDir) return false
  if (optimizerUndo.after !== optimizerSignature()) {
    optimizerUndo = undefined
    return false
  }
  return true
}

export function renderSafetyMeter(): string {
  const fit = currentFit()
  const exactGb = state.hardware?.vramBytes ? state.hardware.vramBytes / 2 ** 30 : fit.total_vram_gb
  if (!fit.budget_gb || fit.budget_gb <= 0 || !exactGb || exactGb <= 0) {
    return `<div class="optimizer-meter" role="status">
      <div class="optimizer-meter-head"><strong>${tx('VRAM & Stability Safety Meter')}</strong></div>
      <p class="optimizer-meter-detail">${tx('VRAM estimate is available after hardware detection.')}</p>
    </div>`
  }
  const opt = optimizerState()
  const overExact = fit.estimated_gb > exactGb
  const verdictKey = fit.verdict === 'over' || overExact
    ? 'Risk · exceeds safe VRAM budget'
    : fit.verdict === 'tight' ? 'Caution · tight fit' : 'Stable · fits safely'
  const stateClass = fit.verdict === 'over' || overExact ? 'over' : fit.verdict
  const percent = Math.max(0, Math.min(100, Math.round(100 * fit.estimated_gb / exactGb)))
  const prewarm = opt.prewarmVramPercent != null
    ? t('Prewarm cap {0}% VRAM', opt.prewarmVramPercent) : t('Prewarm cap Auto')
  const staging = opt.ramTextureStaging === true ? t('RAM staging On')
    : opt.ramTextureStaging === false ? t('RAM staging Off') : t('RAM staging Auto')
  const detail = t('Estimated {0} GB of {1} GB safe budget · {2} GB exact DedicatedVideoMemory', fit.estimated_gb.toFixed(1), fit.budget_gb.toFixed(1), exactGb.toFixed(1))
  return `<div class="optimizer-meter ${stateClass}" role="status" aria-label="${tx('VRAM & Stability Safety Meter')}">
    <div class="optimizer-meter-head">
      <strong>${tx('VRAM & Stability Safety Meter')}</strong>
      <span class="optimizer-meter-verdict">${esc(t(verdictKey))}</span>
    </div>
    <div class="optimizer-meter-track" aria-hidden="true"><div class="optimizer-meter-fill" style="width:${percent}%"></div></div>
    <p class="optimizer-meter-detail">${esc(detail)}</p>
    <p class="optimizer-meter-detail">${esc(prewarm + ' · ' + staging)}</p>
  </div>`
}

export function renderOptimizerCard(): string {
  const opt = optimizerState()
  const recommended = classifyHardware(state.hardware).tier
  const activeTier = opt.mode === 'low' || opt.mode === 'mid' || opt.mode === 'high' ? opt.mode : null
  const badgeClass = opt.mode === 'custom' ? 'custom' : activeTier ? 'tier' : ''
  const tiers = TIERS.map(id => `<button type="button" class="seg-btn" role="radio"
      data-action="optimizer-tier" data-tier="${id}"
      aria-checked="${activeTier === id || (!opt.mode && recommended === id)}">${tx(tierLabel(id))}</button>`).join('')
  const customButton = `<button type="button" class="seg-btn" role="radio"
    data-action="optimizer-custom" aria-checked="${opt.mode === 'custom'}">${tx('Custom')}</button>`
  const undoDisabled = canUndoOptimizer() ? '' : ' disabled'
  const inputValue = customProfileName()
  const prewarm = opt.prewarmVramPercent
  const prewarmLabel = prewarm != null
    ? t('Prewarm cap {0}% VRAM', prewarm) : t('Prewarm cap Auto')
  const prewarmButtons = [30, 38, 52, 62].map(value => `<button type="button" class="seg-btn" role="radio"
    aria-checked="${prewarm === value}" data-action="optimizer-prewarm" data-percent="${value}"
    title="${tx('Prewarm cap {0}% VRAM', value)}" aria-label="${tx('Prewarm cap {0}% VRAM', value)}">${value}%</button>`).join('')
  const staging = opt.ramTextureStaging
  const stagingLabel = staging === true ? t('RAM staging On')
    : staging === false ? t('RAM staging Off') : t('RAM staging Auto')
  const stagingButtons = [
    { value: 'auto', on: staging == null, label: 'RAM staging Auto' },
    { value: 'on', on: staging === true, label: 'RAM staging On' },
    { value: 'off', on: staging === false, label: 'RAM staging Off' },
  ].map(option => `<button type="button" class="seg-btn" role="radio"
    aria-checked="${option.on}" data-action="optimizer-staging" data-staging="${option.value}">${tx(option.label)}</button>`).join('')
  const rebarWarning = isIntel(state.hardware) && state.hardware?.rebarActive === false
    ? `<p class="optimizer-warning" role="alert">${tx('Intel Arc Resizable BAR is off. Enable Resizable BAR in BIOS or Intel Graphics Software for full Arc performance.')}</p>`
    : ''
  return `<section class="quick-card auto-optimizer-card" aria-label="${tx('Auto-Optimize & Profiles')}">
    <div class="section-head">
      <h2 class="section-title">${tx('Auto-Optimize & Profiles')}</h2>
      <span class="optimizer-badge ${badgeClass}">${esc(badgeText())}</span>
    </div>
    <p class="optimizer-readout">${esc(hardwareReadout(state.hardware))}</p>
    ${rebarWarning}
    <div class="segmented optimizer-tiers" role="radiogroup" aria-label="${tx('Optimizer tier')}">${tiers}${customButton}</div>
    <p class="optimizer-summary">${esc(summaryText())}</p>
    <div class="optimizer-actions">
      <button type="button" class="btn sm primary" data-action="optimizer-apply">${tx('Apply Optimal Settings')}</button>
      <button type="button" class="btn sm" data-action="optimizer-custom">${tx('Create Custom Profile')}</button>
      <button type="button" class="btn sm ghost" data-action="optimizer-undo"${undoDisabled}>${tx('Undo')}</button>
    </div>
    <div class="optimizer-custom-row">
      <input class="input" id="optimizer-profile-name" maxlength="40" autocomplete="off" dir="auto"
        value="${esc(inputValue)}" placeholder="${tx('Custom profile name')}" aria-label="${tx('Profile name')}">
      <button type="button" class="btn sm" data-action="optimizer-save">${tx('Save')}</button>
      <button type="button" class="btn sm" data-action="optimizer-rename">${tx('Rename')}</button>
      <button type="button" class="btn sm" data-action="optimizer-duplicate">${tx('Duplicate')}${icons.copy}</button>
      <button type="button" class="btn sm" data-action="optimizer-import">${tx('Import')}${icons.download}</button>
      <button type="button" class="btn sm" data-action="optimizer-export">${tx('Export')}${icons.upload}</button>
    </div>
    <div class="optimizer-custom-controls">
      <div class="optimizer-control">
        <span class="optimizer-control-label">${esc(prewarmLabel)}</span>
        <div class="segmented" role="radiogroup" aria-label="${esc(prewarmLabel)}">${prewarmButtons}</div>
      </div>
      <div class="optimizer-control">
        <span class="optimizer-control-label">${esc(stagingLabel)}</span>
        <div class="segmented" role="radiogroup" aria-label="${esc(stagingLabel)}">${stagingButtons}</div>
      </div>
    </div>
    ${renderSafetyMeter()}
  </section>`
}

export function optimizerCardHost(id: string): string {
  return `<div id="${id}" data-optimizer-host>${renderOptimizerCard()}</div>`
}

export function updateOptimizerCards(): void {
  for (const host of document.querySelectorAll<HTMLElement>('[data-optimizer-host]')) {
    const html = renderOptimizerCard()
    if (host.dataset.optimizerHtml === html) continue
    host.dataset.optimizerHtml = html
    replaceContent(host, html)
  }
}

export async function applyAutoOptimize(tier: OptimizerTier): Promise<void> {
  if (state.hardwarePending || !state.settingsLoaded || state.editingProfile) return
  const plan = buildTierPlan(tier, state.hardware)
  const before: OptimizerUndo = {
    profile: state.config.activeProfile,
    dataDir: state.config.paths.dataDir,
    launch: structuredClone(state.config.launch),
    values: { ...state.values },
    optimizer: structuredClone(optimizerState()),
  }
  if (state.config.activeProfile === 'Default') forkDefaultProfile()
  const flags = state.config.launch as unknown as Record<string, unknown>
  for (const flag of OPTIMIZER_LAUNCH_FLAGS) flags[flag] = false
  Object.assign(state.config.launch, plan.launch)
  for (const [key, value] of Object.entries(plan.settings)) {
    state.pendingSettingWrites[key] = value
    if (value === 'default') delete state.values[key]
    else state.values[key] = value
  }
  state.config.optimizer = {
    mode: tier,
    baseTier: tier,
    prewarmVramPercent: plan.prewarmVramPercent,
    ramTextureStaging: plan.ramTextureStaging,
    customName: null,
  }
  optimizerUndo = { ...before, profile: state.config.activeProfile }
  await Promise.all([saveConfig(t('Auto-Optimize')), flushSettingWrites(t('Auto-Optimize'))])
  if (optimizerUndo) optimizerUndo.after = optimizerSignature()
  views.refreshSettingsViewPreservingFocus()
  updateOptimizerCards()
}

export async function undoAutoOptimize(): Promise<void> {
  const entry = optimizerUndo
  if (!entry || state.editingProfile || !canUndoOptimizer()) return
  state.config.launch = structuredClone(entry.launch)
  for (const key of OPTIMIZER_MANAGED_SETTINGS) {
    const value = entry.values[key] ?? 'default'
    state.pendingSettingWrites[key] = value
    if (value === 'default') delete state.values[key]
    else state.values[key] = value
  }
  state.config.optimizer = structuredClone(entry.optimizer)
  optimizerUndo = undefined
  await Promise.all([saveConfig(t('Undo')), flushSettingWrites(t('Undo'))])
  views.refreshSettingsViewPreservingFocus()
  updateOptimizerCards()
}

export async function enterCustomMode(): Promise<void> {
  if (state.hardwarePending || !state.settingsLoaded || state.editingProfile) return
  const opt = optimizerState()
  if (state.config.activeProfile === 'Default') forkDefaultProfile()
  if (opt.mode === 'low' || opt.mode === 'mid' || opt.mode === 'high') opt.baseTier = opt.mode
  if (!opt.baseTier) opt.baseTier = classifyHardware(state.hardware).tier
  opt.mode = 'custom'
  opt.customName = opt.customName ?? (state.config.activeProfile !== 'Default' ? state.config.activeProfile : null)
  await saveConfig(t('Create Custom Profile'))
  views.refreshSettingsViewPreservingFocus()
  updateOptimizerCards()
  el<HTMLInputElement>('optimizer-profile-name')?.focus({ preventScroll: true })
}

export async function saveCustomProfile(): Promise<void> {
  if (state.hardwarePending || !state.settingsLoaded || profileEditBlocked()) return
  if (state.config.activeProfile === 'Default') {
    const name = profileNameInput() || t('Custom Profile')
    await editProfile({ kind: 'create', name })
  }
  if (state.config.activeProfile === 'Default') return
  const opt = optimizerState()
  opt.mode = 'custom'
  if (!opt.baseTier) opt.baseTier = classifyHardware(state.hardware).tier
  opt.customName = state.config.activeProfile
  await Promise.all([saveConfig(t('Save profile')), flushSettingWrites(t('Save profile'))])
  views.refreshSettingsViewPreservingFocus()
  updateOptimizerCards()
}

export async function renameCustomProfile(): Promise<void> {
  if (state.hardwarePending || !state.settingsLoaded || profileEditBlocked()) return
  const name = profileNameInput()
  if (!name) return
  if (state.config.activeProfile === 'Default') {
    setNotice(t('Save the custom profile first.'), true)
    return
  }
  if (state.config.activeProfile === name) {
    await saveCustomProfile()
    return
  }
  await editProfile({ kind: 'rename', name })
  if (state.config.activeProfile !== name) return
  const opt = optimizerState()
  opt.mode = 'custom'
  if (!opt.baseTier) opt.baseTier = classifyHardware(state.hardware).tier
  opt.customName = name
  await saveConfig(t('Rename profile'))
  views.refreshSettingsViewPreservingFocus()
  updateOptimizerCards()
}

export async function duplicateCustomProfile(): Promise<void> {
  if (state.hardwarePending || !state.settingsLoaded || profileEditBlocked()) return
  if (state.config.activeProfile === 'Default') {
    const name = profileNameInput() || t('Custom Profile')
    await editProfile({ kind: 'create', name })
    if (state.config.activeProfile === 'Default') return
  } else {
    const source = state.config.activeProfile
    await editProfile({ kind: 'duplicate', name: source })
    if (state.config.activeProfile === source) return
  }
  const opt = optimizerState()
  opt.mode = 'custom'
  if (!opt.baseTier) opt.baseTier = classifyHardware(state.hardware).tier
  opt.customName = state.config.activeProfile
  await saveConfig(t('Duplicate profile'))
  views.refreshSettingsViewPreservingFocus()
  updateOptimizerCards()
}

async function setOptimizerPrewarm(percent: number): Promise<void> {
  if (state.hardwarePending || !state.settingsLoaded || state.editingProfile) return
  if (state.config.activeProfile === 'Default') forkDefaultProfile()
  const opt = optimizerState()
  if (opt.mode === 'low' || opt.mode === 'mid' || opt.mode === 'high') markOptimizerCustom()
  opt.mode = 'custom'
  opt.baseTier = opt.baseTier || classifyHardware(state.hardware).tier
  opt.prewarmVramPercent = Math.max(30, Math.min(62, Math.round(percent)))
  await saveConfig(t('Auto-Optimize'))
  views.refreshSettingsViewPreservingFocus()
  updateOptimizerCards()
}

async function setOptimizerStaging(value: boolean | null): Promise<void> {
  if (state.hardwarePending || !state.settingsLoaded || state.editingProfile) return
  if (state.config.activeProfile === 'Default') forkDefaultProfile()
  const opt = optimizerState()
  if (opt.mode === 'low' || opt.mode === 'mid' || opt.mode === 'high') markOptimizerCustom()
  opt.mode = 'custom'
  opt.baseTier = opt.baseTier || classifyHardware(state.hardware).tier
  opt.ramTextureStaging = value
  await saveConfig(t('Auto-Optimize'))
  views.refreshSettingsViewPreservingFocus()
  updateOptimizerCards()
}

export async function runOptimizerAction(name: string, trigger?: HTMLButtonElement): Promise<void> {
  switch (name) {
    case 'optimizer-apply':
      await applyAutoOptimize(classifyHardware(state.hardware).tier)
      break
    case 'optimizer-tier': {
      const tier = trigger?.dataset.tier
      if (tier === 'low' || tier === 'mid' || tier === 'high') await applyAutoOptimize(tier)
      break
    }
    case 'optimizer-custom':
      await enterCustomMode()
      break
    case 'optimizer-undo':
      await undoAutoOptimize()
      break
    case 'optimizer-save':
      await saveCustomProfile()
      break
    case 'optimizer-rename':
      await renameCustomProfile()
      break
    case 'optimizer-duplicate':
      await duplicateCustomProfile()
      break
    case 'optimizer-import':
      await runProfileAction('profile-import')
      views.refreshSettingsViewPreservingFocus()
      updateOptimizerCards()
      break
    case 'optimizer-export':
      await runProfileAction('profile-export')
      break
    case 'optimizer-prewarm': {
      const percent = Number(trigger?.dataset.percent)
      if (Number.isFinite(percent)) await setOptimizerPrewarm(percent)
      break
    }
    case 'optimizer-staging': {
      const value = trigger?.dataset.staging
      if (value === 'auto' || value === 'on' || value === 'off') {
        await setOptimizerStaging(value === 'on' ? true : value === 'off' ? false : null)
      }
      break
    }
  }
}

// Re-export for callers that only import the optimizer module.
export { markOptimizerCustom }
