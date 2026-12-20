import { t } from './i18n'
import {
  activeHandheldProfile, handheldOffEdit, handheldPreset, type HandheldProfile,
} from './handheld'
import { markOptimizerCustom } from './optimizer-core'
import { flushSettingWrites, forkDefaultProfile, saveConfig } from './persistence'
import { formatChoiceLabel, isIntelGpu, isNvidiaGpu, settingValue } from './render'
import { state } from './state'
import type { LaunchOptions, Values } from './types'
import { views } from './views'

export type GraphicsPreset = {
  launch: Partial<LaunchOptions>
  settings: Values
}

const profiles = [
  { id: 'max-fps', label: 'Max FPS', mode: 'performance', draw: '50%', density: '40%',
    hint: 'Highest FPS for 8 GB GPUs. Softer image.' },
  { id: 'performance', label: 'Performance', mode: 'balanced', draw: '70%', density: '50%',
    hint: 'Smooth FPS with clean visuals.' },
  { id: 'balanced', label: 'Balanced', mode: 'quality', draw: '80%', density: '75%',
    hint: 'Best mix of sharpness and FPS.' },
  { id: 'quality', label: 'Quality', mode: 'quality', draw: '100%', density: '100%',
    hint: 'Full draw distance, crowds, and sharp upscaling.' },
]

// Adapted from recompdev/tequila v0.3.0 (49973e7, GPL-3.0) and LMB v0.6.3.
// Series X and PS5 Pro enable smooth PCSS penumbra filtering; Pro adds the full detail set.
export const seriesXDetail: Values = {
  shadow_soft_shadows: 'high',
  lighting_raytracing_quality: 'high',
}

// Only the console selector owns these detail overrides.
export const proDetail: Values = {
  bvh_quality: 'ultra',
  rt_directional_shadows: 'low',
  rt_lod_light_shadows: 'on',
  rt_dynamic_shadows: 'on',
  global_illumination_quality: 'high',
  reflection_quality: 'high',
  mirror_quality: 'high',
  directional_shadow_quality: 'high',
  local_shadow_quality: 'high',
  shadow_soft_shadows: 'high',
  lighting_raytracing_quality: 'ultra / path-enhanced',
  directional_screen_space_shadow_quality: '2',
  lighting_quality: 'high',
  particle_quality: 'high',
  subsurface_scatter_quality: 'high',
  tessellation: 'high',
  texture_quality: 'high',
  volumetrics_quality: 'medium',
  water_quality: 'high',
  async_compute_enabled: 'on',
  damage_models_enabled: 'on',
  decal_quality: 'high',
  decoration_resolution_shift: '0',
  deepsurface_quality: 'high',
  fur_display_quality: 'high',
  hair_gpu_memory_budget: 'high',
  hair_simulation_quality: 'high',
  texture_streaming_quality: 'medium',
  ped_max_texture_quality: 'high',
  ped_prop_max_texture_quality: 'high',
  pom_quality: 'high',
  shadow_alpha_shadow_quality: 'high',
  shadow_alpha_tinted_shadows: 'on',
  shadow_grass_shadows: 'high',
  shadow_long_shadows: 'on',
  shadow_particle_shadows: 'on',
  tree_tessellation_enabled: 'off',
  vehicle_max_texture_quality: 'ultra',
  vehicle_hd_count: '2',
  volumetrics_lighting_quality: 'medium',
  volumetrics_raymarch_resolution_unclamped: 'on',
  water_lighting_quality: 'high',
  water_simulation_quality: 'high',
  water_surface_wave_sim_quality: 'high',
  weapon_max_texture_quality: 'medium',
  map_msaa: 'on',
  vrs_enabled: 'on',
  timecycle_quality: 'medium',
}

export function activeConsoleProfile() {
  if (state.config.launch.handheldMode) return 'handheld'
  if (state.config.launch.console !== 'series-x') return 'series-s'
  // Pro is stored as Series X plus overrides, with no separate profile ID.
  // A majority distinguishes a customized Pro from isolated Series X tweaks.
  const entries = Object.entries(proDetail)
  const matches = entries.filter(([key, value]) => settingValue(key) === value)
  return matches.length > entries.length / 2 ? 'ps5-pro' : 'series-x'
}

export function consoleProfileEdit(id: string, from = activeConsoleProfile()): GraphicsPreset {
  if (id === 'handheld') return handheldPreset(activeHandheldProfile())
  if (from === 'handheld') {
    const off = handheldOffEdit()
    if (id === 'series-s') return off
    const next = consoleProfileEdit(id, 'series-s')
    return {
      launch: { ...off.launch, ...next.launch },
      settings: { ...off.settings, ...next.settings },
    }
  }
  const pro = id === 'ps5-pro'
  const intel = typeof isIntelGpu === 'function' && isIntelGpu()
  const intelLaunch: Partial<LaunchOptions> = intel ? {
    intelXessAiUpscaling: true,
    intelXessMultiFrameGeneration: true,
    intelXeLowLatency: true,
    intelIgclRebarOptimization: true,
    intelXeWaveSimdScheduling: true,
    intelVrsTier2ExecuteIndirect: true,
    intelDstorageXeDecompression: true,
  } : {}
  // Intel Arc: Series X keeps XeSS 2x Multi-Frame Generation, PS5 Pro uses 4x.
  const intelUpscale: Values = intel ? {
    upscaler: 'xess',
    frame_generator: 'xess',
    frame_generation: pro ? '4x' : '2x',
  } : {}
  if (!pro && from !== 'ps5-pro') {
    return {
      launch: { console: id, ...intelLaunch },
      settings: id === 'series-x' ? { ...seriesXDetail, ...intelUpscale } : { ...intelUpscale },
    }
  }
  const nvidia = isNvidiaGpu()
  const dlss = nvidia && ['default', 'dlss'].includes(settingValue('upscaler'))
  const settings: Values = {
    ...proDetail,
    ...intelUpscale,
    ray_reconstruction: nvidia ? 'on' : 'default',
    reflex: nvidia ? 'boost' : 'default',
  }
  if (!pro) {
    for (const [key, value] of Object.entries(settings)) {
      if (key === 'upscaler' || key === 'frame_generator' || key === 'frame_generation') continue
      if (settingValue(key) !== value) delete settings[key]
      else settings[key] = key === 'reflex' && dlss ? 'on' : 'default'
    }
  }
  return { launch: { console: pro ? 'series-x' : id, ...intelLaunch }, settings }
}

export function presetOverrides() {
  const pins = state.config.linux?.pins
  return (['upscaler', 'upscaler_mode', 'frame_generation'] as const).filter(key => pins?.[key])
}

function upscalingPreset(nvidia: boolean, mode: string, intel = false): GraphicsPreset {
  const provider = nvidia ? 'dlss' : intel ? 'xess' : 'fsr'
  const settings: Values = {
    upscaler: provider, upscaler_mode: mode, frame_generator: provider, frame_generation: '2x',
  }
  // Compute the writable subset once. Matching, preview and apply must agree.
  for (const key of presetOverrides()) delete settings[key]
  // Koelsch NVIDIA presets keep the unlocker preloaded for RTX 20/30 cards.
  return { launch: nvidia ? { useMfgUnlocker: true } : {}, settings }
}

export function smartFrameGeneration(enabled = true): GraphicsPreset {
  if (!enabled) return { launch: {}, settings: { frame_generation: 'default' } }
  return upscalingPreset(isNvidiaGpu(), 'quality', typeof isIntelGpu === 'function' && isIntelGpu())
}

export function graphicsPresets() {
  const nvidia = isNvidiaGpu()
  const intel = typeof isIntelGpu === 'function' && isIntelGpu()
  return profiles.map(profile => {
    const { launch, settings } = upscalingPreset(nvidia, profile.mode, intel)
    Object.assign(settings, {
      texture_detail: profile.id === 'max-fps' ? '1 level down' : 'full',
      draw_scale: profile.draw, lod_scale: 'default',
      crowd_density: profile.density, traffic_density: profile.density,
    })
    const mode = profile.mode === 'native' && !nvidia && !intel ? t('Native') : formatChoiceLabel(profile.mode)
    const description = [
      ...(presetOverrides().length
        ? [upscalingPresetLabel(nvidia, profile.mode, intel)]
        : [t('{0} {1} + {0} FG 2×', nvidia ? 'DLSS' : intel ? 'XeSS' : 'FSR', mode)]),
      t('Textures {0}', formatChoiceLabel(profile.id === 'max-fps' ? '1 level down' : 'full')),
      t('Draw distance {0}', profile.draw), t('Crowds and traffic {0}', profile.density),
      t(profile.hint),
    ].join(' · ')
    return { ...profile, description, launch, settings }
  })
}

// Frame generation is independently adjustable and runtime availability can change.
export function matchesPreset({ settings }: GraphicsPreset): boolean {
  return !state.hardwarePending &&
    Object.entries(settings).every(([key, value]) =>
      key === 'frame_generation' || key === 'frame_generator' || settingValue(key) === value)
}

export function needsMoreVram(id: string): boolean {
  const bytes = state.hardware?.vramBytes
  return id === 'ps5-pro' && bytes != null && bytes > 0 && bytes < 11.5 * 2 ** 30
}

export function applyPreset({ launch, settings }: GraphicsPreset, label?: string): void {
  const marked = typeof markOptimizerCustom === 'function' && markOptimizerCustom()
  if (Object.keys(launch).length) {
    Object.assign(state.config.launch, launch)
    void saveConfig(Object.keys(settings).length ? undefined : label).catch(() => undefined) // saveConfig reports the error.
  } else if (marked) void saveConfig(label).catch(() => undefined)
  void applyPresetSettings(settings, label)
}

export function applyPresetSettings(settings: Values, label?: string): Promise<void> {
  if (!Object.keys(settings).length) return Promise.resolve()
  const marked = typeof markOptimizerCustom === 'function' && markOptimizerCustom()
  for (const [key, value] of Object.entries(settings)) {
    state.pendingSettingWrites[key] = value
    if (value === 'default') delete state.values[key]
    else state.values[key] = value
  }
  const flushed = flushSettingWrites(label)
  if (marked && typeof saveConfig === 'function') void saveConfig(label).catch(() => undefined)
  return flushed
}

let historyEntry: { profile: string; dataDir: string; id?: string; undo?: GraphicsPreset } | undefined

export function clearPresetHistory(): void {
  historyEntry = undefined
}

export function presetHistory(currentId?: string) {
  if (currentId && state.settingsLoaded) {
    const { activeProfile: profile, paths: { dataDir } } = state.config
    if (historyEntry?.profile !== profile || historyEntry?.dataDir !== dataDir) {
      historyEntry = { profile, dataDir, id: currentId }
    } else historyEntry.id = currentId
  }
  if (historyEntry?.profile === state.config.activeProfile && historyEntry?.dataDir === state.config.paths.dataDir) {
    return historyEntry
  }
}

// Capture only keys owned by that action, including missing INI overrides.
export function presetUndo(edit: GraphicsPreset): GraphicsPreset {
  const launch = state.config.launch
  return {
    launch: Object.fromEntries(Object.keys(edit.launch).map(key => [key, launch[key as keyof LaunchOptions]])),
    settings: Object.fromEntries(Object.keys(edit.settings).map(key => [key, settingValue(key)])),
  }
}

export function applyWithUndo(edit: GraphicsPreset, label: string, tier?: string): void {
  if (state.hardwarePending || !state.settingsLoaded || state.editingProfile) return
  const undo = presetUndo(edit)
  const id = tier ?? presetHistory()?.id ?? graphicsPresets().find(matchesPreset)?.id
  if (state.config.activeProfile === 'Default') forkDefaultProfile()
  historyEntry = { profile: state.config.activeProfile, dataDir: state.config.paths.dataDir, id, undo }
  applyPreset(edit, label)
  views.refreshSettingsViewPreservingFocus()
}

export function applyConsoleProfile(id: string): void {
  if (!['series-s', 'series-x', 'ps5-pro', 'handheld'].includes(id)) return
  if (id === 'handheld') state.config.handheldChosen = true
  applyWithUndo(consoleProfileEdit(id), t(id === 'handheld' ? 'Handheld Optimization Mode' : 'Console profile'))
}

export function applyHandheldProfile(profile: HandheldProfile): void {
  if (state.hardwarePending || !state.settingsLoaded || state.editingProfile) return
  state.config.handheldChosen = true
  applyWithUndo(handheldPreset(profile), t('Handheld profile'), 'handheld')
}

export function setHandheldMode(enabled: boolean): void {
  if (state.hardwarePending || !state.settingsLoaded || state.editingProfile) return
  state.config.handheldChosen = true
  applyWithUndo(
    enabled ? handheldPreset(activeHandheldProfile()) : handheldOffEdit(),
    t('Handheld Optimization Mode'),
    enabled ? 'handheld' : undefined,
  )
}

export function applyGraphicsPreset(id: string): void {
  const preset = graphicsPresets().find(item => item.id === id)
  if (preset) applyWithUndo(preset, presetOverrides().length ? preset.description : t(preset.label), id)
}

export function undoGraphicsPreset(): void {
  const entry = presetHistory()
  if (!entry?.undo || state.editingProfile) return
  for (const key of presetOverrides()) delete entry.undo.settings[key]
  applyPreset(entry.undo, t('Undo'))
  entry.undo = undefined
  views.refreshSettingsViewPreservingFocus()
}

export function upscalingPresetLabel(nvidia: boolean, mode = 'quality', intel = typeof isIntelGpu === 'function' && isIntelGpu()): string {
  const overrides = presetOverrides()
  if (overrides.length) {
    const { settings } = upscalingPreset(nvidia, mode, intel)
    const applied = ['upscaler', 'upscaler_mode', 'frame_generator', 'frame_generation']
      .filter(key => key in settings)
      .map(key => t('{0}: {1}', t(state.definitions.get(key)?.label ?? key), formatChoiceLabel(settings[key])))
    const excluded = overrides.map(key =>
      t('{0}: {1}', t(state.definitions.get(key)?.label ?? key), formatChoiceLabel(state.config.linux?.pins?.[key] ?? '')))
    return [...applied, t('Unchanged by preset · {0}', excluded.join(', '))].join(' · ')
  }
  if (nvidia) return t('{0} {1} + {0} FG 2×', 'DLSS', formatChoiceLabel(mode))
  if (intel) return t('{0} {1} + {0} FG 2×', 'XeSS', formatChoiceLabel(mode))
  return t('FSR Quality + FSR FG 2×')
}

// The Settings shortcut changes only upscaling and frame generation.
export function applyBestPreset(): void {
  if (state.hardwarePending) return
  const nvidia = isNvidiaGpu()
  const intel = typeof isIntelGpu === 'function' && isIntelGpu()
  applyWithUndo(upscalingPreset(nvidia, 'quality', intel), upscalingPresetLabel(nvidia, 'quality', intel))
}

export function experimentalOverrides(): string[] {
  // A Pro profile can have extra overrides. Keep its curated detail intact.
  const pro = activeConsoleProfile() === 'ps5-pro'
  return [...state.definitions.values()]
    .filter(({ advanced, key }) => advanced && settingValue(key) !== 'default' && !(pro && settingValue(key) === proDetail[key]))
    .map(def => def.key)
}

export function resetExperimental(): void {
  const settings = Object.fromEntries(experimentalOverrides().map(key => [key, 'default']))
  applyPreset({ launch: {}, settings }, t('Reset'))
  views.refreshSettingsViewPreservingFocus()
}
