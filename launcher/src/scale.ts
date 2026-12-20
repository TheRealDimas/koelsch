import { renderChoices } from './ui'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { getCurrentWindow } from '@tauri-apps/api/window'

const UI_SCALE_KEY = 'koelsch.uiScale'

const UI_SCALE_CHOICES: [string, string][] = [
  ['auto', 'Auto'],
  ['0.9', '90%'],
  ['1', '100%'],
  ['1.15', '115%'],
  ['1.3', '130%'],
]

let appliedZoom = 0
let scaleRequest = 0
// Automatic zoom is 5% larger than the exact fit for the 1040x700 layout.
const AUTO_SCALE_BOOST = 1.05
// A maximized window keeps the UI scale slightly calmer.
const MAXIMIZED_SCALE_FACTOR = 0.95

function readUiScale(): string {
  try {
    const value = localStorage.getItem(UI_SCALE_KEY)
    return value && UI_SCALE_CHOICES.some(([v]) => v === value) ? value : 'auto'
  } catch {
    return 'auto'
  }
}

function writeUiScale(value: string): void {
  try {
    localStorage.setItem(UI_SCALE_KEY, value)
  } catch {
    // storage unavailable: the choice lasts for this session only
  }
}

function fitAutoZoom(width: number, height: number, scaleFactor: number, maximized: boolean): number {
  const fit = Math.min(width / scaleFactor / 1040, height / scaleFactor / 700) * AUTO_SCALE_BOOST
  const scaled = maximized ? fit * MAXIMIZED_SCALE_FACTOR : fit
  return Math.min(1.6, Math.max(0.85, Math.round(scaled * 20) / 20))
}

function windowZoom(zoom: number, maximized: boolean): number {
  return Math.round(zoom * 100 * (maximized ? MAXIMIZED_SCALE_FACTOR : 1)) / 100
}

async function autoUiZoom(maximized: boolean): Promise<number> {
  try {
    const win = getCurrentWindow()
    const [size, factor] = await Promise.all([win.innerSize(), win.scaleFactor()])
    return fitAutoZoom(size.width, size.height, factor, maximized)
  } catch {
    return 1
  }
}

async function applyUiScale(maximized?: boolean): Promise<void> {
  const request = ++scaleRequest
  const pref = readUiScale()
  let isMaximized = maximized
  if (isMaximized === undefined) {
    try {
      isMaximized = await getCurrentWindow().isMaximized()
    } catch {
      isMaximized = false
    }
  }
  if (request !== scaleRequest) return
  const base = pref === 'auto' ? await autoUiZoom(isMaximized) : Number(pref)
  const zoom = pref === 'auto' ? base : windowZoom(base, isMaximized)
  if (request !== scaleRequest) return
  if (!Number.isFinite(zoom) || Math.abs(zoom - appliedZoom) < 0.001) return
  appliedZoom = zoom
  try {
    await getCurrentWebview().setZoom(zoom)
  } catch {
    // outside Tauri (vite dev in a browser): CSS zoom is close enough
    document.documentElement.style.zoom = String(zoom)
  }
}

function renderUiScaleControl(): string {
  const current = readUiScale()
  return renderChoices('ui-scale', 'size', 'Interface size', current, UI_SCALE_CHOICES.map(([value, label]) => ({ value, label })))
}

export { applyUiScale, fitAutoZoom, readUiScale, renderUiScaleControl, windowZoom, writeUiScale }
