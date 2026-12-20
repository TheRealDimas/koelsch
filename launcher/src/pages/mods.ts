import { setNotice } from '../feedback'
import { renderMods, type ModChange, type ModList } from '../mods'
import { saveConfig } from '../persistence'
import { el, isBusyProcess } from '../render'
import { state } from '../state'
import { type Page, views } from '../views'
import { refreshTitles, renderTitleExtensions } from './titles'
import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'

function modsLocked(): boolean {
  return state.modsBusy || isBusyProcess() || state.stopping || state.runtimeBusy || state.updateInstalling
}

function renderModsSection(): string {
  return renderMods(state.mods, state.config.paths.modsDir, state.config.launch.disableNativeMods, modsLocked())
}

function redrawMods(): void {
  if (state.tab !== 'Mods') return
  const current = document.querySelector<HTMLElement>('.mods-page')
  if (!current) { views.renderPane(); return }
  // Update the mods section only so the Add title form and its focus survive.
  const active = document.activeElement as HTMLElement | null
  const focusId = active && current.contains(active) ? active.id : ''
  current.outerHTML = renderModsSection()
  if (focusId) document.getElementById(focusId)?.focus({ preventScroll: true })
  views.updateChrome()
}

async function refreshMods(): Promise<void> {
  const id = ++state.modsRequest
  const root = state.config.paths.larpExe
  const extra = state.config.paths.modsDir
  try {
    const next = await invoke<ModList>('list_mods', { config: state.config })
    if (id !== state.modsRequest || root !== state.config.paths.larpExe || extra !== state.config.paths.modsDir) return
    state.mods = next
    redrawMods()
  } catch (error) {
    if (id === state.modsRequest && state.tab === 'Mods') setNotice(error, true)
  }
}

async function changeMods(action: () => Promise<unknown>): Promise<void> {
  if (modsLocked()) { redrawMods(); return }
  state.modsBusy = true
  ++state.modsRequest
  const focusId = document.activeElement?.id
  redrawMods()
  try {
    await action()
  } catch (error) {
    setNotice(error, true)
  } finally {
    state.modsBusy = false
    await refreshMods()
    if (state.tab === 'Mods' && focusId && document.activeElement === document.body) el(focusId)?.focus({ preventScroll: true })
  }
}

async function setMod(change: ModChange, enabled: boolean): Promise<void> {
  switch (change.kind) {
    case 'native': {
      const previous = state.config.launch.disableNativeMods
      state.config.launch.disableNativeMods = !enabled
      try { await saveConfig('Native mods') }
      catch (error) { state.config.launch.disableNativeMods = previous; throw error }
      break
    }
    case 'file':
      await invoke('toggle_mod', { config: state.config, path: change.path, enabled })
      break
    case 'vise':
      await invoke('toggle_vise', { config: state.config, enabled })
      break
    case 'plugin':
    case 'script':
      await invoke('toggle_vise_item', { config: state.config, kind: change.kind, name: change.name, enabled })
  }
}

async function chooseModFolder(clear: boolean): Promise<void> {
  const old = state.config.paths.modsDir
  const selected = clear ? '' : await open({ directory: true, multiple: false, defaultPath: old || undefined })
  if (typeof selected !== 'string') return
  state.config.paths.modsDir = selected ? await invoke<string>('check_mods_dir', { config: state.config, path: selected }) : ''
  try { await saveConfig('Extra mods folder') }
  catch (error) { state.config.paths.modsDir = old; throw error }
}

function renderModsPage(): string {
  return renderModsSection() + renderTitleExtensions()
}

const modsPage: Page = {
  render: renderModsPage, restoreFocus: true,
  mounted() { void refreshTitles() },
}

async function runModAction(name: string, triggerBtn?: HTMLButtonElement): Promise<void> {
  switch (name) {
    case 'mods-refresh':
      await refreshMods()
      break
    case 'mods-open':
      await invoke('open_mods_folder', { config: state.config, kind: triggerBtn?.dataset.folder })
      break
    case 'mods-clear':
    case 'mods-browse':
      await changeMods(() => chooseModFolder(name === 'mods-clear'))
      break
  }
}

export { changeMods, modsPage, redrawMods, refreshMods, runModAction, setMod }
