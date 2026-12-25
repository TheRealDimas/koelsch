import { type DiagnosticStatus } from './api/diagnostics'
import { setNotice } from './feedback'
import { t } from './i18n'
import { refreshSettings, saveConfig } from './persistence'
import { refreshReady } from './paths'
import { beginPreparation, cancelPreparation, setPlayWhenDone } from './preparation'
import { el, isBusyProcess, tx } from './render'
import { state } from './state'
import type { Config, GameCopy, ProcessStatus } from './types'
import { esc } from './ui'
import { type Page, views } from './views'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { open } from '@tauri-apps/plugin-dialog'
import './library.css'

type Level = 'essential' | 'complete'
type PrewarmOutcome = 'completed' | 'failed' | 'cancelled'

interface QueueItem {
  path: string
  title: string
}

interface ActiveRun {
  path: string
  title: string
  level: Level
  fromQueue: boolean
}

let listenerReady: Promise<void> | undefined
let busy = false
let activeRun: ActiveRun | undefined
let queue: QueueItem[] = []
let queueRunning = false
let queueLevel: Level = 'essential'
let queueDone = 0

const key = (path: string) => (state.config?.linux ? path : path.toLowerCase())

function activeCopy(config: Config = state.config): GameCopy | undefined {
  return config.library?.find(copy => key(copy.path) === key(config.paths.gameDir))
}

/** True when the running prewarm prepares the active copy, or no library run owns it. */
export function prewarmUsesActiveCopy(): boolean {
  return !activeRun || !state.config || key(activeRun.path) === key(state.config.paths.gameDir)
}

function levelFor(config: Config = state.config): Level {
  return config.prewarmLevel === 'complete' ? 'complete' : 'essential'
}

function prepareMode(level: Level): 'balanced' | 'full' {
  return level === 'complete' ? 'full' : 'balanced'
}

function stateLabel(copy: GameCopy): string {
  if (!copy.ready) return tx('Not found')
  switch (copy.prewarmState) {
    case 'ready':
      return copy.prewarmLevel === levelFor() ? tx('Prewarm ready') : tx('Prewarm needed')
    case 'partial':
      return tx('Prewarm partial')
    case 'needed':
      return tx('Prewarm needed')
    default:
      return tx('Not prewarmed')
  }
}

function prewarmDetail(copy: GameCopy): string {
  if (copy.prewarmState === 'never' || !copy.prewarmAt) return ''
  const level = copy.prewarmLevel === 'complete' ? tx('Complete') : tx('Essential')
  const count = copy.prewarmTotal > 0
    ? ` · ${copy.prewarmPrepared.toLocaleString()} / ${copy.prewarmTotal.toLocaleString()}`
    : ''
  return `${level}${count}`
}

function busyLocked(): boolean {
  return busy || state.starting || isBusyProcess() || state.stopping || state.runtimeBusy || state.updateInstalling
}

function redraw(): void {
  if (state.tab === 'Library') views.renderPane()
  views.updateChrome()
}

function adopt(next: Config): void {
  state.config = next
  redraw()
}

async function refreshLibrary(): Promise<void> {
  if (busy || isBusyProcess()) return
  busy = true
  redraw()
  try {
    adopt(await invoke<Config>('library_refresh', { config: state.config }))
    await refreshReady()
    void refreshSettings()
  } catch (error) {
    setNotice(error, true)
  } finally {
    busy = false
    redraw()
  }
}

async function addGame(): Promise<void> {
  if (busyLocked()) return
  const selected = await open({ directory: true, multiple: false })
  if (typeof selected !== 'string' || !selected) return
  busy = true
  redraw()
  try {
    const next = await invoke<Config>('library_add', { config: state.config, path: selected })
    adopt(next)
    await refreshReady()
    void refreshSettings()
    setNotice(t('Game added to the library.'))
  } catch (error) {
    setNotice(error, true)
  } finally {
    busy = false
    redraw()
  }
}

async function addRoot(): Promise<void> {
  if (busyLocked()) return
  const selected = await open({ directory: true, multiple: false })
  if (typeof selected !== 'string' || !selected) return
  busy = true
  redraw()
  try {
    adopt(await invoke<Config>('library_add_root', { config: state.config, path: selected }))
  } catch (error) {
    setNotice(error, true)
  } finally {
    busy = false
    redraw()
  }
}

async function scanRoots(): Promise<void> {
  if (busyLocked()) return
  busy = true
  redraw()
  try {
    const [next, added] = await invoke<[Config, number]>('library_scan_roots', { config: state.config })
    adopt(next)
    await refreshReady()
    setNotice(added > 0
      ? t('{0} game folder(s) added to the library.', added)
      : t('No new game folders were found.'))
  } catch (error) {
    setNotice(error, true)
  } finally {
    busy = false
    redraw()
  }
}

async function selectCopy(copy: GameCopy): Promise<boolean> {
  try {
    adopt(await invoke<Config>('library_select', { config: state.config, path: copy.path }))
    await refreshReady()
    void refreshSettings()
    return true
  } catch (error) {
    setNotice(error, true)
    return false
  }
}

async function removeCopy(copy: GameCopy): Promise<void> {
  if (busyLocked()) return
  if (!window.confirm(t('Remove {0} from the library? Its files are not deleted.', copy.title))) return
  busy = true
  redraw()
  try {
    adopt(await invoke<Config>('library_remove', { config: state.config, path: copy.path }))
    await refreshReady()
    void refreshSettings()
  } catch (error) {
    setNotice(error, true)
  } finally {
    busy = false
    redraw()
  }
}

async function renameCopy(copy: GameCopy): Promise<void> {
  if (busyLocked()) return
  const title = window.prompt(t('Game name'), copy.title)
  if (title === null) return
  try {
    adopt(await invoke<Config>('library_rename', { config: state.config, path: copy.path, title }))
  } catch (error) {
    setNotice(error, true)
  }
}

async function removeRoot(root: string): Promise<void> {
  if (busyLocked()) return
  try {
    adopt(await invoke<Config>('library_remove_root', { config: state.config, path: root }))
  } catch (error) {
    setNotice(error, true)
  }
}

async function savePrewarmSetting(patch: Partial<Pick<Config, 'prewarmLevel' | 'prewarmAuto' | 'prewarmWorkers'>>): Promise<void> {
  Object.assign(state.config, patch)
  try {
    await saveConfig('Prewarm settings')
  } catch (error) {
    setNotice(error, true)
  }
  redraw()
}

async function startRun(
  copy: GameCopy,
  level: Level,
  options: { playAfter?: boolean; fromQueue?: boolean } = {},
): Promise<boolean> {
  if (!copy.ready) {
    setNotice(t('The game executable was not found in that folder.'), true)
    return false
  }
  if (isBusyProcess() || state.starting || state.updateInstalling) return false
  busy = true
  try {
    // Prewarm the target copy without changing the persisted active copy.
    const runConfig = structuredClone(state.config)
    runConfig.paths.gameDir = copy.path
    runConfig.launch.prepareMode = prepareMode(level)
    activeRun = { path: copy.path, title: copy.title, level, fromQueue: !!options.fromQueue }
    // Readiness tracking belongs to the active copy. A queue run of another
    // copy must not mark the active copy as prepared.
    if (prewarmUsesActiveCopy()) beginPreparation(prepareMode(level))
    setPlayWhenDone(!!options.playAfter)
    state.starting = true
    redraw()
    await invoke<void>('start_process', { config: runConfig, kind: 'shaders', changes: {} })
    return true
  } catch (error) {
    activeRun = undefined
    cancelPreparation()
    setPlayWhenDone(false)
    setNotice(error, true)
    return false
  } finally {
    state.starting = false
    busy = false
    redraw()
  }
}

async function prewarmCopy(copy: GameCopy): Promise<void> {
  if (busyLocked() || queueRunning) return
  await startRun(copy, levelFor(), { fromQueue: false })
}

export async function startPrewarmForPlay(): Promise<void> {
  if (busyLocked()) return
  const copy = activeCopy()
  if (!copy) return
  await startRun(copy, levelFor(), { playAfter: true, fromQueue: false })
}

export function needsPrewarmBeforePlay(): boolean {
  const config = state.config
  if (!config?.prewarmAuto) return false
  const copy = activeCopy(config)
  if (!copy || !copy.ready) return false
  return copy.prewarmState !== 'ready' || copy.prewarmLevel !== levelFor(config)
}

async function startQueue(): Promise<void> {
  if (busyLocked() || queueRunning) return
  const copies = (state.config.library ?? []).filter(copy => copy.ready)
  if (!copies.length) {
    setNotice(t('Add a ready game to the library first.'))
    return
  }
  const level = levelFor()
  queue = copies.map(copy => ({ path: copy.path, title: copy.title }))
  queueLevel = level
  queueDone = 0
  queueRunning = true
  redraw()
  await advanceQueue()
}

async function advanceQueue(): Promise<void> {
  if (!queueRunning) return
  while (queue.length && !isBusyProcess() && !state.starting && !state.updateInstalling) {
    const next = queue.shift()!
    const copy = state.config.library?.find(item => key(item.path) === key(next.path))
    if (!copy || !copy.ready) continue
    const started = await startRun(copy, queueLevel, { fromQueue: true })
    if (started) return
    queueRunning = false
    redraw()
    return
  }
  if (!queue.length) {
    queueRunning = false
    setNotice(t('Prewarm queue finished.'))
    redraw()
  }
}

async function cancelActive(): Promise<void> {
  if (!activeRun) return
  try {
    await invoke<void>('stop_process')
  } catch (error) {
    setNotice(error, true)
  }
}

async function cancelQueue(): Promise<void> {
  queue = []
  queueRunning = false
  await cancelActive()
}

function outcomeOf(status: ProcessStatus): PrewarmOutcome {
  if (status.cancelled) return 'cancelled'
  if (status.failed) return 'failed'
  return 'completed'
}

async function finishRun(status: ProcessStatus): Promise<void> {
  const run = activeRun
  activeRun = undefined
  if (!run) return
  const outcome = outcomeOf(status)
  const stats = state.shaderStats
  const prepared = stats.done ?? 0
  const total = stats.total ?? 0
  const copy = state.config.library?.find(item => key(item.path) === key(run.path))
  const before = copy?.prewarmPrepared ?? 0
  const beforeTotal = copy?.prewarmTotal ?? 0
  try {
    const next = await invoke<Config>('library_record_prewarm', {
      config: state.config,
      path: run.path,
      level: run.level,
      prepared: stats.done ?? before,
      total: stats.total ?? beforeTotal,
      outcome,
    })
    state.config = next
  } catch (error) {
    setNotice(error, true)
  }
  if (run.fromQueue) {
    queueDone += 1
  }
  if (outcome === 'completed') {
    const label = run.level === 'complete' ? t('Complete') : t('Essential')
    setNotice(prepared > 0 && total > 0
      ? t('Prewarm finished for {0} ({1}): {2} of {3} shaders.', run.title, label, prepared, total)
      : t('Prewarm finished for {0}.', run.title))
  } else {
    if (outcome === 'cancelled') setNotice(t('Prewarm canceled for {0}.', run.title))
    else setNotice(t('Prewarm failed for {0}. Check Logs for details.', run.title), true)
  }
  redraw()
  if (queueRunning) {
    if (outcome === 'cancelled') {
      queueRunning = false
      queue = []
      redraw()
    } else {
      await advanceQueue()
    }
  }
}

export function initLibraryRuntime(): Promise<void> {
  if (listenerReady) return listenerReady
  listenerReady = (async () => {
    await listen<DiagnosticStatus>('process-status', ({ payload }) => {
      if (!state.config || payload.kind !== 'shaders' || payload.active) return
      if (!activeRun) return
      void finishRun(payload)
    })
  })()
  return listenerReady
}

function renderCopy(copy: GameCopy): string {
  const active = key(copy.path) === key(state.config.paths.gameDir)
  const running = activeRun && key(activeRun.path) === key(copy.path)
  const locked = busyLocked() || queueRunning
  const detail = prewarmDetail(copy)
  const stateClass = copy.ready ? `is-${copy.prewarmState || 'never'}` : 'is-missing'
  return `
    <article class="lib-card${active ? ' is-active' : ''}" data-path="${esc(copy.path)}">
      <div class="lib-card-main">
        <div class="lib-card-head">
          <h3>${esc(copy.title || 'Game')}</h3>
          ${active ? `<span class="lib-tag active">${tx('Active')}</span>` : ''}
          <span class="lib-tag ${stateClass}">${esc(stateLabel(copy))}</span>
        </div>
        <div class="lib-path" title="${esc(copy.path)}">${esc(copy.path)}</div>
        <div class="lib-meta">
          <span>${tx('Title ID')}: <b>${esc(copy.titleId || '—')}</b></span>
          <span>${tx('Executable')}: <b>${esc(copy.executable.split(/[\\/]/).pop() || '—')}</b></span>
          ${detail ? `<span>${esc(detail)}</span>` : ''}
          ${running ? `<span class="lib-running">${tx('Prewarming…')}</span>` : ''}
        </div>
      </div>
      <div class="lib-actions">
        ${active ? '' : `<button type="button" class="btn sm primary" data-lib-action="select" data-path="${esc(copy.path)}" ${locked || !copy.ready ? 'disabled' : ''}>${tx('Use')}</button>`}
        <button type="button" class="btn sm" data-lib-action="prewarm" data-path="${esc(copy.path)}" ${locked || !copy.ready || running ? 'disabled' : ''}>${tx('Prewarm')}</button>
        <button type="button" class="btn sm ghost" data-lib-action="open" data-path="${esc(copy.path)}" ${!copy.ready ? 'disabled' : ''}>${tx('Open folder')}</button>
        <button type="button" class="btn sm ghost" data-lib-action="rename" data-path="${esc(copy.path)}" ${locked ? 'disabled' : ''}>${tx('Rename')}</button>
        <button type="button" class="btn sm ghost danger" data-lib-action="remove" data-path="${esc(copy.path)}" ${locked ? 'disabled' : ''}>${tx('Remove')}</button>
      </div>
    </article>`
}

function renderPrewarmPanel(): string {
  const config = state.config
  const level = levelFor(config)
  const locked = busyLocked()
  const roots = config.libraryRoots ?? []
  const copies = config.library ?? []
  const active = activeRun
  const progress = queueRunning
    ? `<div class="lib-queue-status">${tx('Queue: {0} remaining · {1} done', queue.length, queueDone)}</div>`
    : active
      ? `<div class="lib-queue-status">${tx('Prewarming {0}…', active.title)}</div>`
      : ''
  const workers = config.prewarmWorkers ?? 'auto'
  return `
    <section class="lib-panel">
      <div class="lib-panel-head">
        <div>
          <h2>${tx('Library')}</h2>
          <p>${tx('Add game folders, keep several copies and pre-warm shaders before play.')}</p>
        </div>
        <div class="lib-toolbar">
          <button type="button" class="btn sm primary" data-lib-action="add" ${locked ? 'disabled' : ''}>${tx('Add game folder')}</button>
          <button type="button" class="btn sm" data-lib-action="add-root" ${locked ? 'disabled' : ''}>${tx('Add library folder')}</button>
          <button type="button" class="btn sm" data-lib-action="scan" ${locked || !roots.length ? 'disabled' : ''}>${tx('Scan folders')}</button>
          <button type="button" class="btn sm ghost" data-lib-action="refresh" ${locked ? 'disabled' : ''}>${tx('Refresh')}</button>
        </div>
      </div>
      ${roots.length ? `<div class="lib-roots">${roots.map(root => `
        <span class="lib-root" title="${esc(root)}">${esc(root)}
          <button type="button" class="lib-root-x" data-lib-action="remove-root" data-root="${esc(root)}" aria-label="${esc(tx('Remove library folder'))}" ${locked ? 'disabled' : ''}>×</button>
        </span>`).join('')}</div>` : ''}
      <div class="lib-prewarm">
        <div class="lib-field">
          <span class="lib-field-label">${tx('Prewarm level')}</span>
          <div class="lib-segmented" role="radiogroup" aria-label="${esc(tx('Prewarm level'))}">
            <button type="button" role="radio" aria-checked="${level === 'essential'}" data-lib-level="essential" ${locked ? 'disabled' : ''}>${tx('Essential')}</button>
            <button type="button" role="radio" aria-checked="${level === 'complete'}" data-lib-level="complete" ${locked ? 'disabled' : ''}>${tx('Complete')}</button>
          </div>
          <small>${level === 'complete'
            ? tx('Complete checks a host pipeline for every translated shader. It takes longer.')
            : tx('Essential translates shaders and warms compute and drawn pipelines. It is faster.')}</small>
        </div>
        <div class="lib-field">
          <label class="lib-field-label" for="lib-workers">${tx('Worker intensity')}</label>
          <select id="lib-workers" ${locked ? 'disabled' : ''}>
            <option value="auto" ${workers === 'auto' ? 'selected' : ''}>${tx('Auto')}</option>
            <option value="gentle" ${workers === 'gentle' ? 'selected' : ''}>${tx('Gentle')}</option>
            <option value="quiet" ${workers === 'quiet' ? 'selected' : ''}>${tx('Quiet')}</option>
            <option value="fast" ${workers === 'fast' ? 'selected' : ''}>${tx('Fast')}</option>
          </select>
        </div>
        <div class="lib-field">
          <label class="lib-check" for="lib-auto">
            <input type="checkbox" id="lib-auto" ${config.prewarmAuto ? 'checked' : ''} ${locked ? 'disabled' : ''}>
            <span>${tx('Pre-warm automatically before Play')}</span>
          </label>
          <small>${tx('When this is on, Play prepares shaders first if the active game is not ready.')}</small>
        </div>
        <div class="lib-field lib-field-actions">
          <button type="button" class="btn sm primary" data-lib-action="prewarm-all" ${locked || !copies.some(copy => copy.ready) ? 'disabled' : ''}>${tx('Prewarm all')}</button>
          ${active || queueRunning
            ? `<button type="button" class="btn sm" data-lib-action="cancel" ${state.stopping ? 'disabled' : ''}>${tx('Cancel')}</button>`
            : ''}
          ${progress}
        </div>
      </div>
    </section>`
}

function renderLibrary(): string {
  const copies = state.config.library ?? []
  const body = copies.length
    ? copies.map(renderCopy).join('')
    : `<div class="lib-empty">
        <h3>${tx('No games yet')}</h3>
        <p>${tx('Add a game folder with a MicrosoftGame.Config manifest or an Xbox Series executable. You can add as many games and copies as you need.')}</p>
        <button type="button" class="btn primary" data-lib-action="add" ${busyLocked() ? 'disabled' : ''}>${tx('Add game folder')}</button>
      </div>`
  return `
    <div class="library-page">
      ${renderPrewarmPanel()}
      <div class="lib-list-head">
        <h2>${tx('Games ({0})', copies.length)}</h2>
        <span class="lib-server-note">${tx('Each TitleId keeps its own shader cache. The reference title keeps the KOELSCH-compatible layout.')}</span>
      </div>
      <div class="lib-list">${body}</div>
    </div>`
}

function copyForPath(path: string | undefined): GameCopy | undefined {
  if (!path) return undefined
  return state.config.library?.find(copy => key(copy.path) === key(path))
}

function wireLibrary(): void {
  const page = document.querySelector<HTMLElement>('.library-page')
  if (!page) return
  page.addEventListener('click', event => {
    const target = event.target as HTMLElement
    const levelBtn = target.closest<HTMLButtonElement>('[data-lib-level]')
    if (levelBtn) {
      const level = levelBtn.dataset.libLevel === 'complete' ? 'complete' : 'essential'
      if (level !== levelFor()) void savePrewarmSetting({ prewarmLevel: level })
      return
    }
    const button = target.closest<HTMLButtonElement>('[data-lib-action]')
    if (!button || button.disabled) return
    const action = button.dataset.libAction
    const copy = copyForPath(button.dataset.path)
    switch (action) {
      case 'add': void addGame(); break
      case 'add-root': void addRoot(); break
      case 'scan': void scanRoots(); break
      case 'refresh': void refreshLibrary(); break
      case 'prewarm-all': void startQueue(); break
      case 'cancel': void cancelQueue(); break
      case 'select': if (copy) void selectCopy(copy); break
      case 'prewarm': if (copy) void prewarmCopy(copy); break
      case 'remove': if (copy) void removeCopy(copy); break
      case 'rename': if (copy) void renameCopy(copy); break
      case 'open':
        if (copy) void invoke<void>('library_open_folder', { path: copy.path }).catch(error => setNotice(error, true))
        break
      case 'remove-root':
        if (button.dataset.root) void removeRoot(button.dataset.root)
        break
    }
  })
  const workers = el<HTMLSelectElement>('lib-workers')
  if (workers) {
    workers.onchange = () => void savePrewarmSetting({ prewarmWorkers: workers.value as Config['prewarmWorkers'] })
  }
  const auto = el<HTMLInputElement>('lib-auto')
  if (auto) {
    auto.onchange = () => void savePrewarmSetting({ prewarmAuto: auto.checked })
  }
}

export const libraryPage: Page = {
  render: renderLibrary,
  mounted: () => {
    void initLibraryRuntime()
    wireLibrary()
  },
  update: () => {
    const page = document.querySelector<HTMLElement>('.library-page')
    if (page) wireLibrary()
  },
}
