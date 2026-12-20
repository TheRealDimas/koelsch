import { icons } from '../../controls'
import { pathIndicator } from '../../render'
import { state } from '../../state'
import type { GameCopy } from '../../types'
import { esc } from '../../ui'
import { pathKey } from '../library'

function copyLocked(): boolean {
  return !!state.prewarmPath || !!state.process?.active || state.updateInstalling || !!state.setupBusy || !!state.runtimeBusy
}

function copyRow(copy: GameCopy, activeKey: string, locked: boolean): string {
  const active = pathKey(copy.path) === activeKey
  const ready = copy.ready !== false
  const exe = copy.executable ? copy.executable.replaceAll('\\', '/') : 'Not detected'
  const titleId = copy.titleId || 'Unknown'
  const disabled = locked ? ' disabled' : ''
  return `<li class="folder-manager-item" data-copy-path="${esc(copy.path)}">
    <div class="folder-manager-main">
      <div class="folder-manager-title">
        <span>${esc(copy.title)}</span>
        <span class="folder-manager-status ${ready ? 'is-ready' : 'is-missing'}"><span aria-hidden="true">●</span> ${ready ? 'Ready' : 'Missing'}</span>
        ${active ? '<span class="folder-manager-active">Active</span>' : ''}
      </div>
      <bdi dir="ltr" class="folder-manager-path">${esc(copy.path)}</bdi>
      <div class="folder-manager-meta">
        <span>EXE: <code>${esc(exe)}</code></span>
        <span>TitleId: <code>${esc(titleId)}</code></span>
        ${copy.scanRoot ? '<span>From library root</span>' : ''}
      </div>
    </div>
    <div class="folder-manager-item-actions">
      ${!active ? `<button type="button" class="btn sm" data-library-action="select" data-path="${esc(copy.path)}"${disabled}>Use</button>` : ''}
      <button type="button" class="btn sm ghost danger" data-library-action="remove" data-path="${esc(copy.path)}"
        aria-label="Remove ${esc(copy.title)}"${disabled}>Remove</button>
    </div>
  </li>`
}

function rootRow(root: string, copies: GameCopy[], locked: boolean): string {
  const count = copies.filter(copy => copy.scanRoot && pathKey(copy.scanRoot) === pathKey(root)).length
  const disabled = locked ? ' disabled' : ''
  return `<li class="folder-manager-item folder-root-item" data-root-path="${esc(root)}">
    <div class="folder-manager-main">
      <bdi dir="ltr" class="folder-manager-path folder-manager-root">${esc(root)}</bdi>
      <div class="folder-manager-meta"><span>${count} ${count === 1 ? 'title' : 'titles'} found</span><span>Scans subdirectories for MicrosoftGame.Config or .exe</span></div>
    </div>
    <div class="folder-manager-item-actions">
      <button type="button" class="btn sm ghost danger" data-library-action="remove-root" data-path="${esc(root)}"
        aria-label="Remove library root ${esc(root)}"${disabled}>Remove</button>
    </div>
  </li>`
}

export function renderGameFoldersManager(): string {
  const copies = state.config.library ?? []
  const roots = state.config.libraryRoots ?? []
  const activeKey = pathKey(state.config.paths.gameDir || '')
  const locked = copyLocked()
  const disabled = locked ? ' disabled' : ''
  const status = pathIndicator('gameDir')
  const copyRows = copies.length
    ? copies.map(copy => copyRow(copy, activeKey, locked)).join('')
    : '<p class="folder-manager-empty">No game folders added yet. Use “+ Add Game Folder” to add any Xbox Series game folder.</p>'
  const rootRows = roots.length
    ? roots.map(root => rootRow(root, copies, locked)).join('')
    : '<p class="folder-manager-empty">No library roots added yet. Add a parent folder such as E:\\Games.</p>'
  return `<div class="setting-row is-path-row game-folders-row" id="path-gameDir" tabindex="-1" data-row-key="gameDir">
    <div class="setting-info game-folders-info">
      <div class="setting-label-row">
        <span class="${status.dot}" id="path-dot-gameDir"></span>
        <span class="setting-label">Game Folders &amp; Library Roots</span>
        <span class="${status.label}" id="path-state-gameDir">${esc(status.detail)}</span>
      </div>
      <p class="setting-desc">Add unlimited Xbox Series game folders with a detected executable, or scan parent folders for valid titles.</p>
      <section class="folder-manager-section" aria-label="Added Game Folders (Unlimited)">
        <div class="folder-manager-head">
          <h4>Added Game Folders (Unlimited)</h4>
          <div class="folder-manager-actions">
            <button type="button" class="btn sm primary" id="add-game-folder" data-library-action="add"${disabled}>+ Add Game Folder</button>
          </div>
        </div>
        <ul class="folder-manager-list">${copyRows}</ul>
      </section>
      <section class="folder-manager-section" aria-label="Library Scan Folders (Optional Root Directories)">
        <div class="folder-manager-head">
          <h4>Library Scan Folders (Optional Root Directories)</h4>
          <div class="folder-manager-actions">
            <button type="button" class="btn sm ghost" id="scan-library-roots" data-library-action="scan-roots"${disabled || !roots.length ? ' disabled' : ''}>${icons.refresh}<span>Rescan</span></button>
            <button type="button" class="btn sm" id="add-library-root" data-library-action="add-root"${disabled}>+ Add Library Root</button>
          </div>
        </div>
        <p class="setting-desc">Parent folders such as E:\\Games. Subdirectories with MicrosoftGame.Config or an .exe are added to the library automatically.</p>
        <ul class="folder-manager-list">${rootRows}</ul>
      </section>
    </div>
  </div>`
}
