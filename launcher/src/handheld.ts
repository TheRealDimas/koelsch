import { t } from './i18n'
import { vendor } from './runtimePlan'
import { esc } from './ui'
import { state } from './state'
import type { LaunchOptions, Values } from './types'

export type HandheldProfile = 'balanced' | 'battery-saver' | 'plugged-in'

export const handheldProfileChoices: [HandheldProfile, string][] = [
  ['balanced', 'Handheld Balanced'],
  ['battery-saver', 'Handheld Battery Saver'],
  ['plugged-in', 'Plugged-In Performance'],
]

/** Settings and launch keys owned by the Handheld preset. Undo restores every one. */
export const handheldSettingKeys = [
  'upscaler', 'upscaler_mode', 'frame_rate', 'vrs_enabled', 'reflex', 'frame_warp',
  'texture_detail', 'draw_scale', 'crowd_density', 'traffic_density',
  'frame_generation', 'frame_generator',
] as const

export function activeHandheldProfile(): HandheldProfile {
  const value = state.config?.launch?.handheldProfile
  return value === 'battery-saver' || value === 'plugged-in' ? value : 'balanced'
}

/**
 * Handheld Balanced / Battery Saver / Plugged-In Performance preset.
 * 4–6 GB VRAM budget, 720p–936p output, FSR/DLSS/XeSS, VRS, low latency and a
 * clean 40/45/60 FPS cap. CPU-side worker caps are sent by the Rust launcher.
 */
export function handheldPreset(profile: HandheldProfile = activeHandheldProfile()): { launch: Partial<LaunchOptions>; settings: Values } {
  const gpuVendor = vendor(state.hardware)
  const nvidia = gpuVendor === 'nvidia'
  const amd = gpuVendor === 'amd'
  const intel = gpuVendor === 'intel'
  const provider = nvidia ? 'dlss' : intel ? 'xess' : 'fsr'
  const cardBudget = profile === 'battery-saver' ? 4096 : profile === 'plugged-in' ? 6144 : 5120
  const streamBudget = profile === 'battery-saver' ? 1536 : profile === 'plugged-in' ? 2560 : 2048
  const resolution = profile === 'battery-saver' ? '1280x720' : profile === 'plugged-in' ? '1664x936' : '1280x800'
  const mode = profile === 'battery-saver' ? 'performance' : 'balanced'
  const frameRate = profile === 'battery-saver' ? '40' : profile === 'plugged-in' ? '60' : '45'
  const draw = profile === 'battery-saver' ? '70%' : profile === 'plugged-in' ? '100%' : '80%'
  const density = profile === 'battery-saver' ? '50%' : profile === 'plugged-in' ? '100%' : '75%'
  const launch: Partial<LaunchOptions> = {
    handheldMode: true,
    handheldProfile: profile,
    console: 'series-s',
    resolution,
    cardBudget,
    streamBudget,
    dstorageCacheGb: 64,
    nvidiaRebarHeapTuning: nvidia,
    nvidiaRtxIo: nvidia,
    nvidiaVrsTier2: nvidia,
    amdAntiLag2: amd,
    amdAgsWave64: amd,
    amdAgsDepthBoundsSam: amd,
    amdRayDenoiserVrs: amd,
    amdFsrFrameGen: false,
    intelXessAiUpscaling: intel,
    intelXessMultiFrameGeneration: intel,
    intelXeLowLatency: intel,
    intelIgclRebarOptimization: intel,
    intelXeWaveSimdScheduling: intel,
    intelVrsTier2ExecuteIndirect: intel,
    intelDstorageXeDecompression: false,
  }
  const settings: Values = {
    upscaler: provider,
    upscaler_mode: mode,
    frame_generation: 'off',
    frame_generator: provider,
    frame_rate: frameRate,
    vrs_enabled: 'on',
    reflex: nvidia ? (profile === 'battery-saver' ? 'on' : 'boost') : 'off',
    frame_warp: nvidia ? 'on' : 'off',
    texture_detail: profile === 'plugged-in' ? 'full' : '1 level down',
    draw_scale: draw,
    crowd_density: density,
    traffic_density: density,
  }
  return { launch, settings }
}

/** Turning Handheld Mode off restores the desktop-safe baseline for all owned keys. */
export function handheldOffEdit(): { launch: Partial<LaunchOptions>; settings: Values } {
  const settings = Object.fromEntries(handheldSettingKeys.map(key => [key, 'default']))
  return {
    launch: {
      handheldMode: false,
      handheldProfile: 'balanced',
      console: 'series-s',
      resolution: 'default',
      cardBudget: null,
      streamBudget: null,
      dstorageCacheGb: null,
      nvidiaRebarHeapTuning: false,
      nvidiaRtxIo: false,
      nvidiaVrsTier2: false,
      amdAntiLag2: false,
      amdAgsWave64: false,
      amdAgsDepthBoundsSam: false,
      intelXessAiUpscaling: false,
      intelXessMultiFrameGeneration: false,
      intelXeLowLatency: false,
      intelIgclRebarOptimization: false,
      intelXeWaveSimdScheduling: false,
      intelVrsTier2ExecuteIndirect: false,
      intelDstorageXeDecompression: false,
      amdRayDenoiserVrs: false,
      amdFsrFrameGen: false,
    },
    settings,
  }
}

export function handheldModeActive(): boolean {
  return !!state.config?.launch?.handheldMode
}

export function handheldOnBattery(): boolean {
  const hw = state.hardware
  if (!handheldModeActive() || !hw) return false
  if (hw.powerPlugged === false) return true
  return hw.powerPlugged == null && hw.batteryPercent != null && hw.batteryCharging !== true
}

/** Scale the launcher for 7–8 inch screens and mark battery-saving mode. */
export function applyHandheldUi(): void {
  const root = document.documentElement
  const active = handheldModeActive()
  root.classList.toggle('handheld-mode', active)
  root.classList.toggle('handheld-battery', active && handheldOnBattery())
  root.classList.toggle('handheld-detected', !!state.hardware?.handheld)
}

function gib(bytes: number | null | undefined): string {
  return bytes && bytes > 0 ? (bytes / 2 ** 30).toFixed(1).replace(/\.0$/, '') : '-'
}

export function handheldPillText(): string {
  const hw = state.hardware
  if (!hw) return ''
  const battery = hw.batteryPercent != null ? `${hw.batteryPercent}%` : '-'
  const power = hw.batteryCharging ? t('Charging') : hw.powerPlugged === false ? t('On battery') : t('Plugged in')
  const thermal = hw.thermalC != null ? `${Math.round(hw.thermalC)}°C` : '-'
  const watts = hw.apuWatts != null ? `${hw.apuWatts.toFixed(1).replace(/\.0$/, '')} W` : '- W'
  const total = hw.memoryBytes ?? hw.vramBytes
  const budget = state.config?.launch?.cardBudget
  const vram = budget && total ? `${gib(budget * 1048576)} / ${gib(total)} GB` : `${gib(total)} GB`
  return `${esc(t('Battery'))} ${battery} · ${esc(t(power))} · ${esc(t('APU'))} ${watts} / ${thermal} · ${esc(t('Unified VRAM'))} ${vram}`
}

export function updateHandheldPill(): void {
  const pill = document.getElementById('handheld-pill')
  if (!pill) return
  const visible = handheldModeActive() || !!state.hardware?.handheld
  pill.hidden = !visible
  if (!visible) return
  const hw = state.hardware
  const name = hw?.handheldName ? ` · ${esc(hw.handheldName)}` : ''
  const metrics = handheldPillText()
  pill.innerHTML = `<span class="handheld-pill-dot"></span><span>${metrics}${name}</span>`
  pill.title = state.config?.launch?.handheldMode ? t('Handheld Optimization Mode') : t('Handheld detected')
  pill.setAttribute('aria-label', `${pill.title}: ${metrics}${name}`)
}

/* --------------------------------------------------------------------------
 * Gamepad / D-pad navigation (Keyboard arrows also move focus in Handheld Mode)
 * ----------------------------------------------------------------------- */

type PadState = Record<number, boolean>

const padPrev: PadState = {}
let gamepadInit = false
let gamepadTick = 0

function activeScope(): ParentNode {
  return document.querySelector<HTMLElement>('dialog[open]')
    ?? document.querySelector<HTMLElement>('#palette-drawer.open')
    ?? document.querySelector<HTMLElement>('.action-menu:popover-open')
    ?? document
}

function focusables(): HTMLElement[] {
  return [...activeScope().querySelectorAll<HTMLElement>(
    'button:not(:disabled), input:not(:disabled), select:not(:disabled), [tabindex]:not([tabindex="-1"])',
  )].filter(el => {
    if (el.closest('[hidden], [inert], [aria-hidden="true"]')) return false
    const style = window.getComputedStyle?.(el)
    if (style && (style.display === 'none' || style.visibility === 'hidden' || style.visibility === 'collapse')) return false
    const rect = el.getBoundingClientRect()
    return rect.width > 0 && rect.height > 0
  })
}

function focusedSelect(): HTMLSelectElement | null {
  const active = document.activeElement
  return active instanceof HTMLSelectElement && !active.disabled ? active : null
}

function stepSelect(select: HTMLSelectElement, delta: number): void {
  const options = [...select.options]
  if (!options.length) return
  let index = select.selectedIndex
  for (let step = 0; step < options.length; step++) {
    index = (index + delta + options.length) % options.length
    if (!options[index].disabled) break
  }
  if (select.selectedIndex === index) return
  select.selectedIndex = index
  select.dispatchEvent(new Event('change', { bubbles: true }))
}

function dpad(dx: number, dy: number): void {
  const select = focusedSelect()
  if (select) stepSelect(select, dx < 0 || dy < 0 ? -1 : 1)
  else moveFocus(dx, dy)
}

function moveFocus(dx: number, dy: number): void {
  const items = focusables()
  if (!items.length) return
  const current = document.activeElement instanceof HTMLElement ? document.activeElement : null
  if (!current || !items.includes(current)) {
    items[0].focus({ preventScroll: false })
    return
  }
  const from = current.getBoundingClientRect()
  const cx = from.left + from.width / 2
  const cy = from.top + from.height / 2
  let best: { el: HTMLElement; score: number } | undefined
  for (const el of items) {
    if (el === current) continue
    const r = el.getBoundingClientRect()
    const x = r.left + r.width / 2
    const y = r.top + r.height / 2
    const ox = x - cx
    const oy = y - cy
    const along = dx ? ox * dx : oy * dy
    const across = dx ? Math.abs(oy) : Math.abs(ox)
    if (along < 4) continue
    const score = along + across * 2.2
    if (!best || score < best.score) best = { el, score }
  }
  if (best) {
    best.el.focus({ preventScroll: false })
    best.el.scrollIntoView({ block: 'nearest', inline: 'nearest' })
  }
}

function activateFocused(): void {
  const el = document.activeElement
  if (el instanceof HTMLButtonElement) {
    if (!el.disabled) el.click()
  } else if (el instanceof HTMLInputElement) {
    if (!el.disabled) el.click()
  } else if (el instanceof HTMLSelectElement) {
    if (!el.disabled) {
      if (typeof el.showPicker === 'function') {
        try {
          el.showPicker()
        } catch {
          stepSelect(el, 1)
        }
      } else {
        stepSelect(el, 1)
      }
    }
  } else {
    focusables()[0]?.focus()
  }
}

function goBack(): void {
  const closePalette = document.querySelector<HTMLButtonElement>('#palette-drawer.open [data-action="close-palette"]')
  if (closePalette) {
    closePalette.click()
    return
  }
  const dialog = document.querySelector<HTMLDialogElement>('dialog[open]')
  if (dialog) {
    dialog.close('cancel')
    return
  }
  const popover = document.querySelector<HTMLElement>('.action-menu:popover-open')
  if (popover) {
    popover.hidePopover()
    return
  }
  if (state.tab !== 'Play') {
    document.querySelector<HTMLButtonElement>('#tab-Play')?.click()
    return
  }
  if (document.activeElement instanceof HTMLElement) document.activeElement.blur()
  moveFocus(1, 0)
}

function startPrewarm(): void {
  const direct = document.querySelector<HTMLButtonElement>('[data-prewarm-start]:not(:disabled)')
  if (direct) {
    direct.click()
    return
  }
  const button = document.querySelector<HTMLButtonElement>('#launch-menu [data-process="shaders"]:not(:disabled), [data-process="shaders"]:not(:disabled)')
  if (button) button.click()
}

function launchNow(): void {
  const button = document.querySelector<HTMLButtonElement>('#topbar-launch:not(:disabled)')
  if (button) button.click()
}

function handlePad(index: number, pad: Gamepad): boolean {
  const down = (i: number) => !!pad.buttons[i]?.pressed
  const hit = (i: number) => down(i) && !padPrev[index * 16 + i]
  let used = false
  if (hit(12)) { dpad(0, -1); used = true }
  if (hit(13)) { dpad(0, 1); used = true }
  if (hit(14)) { dpad(-1, 0); used = true }
  if (hit(15)) { dpad(1, 0); used = true }
  if (hit(0)) { activateFocused(); used = true }
  if (hit(1)) { goBack(); used = true }
  if (hit(2)) { startPrewarm(); used = true }
  if (hit(3)) { launchNow(); used = true }
  for (let i = 0; i < 16; i++) padPrev[index * 16 + i] = down(i)
  return used
}

function pollGamepads(): void {
  if (!handheldModeActive()) return
  // Poll at a lower rate on battery to keep background work minimal.
  gamepadTick++
  if (handheldOnBattery() && gamepadTick % 3 !== 0) return
  if (!('getGamepads' in navigator)) return
  const pads = navigator.getGamepads()
  for (let i = 0; i < pads.length; i++) {
    const pad = pads[i]
    if (!pad) continue
    handlePad(i, pad)
  }
}

export function initHandheld(): void {
  if (gamepadInit) return
  gamepadInit = true
  window.setInterval(pollGamepads, 100)
  window.addEventListener('gamepadconnected', () => {
    // The poll loop picks up the newly connected pad.
  })
  document.addEventListener('keydown', event => {
    if (!handheldModeActive()) return
    if (event.altKey || event.ctrlKey || event.metaKey) return
    if (event.target instanceof Element && event.target.closest('input, textarea, select')) return
    if (event.key === 'ArrowUp' || event.key === 'ArrowDown' || event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
      const group = (event.target as Element | null)?.closest?.('[role="tablist"], [role="radiogroup"]')
      if (group) return
      event.preventDefault()
      moveFocus(event.key === 'ArrowLeft' ? -1 : event.key === 'ArrowRight' ? 1 : 0,
        event.key === 'ArrowUp' ? -1 : event.key === 'ArrowDown' ? 1 : 0)
    }
  })
  applyHandheldUi()
}
