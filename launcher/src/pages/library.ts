import { compatibilityReport } from '../api/titles'
import { icons } from '../controls'
import { activeConsoleProfile } from '../graphics-presets'
import { getLanguage, t } from '../i18n'
import { tx } from '../render'
import { state } from '../state'
import type { GameCopy } from '../types'
import { esc } from '../ui'
import './library.css'

const xboxMark = `<svg class="case-xbox-mark" viewBox="0 0 24 24" aria-hidden="true" focusable="false"><circle cx="12" cy="12" r="10" fill="currentColor" opacity=".14"/><circle cx="12" cy="12" r="9.2" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M7.2 6.6c2.2 1.8 3.8 3.8 5.1 5.9 1.4-2.2 3-4.2 5.2-6M6 17.9c2-2.6 3.9-4.6 6.2-6.4 2.2 1.8 4.1 3.8 6.1 6.4" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>`

export function pathKey(path: string): string {
  const normalized = path.replaceAll('\\', '/').replace(/\/+$/, '')
  // Windows paths are case-insensitive; Linux paths are not.
  return state.config?.linux ? normalized : normalized.toLowerCase()
}

export function libraryCopies(): GameCopy[] {
  return state.config.library ?? []
}

export function sortedCopies(): GameCopy[] {
  const copies = [...libraryCopies()]
  const language = getLanguage()
  if (state.librarySort === 'name') {
    copies.sort((a, b) => a.title.localeCompare(b.title, language, { sensitivity: 'base' }))
  } else {
    copies.sort((a, b) => (b.lastPlayed - a.lastPlayed) || (b.added - a.added))
  }
  return copies
}

export function formatLastPlayed(seconds: number): string {
  if (!seconds) return t('Not played yet')
  const date = new Date(seconds * 1000)
  let label: string
  try {
    label = new Intl.DateTimeFormat(getLanguage(), { year: 'numeric', month: 'short', day: 'numeric' }).format(date)
  } catch {
    label = date.toLocaleDateString()
  }
  return t('Last played {0}', label)
}

function caseBadge(active: boolean): string {
  if (!active) return 'SERIES X | S'
  const profile = activeConsoleProfile()
  if (profile === 'ps5-pro') return 'PS5 PRO'
  if (profile === 'series-x') return 'SERIES X'
  if (profile === 'series-s') return 'SERIES S'
  return 'SERIES X | S'
}

function actionButtons(copy: GameCopy, locked: boolean): string {
  const disabled = locked ? ' disabled' : ''
  const prewarmDisabled = locked || state.prewarmQueue.includes(copy.path) ? ' disabled' : ''
  return `<div class="copy-actions" role="group" aria-label="${esc(copy.title)}">
    <button type="button" class="copy-action prewarm" data-prewarm-start="${esc(copy.path)}"
      aria-label="${esc(tx('Prewarm'))}: ${esc(copy.title)}" title="${esc(tx('Prewarm'))}"${prewarmDisabled}>${icons.shaders}</button>
    <button type="button" class="copy-action" data-library-action="rename" data-path="${esc(copy.path)}"
      aria-label="${esc(tx('Rename'))}: ${esc(copy.title)}" title="${esc(tx('Rename'))}"${disabled}>${icons.edit}</button>
    <button type="button" class="copy-action" data-library-action="open-folder" data-path="${esc(copy.path)}"
      aria-label="${esc(tx('Open Folder'))}: ${esc(copy.title)}" title="${esc(tx('Open Folder'))}">${icons.folder}</button>
    <button type="button" class="copy-action danger" data-library-action="remove" data-path="${esc(copy.path)}"
      aria-label="${esc(tx('Remove'))}: ${esc(copy.title)}" title="${esc(tx('Remove'))}"${disabled}>${icons.trash}</button>
  </div>`
}

function caseSleeveHtml(copy: GameCopy, active: boolean): string {
  const fallback = `<span class="copy-case-fallback" aria-hidden="true">
    <span class="case-tray-ring">
      <span class="case-disc"><span class="case-hub"></span></span>
    </span>
  </span>`
  const activeFlag = active
    ? `<span class="copy-active"><span class="copy-active-icon">${icons.check}</span>${tx('Active')}</span>`
    : ''
  return `<span class="case-spine" aria-hidden="true">
      <span class="case-hinge case-hinge-top"></span>
      <span class="case-hinge case-hinge-bottom"></span>
    </span>
    <span class="case-face">
      <span class="case-header">
        <span class="case-brand">${xboxMark}<span class="case-xbox-word">XBOX</span></span>
        <span class="case-badge">${caseBadge(active)}</span>
      </span>
      <span class="copy-art case-sleeve" aria-hidden="true">
        ${fallback}
        <img data-library-art data-path="${esc(copy.path)}" data-kind="cover" alt="" loading="lazy">
      </span>
      ${activeFlag}
    </span>`
}

function compatibilityBadge(copy: GameCopy): string {
  const titleId = (copy.titleId ?? '').toUpperCase()
  return state.libraryBadges[pathKey(copy.path)]
    ?? state.libraryBadges[titleId]
    ?? (titleId === '7952987A' ? 'Verified' : 'Untested')
}

function shaderStatus(copy: GameCopy): { dot: string; label: string } {
  if (copy.shaders === 'ready') return { dot: 'ok', label: tx('Shaders ready') }
  if (copy.shaders === 'partial') return { dot: 'warn', label: tx('Partial') }
  if (copy.shaders === 'needed') return { dot: 'warn', label: tx('Needed') }
  return { dot: 'hollow', label: tx('Not prewarmed') }
}

function cardHtml(copy: GameCopy, active: boolean, locked: boolean): string {
  const renaming = state.libraryRename === copy.path
  if (renaming) {
    return `<article class="copy-card is-renaming${active ? ' is-active' : ''}" data-copy-path="${esc(copy.path)}">
      <div class="copy-rename-sheet">
        <form class="copy-rename" data-library-rename data-path="${esc(copy.path)}">
          <span class="copy-rename-heading">${tx('Rename copy')}</span>
          <input type="text" class="input copy-rename-input" id="library-rename-input" value="${esc(copy.title)}"
            maxlength="80" autocomplete="off" spellcheck="false" placeholder="${tx('Copy name')}"
            aria-label="${tx('Copy name')}"${locked ? ' disabled' : ''}>
          <div class="copy-rename-actions">
            <button type="button" class="btn sm ghost" data-library-action="rename-cancel">${tx('Cancel')}</button>
            <button type="submit" class="btn sm primary"${locked ? ' disabled' : ''}>${tx('Save')}</button>
          </div>
        </form>
      </div>
    </article>`
  }
  const status = shaderStatus(copy)
  const badge = compatibilityBadge(copy)
  const label = `${copy.title}${active ? ` — ${tx('Active')}` : ''}`
  return `<article class="copy-card${active ? ' is-active' : ''}" data-copy-path="${esc(copy.path)}">
    <div class="disc-case-wrap">
      <button type="button" class="copy-select disc-case" data-library-action="select" data-path="${esc(copy.path)}"
        aria-pressed="${active}" aria-label="${esc(label)}" title="${esc(copy.path)}"${locked ? ' disabled' : ''}>
        ${caseSleeveHtml(copy, active)}
      </button>
      ${actionButtons(copy, locked)}
    </div>
    <div class="copy-meta">
      <span class="copy-title">${esc(copy.title)}</span>
      <div class="copy-meta-line">
        <span class="copy-compat" data-copy-path="${esc(copy.path)}" data-badge="${esc(badge)}" title="Compatibility status">${esc(badge)}</span>
        <span class="copy-played">${esc(formatLastPlayed(copy.lastPlayed))}</span>
        <span class="copy-shaders ${copy.shaders ?? 'never'}" title="${esc(status.label)}"><span class="dot ${status.dot}" aria-hidden="true"></span>${esc(status.label)}</span>
      </div>
    </div>
  </article>`
}

function addCopyHtml(locked: boolean): string {
  return `<button type="button" class="copy-empty" data-library-action="add"${locked ? ' disabled' : ''}>
    <span class="copy-empty-plus" aria-hidden="true">+</span>
    <strong class="copy-empty-title">${tx('Add copy')}</strong>
    <span class="copy-empty-hint">${tx('Choose another folder with a copy of the game.')}</span>
  </button>`
}

export function renderLibrary(): string {
  const copies = libraryCopies()
  const activeKey = pathKey(state.config.paths.gameDir)
  const locked = !!state.prewarmPath || !!state.process?.active || state.updateInstalling || !!state.setupBusy || !!state.runtimeBusy
  const sort = state.librarySort
  const sortButton = (value: 'recent' | 'name', label: string): string => `<button type="button" class="seg-btn" role="radio"
    id="library-sort-${value}" data-library-sort="${value}" aria-checked="${sort === value}" tabindex="${sort === value ? 0 : -1}">${tx(label)}</button>`
  const cards = sortedCopies().map(copy => cardHtml(copy, pathKey(copy.path) === activeKey, locked)).join('') + addCopyHtml(locked)
  return `<section class="quick-card library-shelf" aria-labelledby="library-title">
    <div class="section-head library-head">
      <div class="library-heading">
        <h2 class="section-title" id="library-title">${tx('Game copies')}</h2>
        <span class="library-count" aria-hidden="true">${copies.length}</span>
      </div>
      <div class="library-head-tools">
        <div class="segmented library-sort" role="radiogroup" aria-label="${tx('Sort copies')}">
          ${sortButton('recent', 'Recent')}${sortButton('name', 'Name')}
        </div>
        <div class="library-head-actions">
          <button type="button" class="btn sm primary library-add-game" data-library-action="add"${locked ? ' disabled' : ''}>+ ${tx('Add Game')}</button>
          <button type="button" class="btn sm library-scan-folder" data-library-action="add-root"${locked ? ' disabled' : ''}>${icons.folder}<span>${tx('Scan Folder…')}</span></button>
        </div>
      </div>
    </div>
    <div class="copy-grid">${cards}</div>
  </section>`
}

export function focusActiveCopy(): void {
  document.querySelector<HTMLButtonElement>('.copy-card.is-active .copy-select')?.focus({ preventScroll: true })
}

/** Refresh compatibility status badges on all game cards from the automated report. */
export async function refreshLibraryBadges(): Promise<void> {
  try {
    const report = await compatibilityReport(state.config)
    const badges: Record<string, string> = {}
    for (const title of report.titles) badges[title.id.toUpperCase()] = title.badge
    const copies = state.config.library ?? []
    for (let index = 0; index < copies.length; index++) {
      const badge = report.libraryBadges?.[index]
      if (badge) badges[pathKey(copies[index].path)] = badge
    }
    state.libraryBadges = badges
    for (const node of document.querySelectorAll<HTMLElement>('.copy-compat')) {
      const copyPath = node.dataset.copyPath ?? ''
      const titleId = (state.config.library?.find(copy => pathKey(copy.path) === pathKey(copyPath))?.titleId ?? '').toUpperCase()
      const badge = badges[pathKey(copyPath)]
        ?? badges[titleId]
        ?? (titleId === '7952987A' ? 'Verified' : 'Untested')
      node.dataset.badge = badge
      node.textContent = badge
    }
  } catch {
    // Keep the conservative Untested badge when the report is unavailable.
  }
}
