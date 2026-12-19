import { icons } from '../controls'
import { getLanguage, t } from '../i18n'
import { tx } from '../render'
import { state } from '../state'
import type { GameCopy } from '../types'
import { esc } from '../ui'
import './library.css'

const plusIcon = `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true"><path d="M8 3.2v9.6M3.2 8h9.6"/></svg>`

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

function consoleName(console: string): string {
  return console === 'series-x' ? 'Series X' : 'Series S'
}

function actionButtons(copy: GameCopy, locked: boolean): string {
  const disabled = locked ? ' disabled' : ''
  return `<div class="copy-actions">
    <button type="button" class="copy-action" data-library-action="rename" data-path="${esc(copy.path)}"
      aria-label="${esc(tx('Rename copy'))}: ${esc(copy.title)}" title="${esc(tx('Rename copy'))}"${disabled}>${icons.edit}</button>
    <button type="button" class="copy-action danger" data-library-action="remove" data-path="${esc(copy.path)}"
      aria-label="${esc(tx('Remove copy'))}: ${esc(copy.title)}" title="${esc(tx('Remove copy'))}"${disabled}>${icons.trash}</button>
  </div>`
}

function cardHtml(copy: GameCopy, active: boolean, locked: boolean): string {
  const renaming = state.libraryRename === copy.path
  if (renaming) {
    return `<article class="copy-card is-renaming${active ? ' is-active' : ''}" data-copy-path="${esc(copy.path)}">
      <form class="copy-rename" data-library-rename data-path="${esc(copy.path)}">
        <input type="text" class="input copy-rename-input" id="library-rename-input" value="${esc(copy.title)}"
          maxlength="80" autocomplete="off" spellcheck="false" placeholder="${tx('Copy name')}"
          aria-label="${tx('Copy name')}"${locked ? ' disabled' : ''}>
        <div class="copy-rename-actions">
          <button type="button" class="btn sm ghost" data-library-action="rename-cancel">${tx('Cancel')}</button>
          <button type="submit" class="btn sm primary"${locked ? ' disabled' : ''}>${tx('Save')}</button>
        </div>
      </form>
    </article>`
  }
  const shaderState = copy.shaders && copy.shaders !== 'never'
    ? `<span class="copy-shaders ${copy.shaders}">${tx(copy.shaders === 'ready' ? 'Shaders ready' : copy.shaders === 'partial' ? 'Partial' : 'Needed')}</span>`
    : ''
  return `<article class="copy-card${active ? ' is-active' : ''}" data-copy-path="${esc(copy.path)}">
    <button type="button" class="copy-select" data-library-action="select" data-path="${esc(copy.path)}"
      aria-pressed="${active}"${locked ? ' disabled' : ''}>
      <span class="copy-art" aria-hidden="true">
        <img data-library-art data-path="${esc(copy.path)}" data-kind="wide" alt="" loading="lazy">
      </span>
      <span class="copy-title">${esc(copy.title)}</span>
      <bdi dir="ltr" class="copy-path">${esc(copy.path)}</bdi>
      <span class="copy-foot">
        <span class="copy-console">${consoleName(copy.console)}</span>
        <span class="copy-played">${esc(formatLastPlayed(copy.lastPlayed))}</span>
        ${shaderState}
        ${active ? `<span class="copy-active"><span class="copy-active-icon">${icons.check}</span>${tx('Active')}</span>` : ''}
      </span>
    </button>
    ${actionButtons(copy, locked)}
  </article>`
}

function addCardHtml(locked: boolean): string {
  return `<button type="button" class="copy-card copy-add" data-library-action="add"${locked ? ' disabled' : ''}>
    <span class="copy-add-plus" aria-hidden="true">${plusIcon}</span>
    <span class="copy-add-copy">
      <span class="copy-add-title">${tx('Add copy')}</span>
      <span class="copy-add-hint">${tx('Choose another folder with a copy of the game.')}</span>
    </span>
  </button>`
}

export function renderLibrary(): string {
  const copies = libraryCopies()
  if (!copies.length) return ''
  const activeKey = pathKey(state.config.paths.gameDir)
  const locked = !!state.prewarmPath || !!state.process?.active || state.updateInstalling || !!state.setupBusy || !!state.runtimeBusy
  const sort = state.librarySort
  const sortButton = (value: 'recent' | 'name', label: string): string => `<button type="button" class="seg-btn" role="radio"
    id="library-sort-${value}" data-library-sort="${value}" aria-checked="${sort === value}" tabindex="${sort === value ? 0 : -1}">${tx(label)}</button>`
  const cards = sortedCopies().map(copy => cardHtml(copy, pathKey(copy.path) === activeKey, locked)).join('')
  return `<section class="quick-card library-shelf" aria-labelledby="library-title">
    <div class="section-head library-head">
      <div class="library-heading">
        <h2 class="section-title" id="library-title">${tx('Game copies')}</h2>
        <span class="library-count" aria-hidden="true">${copies.length}</span>
      </div>
      <div class="segmented library-sort" role="radiogroup" aria-label="${tx('Sort copies')}">
        ${sortButton('recent', 'Recent')}${sortButton('name', 'Name')}
      </div>
    </div>
    <div class="copy-grid">${cards}${addCardHtml(locked)}</div>
  </section>`
}

export function focusActiveCopy(): void {
  document.querySelector<HTMLButtonElement>('.copy-card.is-active .copy-select')?.focus({ preventScroll: true })
}
