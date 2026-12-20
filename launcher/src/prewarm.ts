import { icons } from './controls'
import { getLanguage, t } from './i18n'
import { libraryCopies } from './pages/library'
import { activePrewarm, percentText, prewarmProgressHtml, progressValues } from './progress'
import { tx } from './render'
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
  const counts = state.cacheCounts ?? state.boot?.cacheCounts
  const persisted = (counts?.translatedShaders ?? 0) > 0 && (counts?.pipelineRecords ?? 0) > 0
  if (!persisted && (copy.shaders ?? 'never') !== 'ready') return true
  const level = prewarmLevel()
  if (level === 'essential') {
    return persisted ? false : copy.prepareMode !== 'balanced' && copy.prepareMode !== 'full'
  }
  if (level === 'complete-core') {
    if (!persisted) return copy.prepareMode !== 'full' || !copy.coreTextures
    return (counts?.coreTextures ?? 0) <= 0 || (counts?.detailedTextures ?? 0) <= 0
  }
  return persisted ? false : copy.prepareMode !== 'full'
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
  const counts = state.cacheCounts ?? state.boot?.cacheCounts
  const persisted = (counts?.translatedShaders ?? 0) > 0 && (counts?.pipelineRecords ?? 0) > 0
  const cachedTextures = counts?.completeTextures ?? 0
  const readyCopy = copy.shaders === 'ready' || persisted
  const pipelines = (copy.pipelines || (persisted ? counts?.pipelineRecords ?? 0 : 0)).toLocaleString(getLanguage())
  const prepared = (copy.prepared ?? 0).toLocaleString(getLanguage())
  const stateName = copy.shaders ?? 'never'
  if (readyCopy && !copyNeedsPrewarm(copy)) {
    const textures = cachedTextures > 0 ? ` · ${t('Textures')} ${cachedTextures.toLocaleString(getLanguage())}` : ''
    const detail = `${t('Pipelines')} ${pipelines}${textures}${copy.coreTextures && !textures ? ` · ${t('Core textures')}` : ''}`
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
  const locked = !!state.prewarmPath || !!state.process?.active || state.updateInstalling || !!state.setupBusy || state.runtimeBusy
  const anyNeeds = copies.some(copyNeedsPrewarm)
  const fullTotal = fullPipelineTotal(copies)
  const rows = copies.map(copy => {
    const status = statusFor(copy)
    const active = activePrewarm(copy.path)
    const queued = state.prewarmQueue.includes(copy.path)
    const counts = state.cacheCounts ?? state.boot?.cacheCounts
    const ready = copy.shaders === 'ready' || ((counts?.translatedShaders ?? 0) > 0 && (counts?.pipelineRecords ?? 0) > 0)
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
