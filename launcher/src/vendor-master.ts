import { launchFields } from './controls'
import { applyWithUndo, presetHistory } from './graphics-presets'
import { t } from './i18n'
import { vendor } from './runtimePlan'
import { state } from './state'
import type { LaunchOptions } from './types'
import { esc } from './ui'

export type VendorTab = 'nvidia' | 'amd' | 'intel'
export type VendorMasterState = 'on' | 'mixed' | 'off'

export interface VendorFeatureMeta {
  key: keyof LaunchOptions
  runtime?: readonly string[]
}

export interface VendorMasterMeta {
  tab: VendorTab
  label: string
  description: string
}

// Optional runtime packages that unlock a vendor feature. A feature with no
// entry is hardware-only. Each list accepts any verified package in the list.
const RUNTIME_DEPENDENCIES: Partial<Record<keyof LaunchOptions, readonly string[]>> = {
  nvidiaNtc: ['ntc'],
  nvidiaRtxIo: ['rtxio'],
  nvidiaWorkGraphs: ['nvapi', 'agility'],
  nvidiaMegaGeometry: ['nvapi', 'agility'],
  nvidiaOmmDmm: ['nvapi', 'agility'],
  nvidiaSer: ['nvapi', 'agility'],
  nvidiaVrsTier2: ['nvapi', 'agility'],
  nvidiaAftermathDiagnostics: ['aftermath'],
  nvidiaDeepDvc: ['streamline', 'deepdvc'],
  amdFsrFrameGen: ['amd-fidelityfx'],
  amdAntiLag2: ['amd-antilag2'],
  amdRayDenoiserVrs: ['amd-fidelityfx'],
  amdAgsWave64: ['amd-ags-rgd'],
  amdAgsDepthBoundsSam: ['amd-ags-rgd'],
  amdRgdCrashDiagnostics: ['amd-ags-rgd'],
  intelXessAiUpscaling: ['xess'],
  intelXessMultiFrameGeneration: ['xess'],
  intelXeLowLatency: ['xess'],
  intelIgclRebarOptimization: ['intel-igcl'],
  intelVrsTier2ExecuteIndirect: ['intel-igcl'],
  intelDstorageXeDecompression: ['rtxio'],
}

export const VENDOR_MASTER: Record<VendorTab, VendorMasterMeta> = {
  nvidia: {
    tab: 'nvidia',
    label: 'Enable All NVIDIA RTX Optimizations',
    description: 'Turns on every supported NVIDIA RTX performance, memory, and latency optimization for your GPU in one click.',
  },
  amd: {
    tab: 'amd',
    label: 'Enable All AMD Radeon Optimizations',
    description: 'Turns on every supported AMD FidelityFX, Anti-Lag 2, and RDNA hardware optimization for your GPU in one click.',
  },
  intel: {
    tab: 'intel',
    label: 'Enable All Intel Arc Optimizations',
    description: 'Turns on every supported Intel XeSS, Xe Low Latency, and Xe-Core optimization for your GPU in one click.',
  },
}

export interface VendorMasterSnapshot {
  tab: VendorTab
  state: VendorMasterState
  blocked: boolean
  features: VendorFeatureMeta[]
  supported: VendorFeatureMeta[]
  available: VendorFeatureMeta[]
  missingRuntimes: string[]
  enabledCount: number
  supportedCount: number
  availableCount: number
}

export function vendorFeatures(tab: VendorTab): VendorFeatureMeta[] {
  return launchFields
    .filter(field => field.tab === tab && field.control === 'toggle')
    .map(field => ({ key: field.key, runtime: RUNTIME_DEPENDENCIES[field.key] }))
}

function packageVerified(id: string): boolean {
  const packages = state.packages ?? []
  return packages.some(pkg => pkg.id === id && pkg.status === 'Verified')
}

export function runtimeReady(runtime?: readonly string[]): boolean {
  if (!runtime?.length) return true
  return runtime.some(packageVerified)
}

export function vendorBlocked(tab: VendorTab): boolean {
  const hw = state.hardware
  if (!hw) return false
  const detected = vendor(hw)
  return detected !== 'unknown' && detected !== tab
}

export function vendorMasterSnapshot(tab: VendorTab): VendorMasterSnapshot {
  const features = vendorFeatures(tab)
  const blocked = vendorBlocked(tab)
  const supported = blocked ? [] : features
  const available = supported.filter(feature => runtimeReady(feature.runtime))
  const launch = (state.config?.launch ?? {}) as Partial<LaunchOptions>
  const enabled = supported.filter(feature => launch[feature.key] === true)
  const allAvailableOn = available.length > 0 && available.every(feature => launch[feature.key] === true)
  const masterState: VendorMasterState = allAvailableOn ? 'on' : enabled.length > 0 ? 'mixed' : 'off'
  const missingRuntimes = [...new Set(supported
    .filter(feature => !runtimeReady(feature.runtime))
    .flatMap(feature => feature.runtime ?? []))]
  return {
    tab,
    state: masterState,
    blocked,
    features,
    supported,
    available,
    missingRuntimes,
    enabledCount: enabled.length,
    supportedCount: supported.length,
    availableCount: available.length,
  }
}

export function setVendorMaster(tab: VendorTab, on?: boolean): void {
  const snapshot = vendorMasterSnapshot(tab)
  if (snapshot.blocked) return
  const nextOn = on ?? snapshot.state !== 'on'
  const launch = (state.config?.launch ?? {}) as Partial<LaunchOptions>
  const supported = new Set(snapshot.supported.map(feature => feature.key))
  const edit: Record<string, boolean> = {}
  for (const feature of snapshot.features) {
    const current = launch[feature.key] === true
    edit[feature.key] = nextOn
      ? supported.has(feature.key) && runtimeReady(feature.runtime) ? true : current
      : false
  }
  applyWithUndo({ launch: edit as unknown as Partial<LaunchOptions>, settings: {} }, t(VENDOR_MASTER[tab].label))
}

export function vendorUndoAvailable(tab: VendorTab): boolean {
  if (!state.config?.paths) return false
  const undo = presetHistory()?.undo
  if (!undo) return false
  return vendorFeatures(tab).some(feature => Object.hasOwn(undo.launch, feature.key))
}

export function renderVendorMasterCard(tab: VendorTab): string {
  const meta = VENDOR_MASTER[tab]
  const snapshot = vendorMasterSnapshot(tab)
  const blocked = snapshot.blocked
  const stateLabel = snapshot.state === 'on' ? esc(t('On')) : snapshot.state === 'mixed' ? esc(t('Mixed / Custom')) : esc(t('Off'))
  const statusText = snapshot.missingRuntimes.length
    ? esc(t('Enabled {0} of {1} features — install missing optional runtimes to unlock the rest', snapshot.enabledCount, snapshot.supportedCount))
    : esc(t('Enabled {0} of {1} features', snapshot.enabledCount, snapshot.supportedCount))
  const blockedHint = blocked
    ? `<p class="vendor-master-hint" role="note">${tab === 'nvidia'
      ? esc(t('Requires an NVIDIA RTX GPU.'))
      : tab === 'amd' ? esc(t('Requires an AMD Radeon RDNA 2+ GPU.')) : esc(t('Requires an Intel Arc GPU.'))}</p>`
    : ''
  const undo = vendorUndoAvailable(tab)
  const disabled = blocked || !!state.editingProfile || state.updateInstalling
  return `<section class="vendor-master-card" data-vendor-master-card="${tab}" data-vendor-state="${snapshot.state}" aria-labelledby="vendor-master-title-${tab}">
    <div class="vendor-master-info">
      <div class="vendor-master-heading">
        <h3 class="vendor-master-title" id="vendor-master-title-${tab}">${esc(t(meta.label))}</h3>
        <span class="vendor-master-state is-${snapshot.state}" data-vendor-state-pill="${tab}">${stateLabel}</span>
      </div>
      <p class="setting-desc">${esc(t(meta.description))}</p>
      ${blockedHint}
      <div class="vendor-master-pill" role="status">
        <span class="vendor-runtime-pill" data-vendor-runtime-pill="${tab}">${statusText}</span>
        <button type="button" class="link-btn" data-action="notice-open-runtimes" data-vendor-runtimes="${tab}">${esc(t('System → Runtimes'))}</button>
      </div>
    </div>
    <div class="vendor-master-control">
      ${undo ? `<button type="button" class="link-btn" data-action="undo-preset" data-vendor-undo="${tab}">${esc(t('Undo'))}</button>` : ''}
      <span class="switch">
        <input type="checkbox" role="switch" id="vendor-master-${tab}" data-vendor-master="${tab}"
          aria-label="${esc(t(meta.label))}" aria-checked="${snapshot.state === 'on' ? 'true' : snapshot.state === 'mixed' ? 'mixed' : 'false'}"
          ${snapshot.state === 'on' ? 'checked' : ''}${disabled ? ' disabled' : ''}>
        <span class="switch-track" aria-hidden="true"></span>
      </span>
    </div>
  </section>`
}
