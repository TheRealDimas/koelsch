import { icons } from './controls'
import { getLanguage, t } from './i18n'
import { libraryCopies } from './pages/library'
import { formatBytes, formatDuration, tx } from './render'
import { state } from './state'
import type { GameCopy, PrewarmLevel } from './types'
import { esc } from './ui'
import './prewarm.css'

export function prewarmLevel(): PrewarmLevel {
  const level = state.config.prewarmLevel
  return level === 'essential' || level === 'complete-core' ? level : 'complete'
}

/** The core preparation mode used by the selected prewarm level. */
export function prewarmMode(level: PrewarmLevel = prewarmLevel()): 'full' | 'balanced' {
  return level === 'essential' ? 'balanced' : 'full'
}

export function prewarmLevelHint(level: PrewarmLevel = prewarmLevel()): string {
  if (level === 'essential') {
    return t('Essential: compute, cull, and previously used graphics shaders and pipelines.')
  }
  if (level === 'complete-core') {
    return t('Zero Pop-In: Complete plus detailed textures (NPCs, interiors, water, buildings). Combined VRAM capped at 42% of available VRAM (40%-45% guardrail); RAM cache only above 12 GB free.')
  }
  return t('Complete: all shaders and all dynamic PSOs. Auxiliary containers are skipped cleanly.')
}

export function stageTitle(index: 1 | 2 | 3): string {
  if (index === 1) return t('Stage 1/3: Shaders')
  if (index === 2) return t('Stage 2/3: Pipelines (100k+)')
  return t('Stage 3/3: Detailed Textures')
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
  const level = prewarmLevel()
  if (level === 'essential') return copy.prepareMode !== 'balanced' && copy.prepareMode !== 'full'
  if (level === 'complete-core') return copy.prepareMode !== 'full' || !copy.coreTextures
  return copy.prepareMode !== 'full'
}

function activePrewarm(path: string): boolean {
  return state.prewarmPath === path && !!state.process?.active && state.process.kind === 'shaders'
}

function prewarmActive(): boolean {
  return !!state.prewarmPath && !!state.process?.active && state.process.kind === 'shaders'
}

function prewarmCompleted(): boolean {
  const stats = state.shaderStats
  return !!stats && stats.prewarmLevel === 'complete-core' && stats.finalState === 'finished' &&
    !!stats.stages?.[2]?.complete && !stats.stages[2].skipped
}

/** Keep the completed Stage 3 breakdown visible after a finished prewarm. */
function prewarmVisible(): boolean {
  return prewarmActive() || prewarmCompleted()
}

function stageState(index: 1 | 2 | 3) {
  const stages = state.shaderStats?.stages
  return Array.isArray(stages) ? stages[index - 1] : undefined
}

function stagePct(index: 1 | 2 | 3): number | null {
  const stage = stageState(index)
  if (!stage) return null
  if (stage.complete || stage.skipped) return 100
  if (stage.done == null || stage.total == null || stage.total <= 0) return null
  return Math.min(100, Math.round((Math.min(stage.done, stage.total) / stage.total) * 100))
}

function stageCounter(index: 1 | 2 | 3): string {
  const stage = stageState(index)
  if (!stage) return t('Waiting')
  if (stage.skipped) {
    return stage.skippedReason === 'cancelled' ? t('Canceled') : t('Not requested')
  }
  const locale = getLanguage()
  const done = stage.done != null ? stage.done.toLocaleString(locale) : null
  const total = stage.total != null ? stage.total.toLocaleString(locale) : null
  if (index === 1) {
    return done != null && total != null ? t('{0} / {1} shaders', done, total) : t('Waiting')
  }
  if (index === 2) {
    const included = !!stage.fields?.included
    const count = done != null && total != null ? t('{0} / {1} pipelines', done, total) : t('Waiting')
    return included ? t('Included in Stage 1') + ' · ' + count : count
  }
  if (done == null || total == null) return t('Waiting')
  const count = t('{0} / {1} textures', done, total)
  const cache = stage.fields?.cache_bytes
  return cache != null ? `${count} · ${t('Disk cache')} ${formatBytes(cache)}` : count
}

function categoryLabel(key: string): string {
  if (key === 'roads-world') return t('Roads & World')
  if (key === 'vehicles') return t('Vehicles')
  if (key === 'npcs-characters') return t('NPCs & Characters')
  if (key === 'interiors-buildings') return t('Interiors & Buildings')
  return t('Water & FX')
}

function categoriesHtml(stage?: { complete?: boolean; skipped?: boolean; failed?: number; categories?: Array<{ key: string; processed: number; total: number; cacheBytes: number; failed: number; ready: boolean }> }): string {
  const categories = Array.isArray(stage?.categories) ? stage.categories : []
  if (!categories.length || !stage || stage.skipped) return ''
  const locale = getLanguage()
  return `<div class="prewarm-categories" data-prewarm-categories>` + categories.map(category => {
    const processed = category.processed ?? 0
    const total = category.total ?? 0
    const ready = !!stage.complete && (stage.failed ?? 0) === 0 && (category.failed ?? 0) === 0 && total > 0 && processed >= total
    const pct = total > 0 ? Math.min(100, Math.round((Math.min(processed, total) / total) * 100)) : ready ? 100 : 0
    return `<div class="prewarm-category${ready ? ' is-ready' : ''}" data-prewarm-category="${esc(category.key)}">
      <span class="prewarm-category-name">${esc(categoryLabel(category.key))}</span>
      <span class="prewarm-category-count">${processed.toLocaleString(locale)} / ${total.toLocaleString(locale)}</span>
      <span class="prewarm-category-size">${esc(formatBytes(category.cacheBytes ?? 0))}</span>
      <span class="prewarm-category-state">${ready ? `<span class="prewarm-ready-badge">● ${tx('Ready')}</span>` : `${pct}%`}</span>
    </div>`
  }).join('') + `</div>`
}

function stagesHtml(): string {
  const rows = ([1, 2, 3] as const).map(index => {
    const stage = stageState(index)
    const active = state.shaderStats?.activeStage === index
    const done = !!stage?.complete || !!stage?.skipped
    const cls = done ? (stage?.skipped ? 'skipped' : 'done') : active ? 'active' : 'pending'
    const pct = stagePct(index)
    const categories = index === 3 ? categoriesHtml(stage) : ''
    return `<div class="prewarm-stage is-${cls}" data-prewarm-stage="${index}"${active ? ' aria-current="step"' : ''}>
      <span class="prewarm-stage-dot" aria-hidden="true"></span>
      <span class="prewarm-stage-title">${esc(stage ? t(stageTitle(index)) : '')}</span>
      <span class="prewarm-stage-count">${esc(stageCounter(index))}</span>
      <span class="prewarm-stage-pct">${pct != null ? `${pct}%` : '…'}</span>
    </div>${categories}`
  }).join('')
  return rows
}

function percentText(): string {
  const values = progressValues()
  return values.pct != null ? `${values.pct}%` : ''
}

function progressValues(): {
  done: number | null
  total: number | null
  pct: number | null
  rate: number | null
  etaMs: number | null
  paused: boolean
  activeIndex: 1 | 2 | 3 | null
} {
  const stats = state.shaderStats ?? {}
  const activeIndex: 1 | 2 | 3 | null = stats.activeStage === 1 || stats.activeStage === 2 || stats.activeStage === 3
    ? stats.activeStage
    : null
  let fraction = 0
  let hasStages = false
  for (const index of [1, 2, 3] as const) {
    const stage = stageState(index)
    if (!stage) continue
    hasStages = true
    if (stage.complete || stage.skipped) fraction += 1
    else if (stage.done != null && stage.total != null && stage.total > 0) {
      fraction += Math.min(stage.done, stage.total) / stage.total
    }
  }
  const active = activeIndex ? stageState(activeIndex) : undefined
  const done = active?.done ?? state.process?.done ?? stats.done ?? null
  const total = active?.total ?? state.process?.total ?? stats.total ?? null
  const pct = hasStages
    ? Math.min(100, Math.round((fraction / 3) * 100))
    : done != null && total != null && total > 0
      ? Math.min(100, Math.round((Math.min(done, total) / total) * 100))
      : null
  const elapsed = state.telemetry?.startedAt ? Date.now() - state.telemetry.startedAt : 0
  const fallbackRate = done != null && done > 0 && elapsed > 0 ? done / (elapsed / 1000) : null
  const rate = activeIndex === 3
    ? null
    : active
      ? (active.rate ?? fallbackRate)
      : (stats.rate ?? fallbackRate)
  let etaMs = activeIndex === 3 ? null : active ? active.etaMs : (stats.etaMs ?? null)
  if (activeIndex !== 3 && etaMs == null && done != null && total != null && done > 0 && done < total && elapsed > 0) {
    etaMs = elapsed * (total - done) / done
  }
  return {
    done,
    total,
    pct,
    rate,
    etaMs,
    paused: !!state.prewarmPaused || !!stats.paused,
    activeIndex,
  }
}

function prewarmProgressHtml(): string {
  const active = prewarmActive()
  const visible = prewarmVisible()
  const v = progressValues()
  const paused = v.paused
  const title = paused ? t('Paused') : active ? t('Prewarming shaders, pipelines and textures') : t('Shader preparation finished')
  const pct = v.pct != null ? `${v.pct}%` : '…'
  const rate = v.rate != null ? `${v.rate.toFixed(1)} ${v.activeIndex === 1 ? '/s' : t('PSOs/sec')}` : '-'
  const eta = v.pct === 100
    ? t('Finishing…')
    : v.etaMs != null ? formatDuration(v.etaMs) : t('Estimating…')
  return `<div class="prewarm-progress" id="prewarm-progress" aria-live="polite"${visible ? '' : ' hidden'}>
    <div class="prewarm-progress-head">
      <span class="prewarm-progress-title" id="prewarm-progress-title">${esc(title)}</span>
      <span class="prewarm-progress-pct" id="prewarm-pct">${esc(pct)}</span>
    </div>
    <div class="prewarm-track${v.pct == null ? ' indeterminate' : ''}" id="prewarm-track" role="progressbar"
      aria-label="${tx('Pipeline prewarm progress')}"${v.pct != null ? ` aria-valuenow="${v.pct}"` : ''}>
      <div class="prewarm-fill" id="prewarm-fill" style="width:${v.pct != null ? `${v.pct}%` : '34%'}"></div>
    </div>
    <div class="prewarm-stages" id="prewarm-stages">${stagesHtml()}</div>
    <div class="prewarm-progress-meta">
      <span class="prewarm-metric"><span class="prewarm-metric-label">${tx('Rate')}</span>
        <span id="prewarm-rate">${esc(rate)}</span></span>
      <span class="prewarm-metric"><span class="prewarm-metric-label">${tx('Estimated time remaining')}</span>
        <span id="prewarm-eta">${esc(eta)}</span></span>
    </div>
    <div class="prewarm-progress-actions">
      <button type="button" class="btn sm ghost" data-prewarm-pause${active ? '' : ' disabled'}>${tx(paused ? 'Resume' : 'Pause')}</button>
      <button type="button" class="btn sm ghost" data-prewarm-cancel${active ? '' : ' disabled'}>${tx('Cancel')}</button>
    </div>
  </div>`
}

/** Update the prewarm progress panel in place as worker lines arrive. */
export function updatePrewarmProgress(): void {
  if (typeof document === 'undefined') return
  const panel = document.getElementById('prewarm-progress')
  if (!panel) return
  const active = prewarmActive()
  const visible = prewarmVisible()
  panel.hidden = !visible
  if (!visible) return
  const v = progressValues()
  const title = document.getElementById('prewarm-progress-title')
  const pct = document.getElementById('prewarm-pct')
  const track = document.getElementById('prewarm-track')
  const fill = document.getElementById('prewarm-fill')
  const stages = document.getElementById('prewarm-stages')
  const rate = document.getElementById('prewarm-rate')
  const eta = document.getElementById('prewarm-eta')
  const pause = panel.querySelector<HTMLButtonElement>('[data-prewarm-pause]')
  if (title) title.textContent = v.paused ? t('Paused') : active ? t('Prewarming shaders, pipelines and textures') : t('Shader preparation finished')
  if (pct) pct.textContent = v.pct != null ? `${v.pct}%` : '…'
  if (track) {
    track.classList.toggle('indeterminate', v.pct == null)
    if (v.pct != null) track.setAttribute('aria-valuenow', String(v.pct))
    else track.removeAttribute('aria-valuenow')
  }
  if (fill) fill.style.width = v.pct != null ? `${v.pct}%` : '34%'
  if (stages) stages.innerHTML = stagesHtml()
  if (rate) rate.textContent = v.rate != null ? `${v.rate.toFixed(1)} ${v.activeIndex === 1 ? '/s' : t('PSOs/sec')}` : '-'
  if (eta) {
    eta.textContent = v.pct === 100 ? t('Finishing…')
      : v.etaMs != null ? formatDuration(v.etaMs) : t('Estimating…')
  }
  if (pause) {
    pause.textContent = v.paused ? t('Resume') : t('Pause')
    pause.disabled = !active
  }
  const cancel = panel.querySelector<HTMLButtonElement>('[data-prewarm-cancel]')
  if (cancel) cancel.disabled = !active
}

function statusFor(copy: GameCopy): { label: string; detail: string; cls: string } {
  if (activePrewarm(copy.path)) {
    const pct = percentText()
    const values = progressValues()
    const stage = values.activeIndex ? `${t('Stage {0}/3', values.activeIndex)} · ` : ''
    return { label: t('Preparing shaders'), detail: stage + pct, cls: 'preparing' }
  }
  if (state.prewarmQueue.includes(copy.path)) {
    return { label: t('Prewarm queued'), detail: '', cls: 'queued' }
  }
  const pipelines = (copy.pipelines ?? 0).toLocaleString(getLanguage())
  const prepared = (copy.prepared ?? 0).toLocaleString(getLanguage())
  const stateName = copy.shaders ?? 'never'
  if (stateName === 'ready' && !copyNeedsPrewarm(copy)) {
    const detail = `${t('Pipelines')} ${pipelines}${copy.coreTextures ? ` · ${t('Core textures')}` : ''}`
    return { label: t('Ready'), detail, cls: 'ready' }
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
  const level = prewarmLevel()
  return `<section class="quick-card prewarm-card" aria-labelledby="prewarm-title">
    <div class="section-head prewarm-head">
      <div class="prewarm-heading">
        <h2 class="section-title" id="prewarm-title">${tx('Shader & Pipeline Prewarm')}</h2>
        <span class="prewarm-hint">${tx('Prepare shaders and pipelines before play to reduce stutter.')}</span>
        <span class="prewarm-hint prewarm-level-hint">${esc(prewarmLevelHint(level))}</span>
      </div>
      <div class="prewarm-controls">
        <div class="segmented prewarm-level" role="radiogroup" aria-label="${tx('Prewarm level')}">
          ${levelButton('essential', t('Essential'), locked)}${levelButton('complete', t('Complete (All Shaders & {0})', fullTotal), locked)}${levelButton('complete-core', t('Complete + Core Textures (Zero Pop-In)'), locked)}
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
