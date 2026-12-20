import { invoke } from '@tauri-apps/api/core'
import { icons } from '../../controls'
import { pathIndicator } from '../../render'
import { state } from '../../state'
import type { GameCopy, HomeTree } from '../../types'
import { esc } from '../../ui'
import { pathKey } from '../library'

export async function refreshHomeTree(rescan = false): Promise<boolean> {
  if (state.homeBusy) return false
  state.homeBusy = true
  try {
    state.homeTree = await invoke<HomeTree>(rescan ? 'rescan_home' : 'home_tree', { config: state.config })
    state.cacheCounts = state.homeTree.counts
    return true
  } catch {
    return false
  } finally {
    state.homeBusy = false
  }
}

function homeRootFallback(): string {
  const cache = (state.config?.paths?.cacheDir ?? '').replaceAll('\\', '/').replace(/\/+$/, '')
  const data = (state.config?.paths?.dataDir ?? '').replaceAll('\\', '/').replace(/\/+$/, '')
  if (/\/cache$/i.test(cache) && /\/data$/i.test(data)) return cache.slice(0, -6)
  const exe = (state.config?.paths?.larpExe ?? '').replaceAll('\\', '/')
  const slash = exe.lastIndexOf('/')
  return slash > 0 ? exe.slice(0, slash) : cache || data
}

function count(value: number | undefined): string {
  return (value ?? 0).toLocaleString()
}

function homeTreeRow(label: string, folder: string, path: string, detail: string): string {
  return `<li class="folder-manager-item home-tree-row" data-home-folder="${esc(folder)}">
    <div class="folder-manager-main">
      <div class="folder-manager-title">${esc(label)}</div>
      <bdi dir="ltr" class="folder-manager-path">${esc(path)}</bdi>
      <div class="folder-manager-meta"><span>${esc(detail)}</span></div>
    </div>
    <div class="folder-manager-item-actions">
      <button type="button" class="btn sm ghost" data-home-action="open" data-home-folder="${esc(folder)}"
        aria-label="Open ${esc(label)} folder">Open</button>
    </div>
  </li>`
}

export function renderHomeDirectoryTree(): string {
  const tree = state.homeTree
  const root = tree?.root ?? homeRootFallback()
  const portable = tree?.portable ?? false
  const counts = tree?.counts
  const rescan = `<button type="button" class="btn sm primary" data-home-action="rescan"${state.homeBusy ? ' disabled' : ''}>${icons.refresh}<span>${state.homeBusy ? 'Rescanning…' : 'Rescan All'}</span></button>`
  const rootOpen = `<button type="button" class="btn sm" data-home-action="open" data-home-folder="root">Open Root</button>`
  const categories = counts?.textureCategories ?? [0, 0, 0, 0, 0]
  const texturesMb = Math.round((counts?.textureCacheBytes ?? 0) / 1048576)
  const dstorageMb = Math.round((counts?.dstorageBytes ?? 0) / 1048576)
  const rows = tree ? [
    homeTreeRow('Shaders', 'shaders', tree.shaders, `${count(counts?.translatedShaders)} translated shaders · ${count(counts?.pipelineRecords)} pipelines · ${count(counts?.cacheDxil)} .dxil · ${count(counts?.cacheFiles)} files in cache`),
    homeTreeRow('Textures / DirectStorage', 'textures', tree.textures, `${count(counts?.completeTextures)} Complete Textures (Core ${count(counts?.coreTextures)} · Detailed ${count(counts?.detailedTextures)}) · ${count(counts?.dstorageEntries)} DirectStorage entries (${dstorageMb} MB decoded) · ${texturesMb} MB complete texture cache · Roads ${count(categories[0])} · Vehicles ${count(categories[1])} · NPCs ${count(categories[2])} · Interiors ${count(categories[3])} · Water ${count(categories[4])}`),
    homeTreeRow('Runtimes', 'runtimes', tree.runtimes, `${count(counts?.runtimeFiles)} runtime files`),
    homeTreeRow('Shader Replace', 'shaderReplace', tree.shaderReplace, `${count(counts?.shaderReplaceDxil)} .dxil · ${count(counts?.shaderReplaceFiles)} files`),
    homeTreeRow('Mods', 'mods', tree.mods, `${count(counts?.modFiles)} mod files`),
    homeTreeRow('Saves', 'saves', tree.saves, 'User saves are preserved during migration'),
  ].join('') : '<p class="folder-manager-empty">Scanning KOELSCH_HOME directory tree…</p>'
  return `<section class="folder-manager-section home-directory-tree" aria-label="KOELSCH_HOME Active Directory Tree">
    <div class="folder-manager-head">
      <h4>KOELSCH_HOME Active Directory Tree <span class="home-tree-mode">${portable ? 'Portable' : 'KOELSCH_HOME'}</span></h4>
      <div class="folder-manager-actions">${rescan}${rootOpen}</div>
    </div>
    <div class="folder-manager-item home-tree-root-row">
      <div class="folder-manager-main">
        <div class="folder-manager-title">Active KOELSCH_HOME root</div>
        <bdi dir="ltr" class="folder-manager-path folder-manager-root" id="home-tree-root">${esc(root)}</bdi>
        <div class="folder-manager-meta">
          <span>Cache: <code>${esc(tree?.cache ?? '')}</code></span>
          <span>Data: <code>${esc(tree?.data ?? '')}</code></span>
        </div>
      </div>
    </div>
    <ul class="folder-manager-list">${rows}</ul>
    <div class="home-tree-summary">
      <span>${count(counts?.pipelineRecords)} pipelines</span>
      <span>${count(counts?.translatedShaders)} translated shaders</span>
      <span>${count(counts?.completeTextures)} Complete Textures</span>
      <span>${count(counts?.dxil)} .dxil</span>
      <span>${count(counts?.bin)} .bin</span>
      <span>${count(counts?.dstorageEntries)} DirectStorage entries</span>
      <span>${count(counts?.psoBlobs)} PSO blobs</span>
    </div>
  </section>`
}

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
