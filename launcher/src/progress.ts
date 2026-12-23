import { getLanguage, t } from './i18n'
import { formatBytes, formatDuration, tx } from './render'
import { state } from './state'
import { esc } from './ui'

export function stageTitle(index: 1 | 2 | 3): string {
  if (index === 1) return t('Stage 1/3: Shaders')
  if (index === 2) return t('Stage 2/3: Pipelines (100k+)')
  return t('Stage 3/3: Detailed Textures')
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
  const stats = state.shaderStats
  if (index === 1 && stats?.scanning) {
    if (stats.scanFiles == null || stats.scanTotalFiles == null || stats.scanTotalFiles <= 0) return null
    const ratio = Math.min(1, Math.min(stats.scanFiles, stats.scanTotalFiles) / stats.scanTotalFiles)
    return Math.round(ratio * 20)
  }
  if (stage.done == null || stage.total == null || stage.total <= 0) return null
  const ratio = Math.min(1, Math.min(stage.done, stage.total) / stage.total)
  return Math.min(100, Math.round((index === 1 ? 0.2 + ratio * 0.8 : ratio) * 100))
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
    const stats = state.shaderStats
    if (stats?.scanning) {
      const files = stats.scanFiles != null ? stats.scanFiles.toLocaleString(locale) : null
      const totalFiles = stats.scanTotalFiles != null ? stats.scanTotalFiles.toLocaleString(locale) : null
      if (files != null && totalFiles != null) return t('{0} / {1} files scanned', files, totalFiles)
      return t('Scanning game shader archives…')
    }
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
  const scanning = !!stats.scanning
  const scanFiles = scanning && stats.scanFiles != null ? stats.scanFiles : null
  const scanTotal = scanning && stats.scanTotalFiles != null ? stats.scanTotalFiles : null
  const scanFraction = scanFiles != null && scanTotal != null && scanTotal > 0
    ? Math.min(1, Math.min(scanFiles, scanTotal) / scanTotal)
    : null
  let fraction = 0
  let hasStages = false
  let stageData = false
  for (const index of [1, 2, 3] as const) {
    const stage = stageState(index)
    if (!stage) continue
    hasStages = true
    if (stage.done != null || stage.total != null || stage.complete || stage.skipped) stageData = true
    if (stage.complete || stage.skipped) fraction += 1
    else if (index === 1 && scanning && stats.activeStage === 1) {
      stageData = true
      if (scanFraction != null) fraction += scanFraction * 0.2
    } else if (stage.done != null && stage.total != null && stage.total > 0) {
      const ratio = Math.min(stage.done, stage.total) / stage.total
      fraction += index === 1 ? 0.2 + ratio * 0.8 : ratio
    }
  }
  const active = activeIndex ? stageState(activeIndex) : undefined
  const done = active?.done ?? state.process?.done ?? stats.done ?? scanFiles ?? null
  const total = active?.total ?? state.process?.total ?? stats.total ?? scanTotal ?? null
  let pct: number | null = null
  if (scanning && scanFraction == null) pct = null
  else if (hasStages && stageData) {
    pct = Math.min(100, Math.round((fraction / 3) * 100))
  } else if (scanFraction != null) {
    pct = Math.min(100, Math.round(scanFraction * 0.2 * 100))
  } else if (done != null && total != null && total > 0) {
    const ratio = Math.min(1, Math.min(done, total) / total)
    const scannedWithTotal = stats.scanFiles != null && stats.scanTotalFiles != null && stats.scanTotalFiles > 0
    pct = Math.min(100, Math.round((scannedWithTotal ? 0.2 + ratio * 0.8 : ratio) * 100))
  }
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

function shaderPreparing(): boolean {
  return !!state.process?.active && state.process.kind === 'shaders'
}

function prewarmRun(): boolean {
  return !!state.prewarmPath || state.shaderStats?.prewarmLevel != null || !!state.prewarmRunLevel
}

function stageProgressPresent(): boolean {
  const stats = state.shaderStats
  if (stats?.activeStage != null) return true
  const stages = stats?.stages
  return Array.isArray(stages) && stages.some(stage =>
    !!stage && (stage.done != null || stage.total != null || stage.complete || stage.skipped))
}

let logsProgressCleared = false

function logsProgressVisible(): boolean {
  const stats = state.shaderStats
  if (!stats) return false
  if (state.process?.active && state.process.kind === 'play') return false
  return shaderPreparing() || stats.done != null || stats.total != null || stats.activeStage != null ||
    stats.finalState != null || stats.warm || stats.compatibility || stats.prewarmLevel != null ||
    stats.prepared != null || stats.scanFiles != null || stageProgressPresent()
}

function logsPanelVisible(): boolean {
  return logsProgressVisible() && !logsProgressCleared
}

/** Hide retained run stats after the console is cleared until new shader lines arrive. */
function setLogsProgressCleared(cleared: boolean): boolean {
  const previous = logsProgressCleared
  logsProgressCleared = cleared
  return previous
}

function logsProgressTitle(active: boolean, prewarmMode: boolean, v: { done: number | null; total: number | null; paused: boolean }): string {
  const stats = state.shaderStats
  if (prewarmMode) {
    if (active && v.paused) return t('Paused')
    if (active) return t('Prewarming shaders, pipelines and textures')
    if (stats?.finalState === 'cancelled' || stats?.cancelled || state.shaderResult?.interrupted) {
      return t('Shader preparation incomplete')
    }
    if (stats?.invalidSummary) return t('Shader preparation incomplete')
    if (stats?.prewarmLevel != null) {
      return stats.prewarmComplete ? t('Shader preparation finished') : t('Shader preparation incomplete')
    }
    const stagesDone = Array.isArray(stats?.stages) && stats.stages.length > 0 &&
      stats.stages.every(stage => !!stage && stage.complete)
    const usable = !!stats?.shadersUsable
    const complete = stagesDone || stats?.finalState === 'finished'
      ? usable
      : v.done != null && v.total != null && v.total > 0 && v.done >= v.total && usable
    return complete ? t('Shader preparation finished') : t('Shader preparation incomplete')
  }
  if (active) {
    if (stats?.compatibility) return t('Translating shaders in compatibility mode')
    if (stats?.scanning) return t('Preparing shaders')
    if (v.done != null && v.total != null && v.total > 0 && v.done >= v.total) return t('Finishing…')
    return t('Preparing shaders')
  }
  const incomplete = !!stats?.cancelled || !!stats?.invalidSummary || !!state.shaderResult?.interrupted ||
    (v.done != null && v.total != null && v.total > 0 &&
      (v.done < v.total || !stats?.shadersUsable))
  return incomplete ? t('Shader preparation incomplete') : t('Shader preparation finished')
}

function logsProgressCellsHtml(v: { done: number | null; total: number | null }): string {
  const stats = state.shaderStats
  const locale = getLanguage()
  const format = (value: number | null | undefined): string => value != null ? value.toLocaleString(locale) : '-'
  const scanning = !!stats?.scanning
  const label = scanning ? stats.label : !prewarmRun() && stats && typeof stats.label === 'string' ? stats.label : 'Processed'
  const progress = scanning && v.done != null && v.total != null
    ? t('{0} / {1} files scanned', format(v.done), format(v.total))
    : v.done != null && v.total != null
      ? `${format(v.done)} / ${format(v.total)}`
      : v.done != null ? format(v.done) : '-'
  const cell = (id: string, title: string, value: string): string =>
    `<div class="shader-counter"><dt>${esc(title)}</dt><dd id="${id}">${esc(value)}</dd></div>`
  return `<dl class="shader-counters logs-progress-counters">
    ${cell('logs-c-progress', t(label), progress)}
    ${scanning
      ? cell('logs-c-shaders', t('Shaders found'), format(stats?.scanUnique))
      : cell('logs-c-cached', t('Cached'), format(stats?.cached))}
    ${cell('logs-c-pipelines', t('Pipelines'), format(stats?.pipelines))}
    ${cell('logs-c-failed', t('Failed'), format(stats?.failureCount))}
  </dl>`
}

function logsProgressRate(active: boolean, v: ReturnType<typeof progressValues>): string {
  if (!active || v.rate == null) return '-'
  return `${v.rate.toFixed(1)} ${v.activeIndex === 1 ? '/s' : t('PSOs/sec')}`
}

function logsProgressEta(active: boolean, v: ReturnType<typeof progressValues>): string {
  if (!active) return '-'
  if (v.pct === 100) return t('Finishing…')
  return v.etaMs != null ? formatDuration(v.etaMs) : t('Estimating…')
}

/** Progress panel for the Logs page, driven by the same log metrics as the console. */
function logsProgressHtml(): string {
  const active = shaderPreparing()
  const prewarmMode = prewarmRun()
  const visible = logsPanelVisible()
  const v = progressValues()
  const paused = v.paused
  const title = logsProgressTitle(active, prewarmMode, v)
  const pct = v.pct != null ? `${v.pct}%` : '…'
  const showStages = prewarmMode || stageProgressPresent()
  return `<div class="prewarm-progress logs-progress" id="logs-progress" aria-live="polite"${visible ? '' : ' hidden'}>
    <div class="prewarm-progress-head">
      <span class="prewarm-progress-title" id="logs-progress-title">${esc(title)}</span>
      <span class="prewarm-progress-pct" id="logs-progress-pct">${esc(pct)}</span>
    </div>
    <div class="prewarm-track${v.pct == null ? ' indeterminate' : ''}" id="logs-progress-track" role="progressbar"
      aria-label="${tx('Shader preparation progress')}"${v.pct != null ? ` aria-valuenow="${v.pct}"` : ''}>
      <div class="prewarm-fill" id="logs-progress-fill" style="width:${v.pct != null ? `${v.pct}%` : '34%'}"></div>
    </div>
    <div class="logs-progress-counts" id="logs-progress-counts">${logsProgressCellsHtml(v)}</div>
    <div class="prewarm-stages" id="logs-progress-stages"${showStages ? '' : ' hidden'}>${stagesHtml()}</div>
    <div class="prewarm-progress-meta">
      <span class="prewarm-metric"><span class="prewarm-metric-label">${tx('Rate')}</span>
        <span id="logs-progress-rate">${esc(logsProgressRate(active, v))}</span></span>
      <span class="prewarm-metric"><span class="prewarm-metric-label">${tx('Estimated time remaining')}</span>
        <span id="logs-progress-eta">${esc(logsProgressEta(active, v))}</span></span>
    </div>
    <div class="prewarm-progress-actions" id="logs-progress-actions"${prewarmMode ? '' : ' hidden'}>
      <button type="button" class="btn sm ghost" data-prewarm-pause${active ? '' : ' disabled'}>${tx(paused ? 'Resume' : 'Pause')}</button>
      <button type="button" class="btn sm ghost" data-prewarm-cancel${active ? '' : ' disabled'}>${tx('Cancel')}</button>
    </div>
  </div>`
}

/** Keep the Logs progress panel in step with log lines and process state. */
function updateLogsProgress(): void {
  if (typeof document === 'undefined') return
  const panel = document.getElementById('logs-progress')
  if (!panel) return
  const active = shaderPreparing()
  const prewarmMode = prewarmRun()
  const visible = logsPanelVisible()
  panel.hidden = !visible
  if (!visible) return
  const v = progressValues()
  const title = document.getElementById('logs-progress-title')
  const pct = document.getElementById('logs-progress-pct')
  const track = document.getElementById('logs-progress-track')
  const fill = document.getElementById('logs-progress-fill')
  const counts = document.getElementById('logs-progress-counts')
  const stages = document.getElementById('logs-progress-stages')
  const rate = document.getElementById('logs-progress-rate')
  const eta = document.getElementById('logs-progress-eta')
  const actions = document.getElementById('logs-progress-actions')
  if (title) title.textContent = logsProgressTitle(active, prewarmMode, v)
  if (pct) pct.textContent = v.pct != null ? `${v.pct}%` : '…'
  if (track) {
    track.classList.toggle('indeterminate', v.pct == null)
    if (v.pct != null) track.setAttribute('aria-valuenow', String(v.pct))
    else track.removeAttribute('aria-valuenow')
  }
  if (fill) fill.style.width = v.pct != null ? `${v.pct}%` : '34%'
  if (counts) counts.innerHTML = logsProgressCellsHtml(v)
  const showStages = prewarmMode || stageProgressPresent()
  if (stages) {
    stages.hidden = !showStages
    if (showStages) {
      const html = stagesHtml()
      if (stages.innerHTML !== html) stages.innerHTML = html
    }
  }
  if (actions) actions.hidden = !prewarmMode
  if (rate) rate.textContent = logsProgressRate(active, v)
  if (eta) eta.textContent = logsProgressEta(active, v)
  const pause = panel.querySelector<HTMLButtonElement>('[data-prewarm-pause]')
  if (pause) {
    pause.textContent = v.paused ? t('Resume') : t('Pause')
    pause.disabled = !active
  }
  const cancel = panel.querySelector<HTMLButtonElement>('[data-prewarm-cancel]')
  if (cancel) cancel.disabled = !active
}

/** Update the prewarm progress panel in place as worker lines arrive. */
export function updatePrewarmProgress(): void {
  if (typeof document === 'undefined') return
  const panel = document.getElementById('prewarm-progress')
  if (panel) {
    const active = prewarmActive()
    const visible = prewarmVisible()
    panel.hidden = !visible
    if (visible) {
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
  }
  updateLogsProgress()
}

export {
  activePrewarm,
  categoriesHtml,
  categoryLabel,
  logsProgressHtml,
  logsPanelVisible,
  percentText,
  prewarmActive,
  prewarmCompleted,
  prewarmProgressHtml,
  prewarmVisible,
  progressValues,
  setLogsProgressCleared,
  stageCounter,
  stagePct,
  stageState,
  stagesHtml,
  updateLogsProgress,
}
