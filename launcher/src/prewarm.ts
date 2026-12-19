import { icons } from './controls'
import { getLanguage, t } from './i18n'
import { libraryCopies } from './pages/library'
import { formatDuration, tx } from './render'
import { state } from './state'
import type { GameCopy, PrewarmLevel } from './types'
import { esc } from './ui'
import './prewarm.css'

export function prewarmLevel(): PrewarmLevel {
  return state.config.prewarmLevel === 'essential' ? 'essential' : 'complete'
}

/** The core preparation mode used for the selected prewarm level. */
export function prewarmMode(level: PrewarmLevel = prewarmLevel()): 'full' | 'balanced' {
  return level === 'essential' ? 'balanced' : 'full'
}

function fullPipelineTotal(copies: GameCopy[]): string {
  let total = 0
  for (const copy of copies) {
    if (copy.prepareMode === 'full') total = Math.max(total, copy.pipelines ?? 0)
  }
  return total >= 100_000
    ? `${total.toLocaleString(getLanguage())} ${t('Pipelines')}`
    : t('100,000+ Pipelines')
}

/** True when a copy has not been prepared for the selected level. */
export function copyNeedsPrewarm(copy: GameCopy): boolean {
  if ((copy.shaders ?? 'never') !== 'ready') return true
  const mode = prewarmMode()
  if (prewarmLevel() === 'complete') return copy.prepareMode !== 'full'
  return copy.prepareMode !== 'balanced' && copy.prepareMode !== 'full'
}

function activePrewarm(path: string): boolean {
  return state.prewarmPath === path && !!state.process?.active && state.process.kind === 'shaders'
}

function prewarmActive(): boolean {
  return !!state.prewarmPath && !!state.process?.active && state.process.kind === 'shaders'
}

function percentText(): string {
  const done = state.process?.done ?? state.shaderStats.done
  const total = state.process?.total ?? state.shaderStats.total
  if (done == null || total == null || total <= 0) return ''
  return `${Math.min(100, Math.round((Math.min(done, total) / total) * 100))}%`
}

function progressValues(): {
  done: number | null
  total: number | null
  pct: number | null
  rate: number | null
  etaMs: number | null
  paused: boolean
} {
  const stats = state.shaderStats
  const done = state.process?.done ?? stats.done
  const total = state.process?.total ?? stats.total
  const pct = done != null && total != null && total > 0
    ? Math.min(100, Math.round((Math.min(done, total) / total) * 100))
    : null
  const elapsed = state.telemetry?.startedAt ? Date.now() - state.telemetry.startedAt : 0
  const rate = stats.rate ?? (done != null && done > 0 && elapsed > 0 ? done / (elapsed / 1000) : null)
  let etaMs = stats.etaMs
  if (etaMs == null && done != null && total != null && done > 0 && done < total && elapsed > 0) {
    etaMs = elapsed * (total - done) / done
  }
  return {
    done: done ?? null,
    total: total ?? null,
    pct,
    rate,
    etaMs: etaMs ?? null,
    paused: !!state.prewarmPaused || !!stats.paused,
  }
}

function prewarmProgressHtml(): string {
  const active = prewarmActive()
  const v = progressValues()
  const paused = v.paused
  const title = paused ? t('Paused') : t('Prewarming pipelines')
  const count = v.done != null && v.total != null && v.total > 0
    ? t('{0} / {1} pipelines', v.done.toLocaleString(getLanguage()), v.total.toLocaleString(getLanguage()))
    : '-'
  const pct = v.pct != null ? `${v.pct}%` : '…'
  const rate = v.rate != null ? `${v.rate.toFixed(1)} ${t('PSOs/sec')}` : '-'
  const eta = v.pct === 100
    ? t('Finishing…')
    : v.etaMs != null ? formatDuration(v.etaMs) : t('Estimating…')
  return `<div class="prewarm-progress" id="prewarm-progress" aria-live="polite"${active ? '' : ' hidden'}>
    <div class="prewarm-progress-head">
      <span class="prewarm-progress-title" id="prewarm-progress-title">${esc(title)}</span>
      <span class="prewarm-progress-pct" id="prewarm-pct">${esc(pct)}</span>
    </div>
    <div class="prewarm-track${v.pct == null ? ' indeterminate' : ''}" id="prewarm-track" role="progressbar"
      aria-label="${tx('Pipeline prewarm progress')}"${v.pct != null ? ` aria-valuenow="${v.pct}"` : ''}>
      <div class="prewarm-fill" id="prewarm-fill" style="width:${v.pct != null ? `${v.pct}%` : '34%'}"></div>
    </div>
    <div class="prewarm-progress-meta">
      <span class="prewarm-count" id="prewarm-count">${esc(count)}</span>
      <span class="prewarm-metric"><span id="prewarm-rate">${esc(rate)}</span></span>
      <span class="prewarm-metric"><span class="prewarm-metric-label">${tx('Estimated time remaining')}</span>
        <span id="prewarm-eta">${esc(eta)}</span></span>
    </div>
    <div class="prewarm-progress-actions">
      <button type="button" class="btn sm ghost" data-prewarm-pause>${tx(paused ? 'Resume' : 'Pause')}</button>
      <button type="button" class="btn sm ghost" data-prewarm-cancel>${tx('Cancel')}</button>
    </div>
  </div>`
}

/** Update the prewarm progress panel in place as worker lines arrive. */
export function updatePrewarmProgress(): void {
  if (typeof document === 'undefined') return
  const panel = document.getElementById('prewarm-progress')
  if (!panel) return
  const active = prewarmActive()
  panel.hidden = !active
  if (!active) return
  const v = progressValues()
  const title = document.getElementById('prewarm-progress-title')
  const pct = document.getElementById('prewarm-pct')
  const track = document.getElementById('prewarm-track')
  const fill = document.getElementById('prewarm-fill')
  const count = document.getElementById('prewarm-count')
  const rate = document.getElementById('prewarm-rate')
  const eta = document.getElementById('prewarm-eta')
  const pause = panel.querySelector<HTMLButtonElement>('[data-prewarm-pause]')
  if (title) title.textContent = v.paused ? t('Paused') : t('Prewarming pipelines')
  if (pct) pct.textContent = v.pct != null ? `${v.pct}%` : '…'
  if (track) {
    track.classList.toggle('indeterminate', v.pct == null)
    if (v.pct != null) track.setAttribute('aria-valuenow', String(v.pct))
    else track.removeAttribute('aria-valuenow')
  }
  if (fill) fill.style.width = v.pct != null ? `${v.pct}%` : '34%'
  if (count) {
    count.textContent = v.done != null && v.total != null && v.total > 0
      ? t('{0} / {1} pipelines', v.done.toLocaleString(getLanguage()), v.total.toLocaleString(getLanguage()))
      : '-'
  }
  if (rate) rate.textContent = v.rate != null ? `${v.rate.toFixed(1)} ${t('PSOs/sec')}` : '-'
  if (eta) {
    eta.textContent = v.pct === 100 ? t('Finishing…')
      : v.etaMs != null ? formatDuration(v.etaMs) : t('Estimating…')
  }
  if (pause) pause.textContent = v.paused ? t('Resume') : t('Pause')
}

function statusFor(copy: GameCopy): { label: string; detail: string; cls: string } {
  if (activePrewarm(copy.path)) {
    const pct = percentText()
    return { label: t('Preparing shaders'), detail: pct, cls: 'preparing' }
  }
  if (state.prewarmQueue.includes(copy.path)) {
    return { label: t('Prewarm queued'), detail: '', cls: 'queued' }
  }
  const pipelines = (copy.pipelines ?? 0).toLocaleString(getLanguage())
  const prepared = (copy.prepared ?? 0).toLocaleString(getLanguage())
  const stateName = copy.shaders ?? 'never'
  if (stateName === 'ready' && !copyNeedsPrewarm(copy)) {
    return { label: t('Shaders ready'), detail: `${t('Pipelines')} ${pipelines}`, cls: 'ready' }
  }
  if (stateName === 'partial') {
    return { label: t('Partial'), detail: `${t('Processed')} ${prepared} · ${t('Pipelines')} ${pipelines}`, cls: 'partial' }
  }
  if (stateName === 'needed' || stateName === 'ready') {
    return { label: t('Needed'), detail: copy.pipelines ? `${t('Pipelines')} ${pipelines}` : '', cls: 'needed' }
  }
  return { label: t('Not prewarmed'), detail: '', cls: 'never' }
}

function levelButton(value: PrewarmLevel, label: string, locked: boolean): string {
  const selected = prewarmLevel() === value
  return `<button type="button" class="seg-btn" role="radio" id="prewarm-level-${value}"
    data-prewarm-level="${value}" aria-checked="${selected}" tabindex="${selected ? 0 : -1}"${locked ? ' disabled' : ''}>${esc(label)}</button>`
}

function modeButton(value: 'gentle' | 'quiet' | 'fast', label: string, locked: boolean): string {
  const current = state.config.prewarmMode ?? 'quiet'
  const selected = current === value
  return `<button type="button" class="seg-btn" role="radio" id="prewarm-mode-${value}"
    data-prewarm-mode="${value}" aria-checked="${selected}" tabindex="${selected ? 0 : -1}"${locked ? ' disabled' : ''}>${tx(label)}</button>`
}

export function renderPrewarm(): string {
  const copies = libraryCopies()
  if (!copies.length) return ''
  const locked = !!state.prewarmPath || !!state.process?.active || state.updateInstalling || !!state.setupBusy || !!state.runtimeBusy
  const anyNeeds = copies.some(copyNeedsPrewarm)
  const fullTotal = fullPipelineTotal(copies)
  const rows = copies.map(copy => {
    const status = statusFor(copy)
    const active = activePrewarm(copy.path)
    const queued = state.prewarmQueue.includes(copy.path)
    const ready = copy.shaders === 'ready'
    return `<div class="prewarm-row${active ? ' is-active' : ''}" data-prewarm-path="${esc(copy.path)}">
      <span class="prewarm-art" aria-hidden="true">
        <img data-library-art data-path="${esc(copy.path)}" data-kind="square" alt="" loading="lazy">
      </span>
      <div class="prewarm-copy">
        <span class="prewarm-title">${esc(copy.title)}</span>
        <span class="prewarm-status ${status.cls}"><span class="dot"></span>${esc(status.label)}${status.detail ? ` · ${esc(status.detail)}` : ''}</span>
      </div>
      <button type="button" class="btn sm ghost prewarm-btn" data-prewarm-start="${esc(copy.path)}"
        ${locked || active || queued ? 'disabled' : ''}>${tx(ready ? 'Prewarm again' : 'Prewarm')}</button>
    </div>`
  }).join('')
  return `<section class="quick-card prewarm-card" aria-labelledby="prewarm-title">
    <div class="section-head prewarm-head">
      <div class="prewarm-heading">
        <h2 class="section-title" id="prewarm-title">${tx('Shader & Pipeline Prewarm')}</h2>
        <span class="prewarm-hint">${tx('Prepare shaders and pipelines before play to reduce stutter.')}</span>
      </div>
      <div class="prewarm-controls">
        <div class="segmented prewarm-level" role="radiogroup" aria-label="${tx('Prewarm level')}">
          ${levelButton('essential', t('Quick Prewarm (Known Shaders)'), locked)}${levelButton('complete', t('Full Prewarm ({0})', fullTotal), locked)}
        </div>
        <div class="segmented prewarm-mode" role="radiogroup" aria-label="${tx('Prewarm mode')}">
          ${modeButton('gentle', 'Gentle', locked)}${modeButton('quiet', 'Quiet', locked)}${modeButton('fast', 'Fast', locked)}
        </div>
        <button type="button" class="btn sm primary" data-prewarm-all${locked || !anyNeeds ? ' disabled' : ''}>${icons.shaders}${tx('Prewarm all')}</button>
      </div>
    </div>
    ${prewarmProgressHtml()}
    <div class="prewarm-list">${rows}</div>
  </section>`
}
