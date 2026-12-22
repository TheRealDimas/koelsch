import { editRunner, resolvePendingImport, runRunnerAction } from './runner-actions'
import type { DiagnosticLogLine, DiagnosticStatus } from './api/diagnostics'
import { listenForProcessStatus } from './api/launcherShell'
import { backendText } from './backend-text'
import { vendor } from './runtimePlan'
import { confirmAction } from './confirm'
import { fovSetting, hdrSliderFields, pathsReady, percentageKeys, titleSwitchOff } from './controls'
import { setNotice } from './feedback'
import { ShaderStats } from './shaderStats'
import { setLanguage, t } from './i18n'
import { type ModChange } from './mods'
import { firstRunProcessChanged, runFirstRunAction } from './pages/first-run'
import { refreshHomeTree } from './pages/settings/folders'
import { editShortcut, setWindowPreference } from './pages/settings-launcher-rows'
import {
  commitCapturedKey,
  domKeyToToken,
  handleBindingChange,
  handleBindingClick,
  handleBindingRange,
  mouseButtonToToken,
  refreshBindings,
} from './pages/keybinds'
import { appendLogs, refreshLogs, setAutoScroll, showProcessResult } from './pages/logs'
import { changeMods, redrawMods, refreshMods, setMod } from './pages/mods'
import {
  ingestLogMetrics,
  resetLiveMetrics,
  updateFactsBar,
  updateQuickGraphics,
  updateShaderDrawer,
} from './pages/play'
import { activeConsoleProfile, applyConsoleProfile, applyHandheldProfile, applyPresetSettings, consoleProfileEdit, setHandheldMode } from './graphics-presets'
import { applyHandheldUi, initHandheld, updateHandheldPill, handheldOnBattery } from './handheld'
import { clearTrimUndo } from './vram-fit'
import { focusActiveCopy, pathKey } from './pages/library'
import { copyNeedsPrewarm, prewarmLevel, prewarmMode } from './prewarm'
import { updatePrewarmProgress } from './progress'
import { refreshSaveSources } from './pages/saves'
import {
  selectSettingsSection,
  drawSettingsTabContent,
  flushPendingWrites,
  handleSettingsShortcut,
  syncSettingsCounts,
  handleLaunchInput,
  refreshSettingsViewPreservingFocus,
  setLaunchOptionValue,
  syncSliderInPlace,
} from './pages/settings'
import {
  drawRuntimeProgress,
  openRuntimeFolder,
  refreshPcChecks,
  refreshRuntimes,
  runRuntimeAction,
} from './pages/system'
import {
  CORE_TOKEN_KEYS,
  applyThemeToDocument,
  buildThemeForPreset,
  isValidHex,
  resolveEffectiveTokens,
} from './palette'
import { changePath, pickPath, refreshReady } from './paths'
import { recordPrewarm, refreshSettings, saveConfig, saveTitleSetting } from './persistence'
import { el, formatTimestamp } from './render'
import { beginPreparation, finishPreparation } from './preparation'
import { applyUiScale, writeUiScale } from './scale'
import {
  app,
  applyTokenColorChange,
  changeLanguage,
  checkForUpdates,
  drawPaletteDrawer,
  drawUpdateUi,
  getTopbarSubtitle,
  launchProcess,
  mountShell,
  renderPane,
  runAction,
  selectTab,
  setPaletteOpen,
  syncWindowMaxState,
  updateChrome,
  updatePaletteTrigger,
  updateSystemBadge,
  updateTopbarLiveChip,
} from './shell'
import { editProfile, profileEditBlocked, showProfileEditor } from './profiles'
import { state } from './state'
import {
  type Bootstrap,
  type Config,
  type Hardware,
  type HomeTreeCounts,
  type LaunchOptions,
  type LogFilter,
  type Paths,
  type PresetId,
  type PrewarmLevel,
  type ProcessKind,
  type RuntimeProgress,
  type SettingsTab,
  type UpdateProgress,
} from './types'
import { esc, navigationIndex } from './ui'
import { setVendorMaster, type VendorTab } from './vendor-master'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { open } from '@tauri-apps/plugin-dialog'
import './mods.css'
import './pages/titles.css'
import './theme.css'
import './style.css'
import './shell.css'
import './brand.css'
import './handheld.css'

function libraryError(error: unknown): string {
  const raw = String(error ?? '')
  if (/no longer available/i.test(raw)) return t('This game folder is no longer available. Check the drive or remove the copy.')
  if (/Stop the game before changing game copies/i.test(raw)) return t('Stop the game before changing game copies.')
  if (/library root/i.test(raw)) return raw
  if (/library is full/i.test(raw)) return t('The library is full. Remove a copy first.')
  if (/Enter a name for this copy/i.test(raw)) return t('Enter a name for this copy.')
  if (/not in the library/i.test(raw)) return t('That copy is not in the library.')
  return backendText(raw)
}

async function afterLibraryChange(previousGame: string, previousFile: string): Promise<void> {
  const gameChanged = state.config.paths.gameDir !== previousGame || (state.config.linux?.gameFile ?? '') !== previousFile
  await refreshReady()
  if (gameChanged) await refreshBindings()
  if (state.tab === 'Play') renderPane()
  if (state.tab === 'Settings' && state.settingsTab === 'folders') drawSettingsTabContent()
  updateChrome()
  maybeAutoPrewarm()
}

async function reconcileLibraryConsole(previousProfile: string): Promise<void> {
  if (previousProfile === 'ps5-pro' && state.config.launch.console !== 'series-x') {
    const { settings } = consoleProfileEdit(state.config.launch.console, previousProfile)
    await applyPresetSettings(settings, t('Console profile'))
  }
  if (previousProfile !== activeConsoleProfile()) clearTrimUndo(true)
}

async function runLibraryAction(action: string, path: string, title?: string): Promise<void> {
  if (state.updateInstalling) return
  if (action === 'rename-cancel') {
    state.libraryRename = null
    renderPane()
    focusActiveCopy()
    return
  }
  const changesCopies = action === 'add' || action === 'select' || action === 'remove' || action === 'rename-submit' ||
    action === 'add-root' || action === 'remove-root' || action === 'scan-roots'
  if (changesCopies && (state.prewarmPath || state.process?.active || state.setupBusy || state.runtimeBusy)) {
    setNotice(t('Stop the game before changing game copies.'), true)
    return
  }
  const previousGame = state.config.paths.gameDir
  const previousFile = state.config.linux?.gameFile ?? ''
  try {
    if (action === 'add') {
      const chosen = await open({
        title: t('Select a game copy folder'),
        directory: true,
        multiple: false,
        defaultPath: previousGame || undefined,
      })
      if (typeof chosen !== 'string' || state.updateInstalling) return
      await flushPendingWrites()
      const previousProfile = activeConsoleProfile()
      const result = await invoke<{ config: Config; added: boolean }>('library_add', { config: state.config, path: chosen })
      state.config = result.config
      state.config.library ??= []
      await reconcileLibraryConsole(previousProfile)
      state.libraryRename = null
      if (result.added && state.config.prewarmAuto) state.prewarmAutoStarted = false
      await afterLibraryChange(previousGame, previousFile)
      setNotice(result.added ? t('Copy added to your library.') : t('This copy is already in your library.'))
      focusActiveCopy()
      return
    }
    if (action === 'add-root') {
      const roots = state.config.libraryRoots ?? []
      const chosen = await open({
        title: t('Select {0}', t('Game Folder')),
        directory: true,
        multiple: false,
        defaultPath: roots[roots.length - 1] || previousGame || undefined,
      })
      if (typeof chosen !== 'string' || state.updateInstalling) return
      await flushPendingWrites()
      const previousProfile = activeConsoleProfile()
      const result = await invoke<{ config: Config; added: boolean }>('library_add_root', { config: state.config, path: chosen })
      state.config = result.config
      state.config.library ??= []
      state.config.libraryRoots ??= []
      await reconcileLibraryConsole(previousProfile)
      await afterLibraryChange(previousGame, previousFile)
      setNotice(result.added ? 'Library root added.' : 'That library root is already in your list.')
      return
    }
    if (action === 'remove-root') {
      const root = (state.config.libraryRoots ?? []).find(item => item === path)
      if (!root) return
      const ok = await confirmAction(
        'Remove library root',
        `<p>${esc('Remove this library root? Titles it discovered are removed from the library. Game files, saves and caches stay on disk.')}</p>`,
        'Remove',
      )
      if (!ok) return
      await flushPendingWrites()
      const previousProfile = activeConsoleProfile()
      const next = await invoke<Config>('library_remove_root', { config: state.config, path: root })
      state.config = next
      state.config.library ??= []
      state.config.libraryRoots ??= []
      await reconcileLibraryConsole(previousProfile)
      await afterLibraryChange(previousGame, previousFile)
      setNotice('Library root removed.')
      return
    }
    if (action === 'scan-roots') {
      if (!(state.config.libraryRoots ?? []).length) return
      await flushPendingWrites()
      const next = await invoke<Config>('library_scan_roots', { config: state.config })
      state.config = next
      state.config.library ??= []
      state.config.libraryRoots ??= []
      await afterLibraryChange(previousGame, previousFile)
      setNotice('Library scan finished.')
      return
    }
    if (action === 'select') {
      const copy = (state.config.library ?? []).find(item => item.path === path)
      if (!copy || pathKey(copy.path) === pathKey(previousGame)) return
      await flushPendingWrites()
      const previousProfile = activeConsoleProfile()
      const next = await invoke<Config>('library_select', { config: state.config, path: copy.path })
      state.config = next
      state.config.library ??= []
      await reconcileLibraryConsole(previousProfile)
      state.libraryRename = null
      await afterLibraryChange(previousGame, previousFile)
      focusActiveCopy()
      return
    }
    if (action === 'open-folder') {
      await invoke<void>('open_library_folder', { config: state.config, path })
      return
    }
    if (action === 'rename') {
      state.libraryRename = path
      renderPane()
      const input = el<HTMLInputElement>('library-rename-input')
      input?.focus()
      input?.select()
      return
    }
    if (action === 'rename-submit') {
      const name = (title ?? '').trim()
      if (!name) {
        setNotice(t('Enter a name for this copy.'), true)
        el<HTMLInputElement>('library-rename-input')?.focus()
        return
      }
      await flushPendingWrites()
      const next = await invoke<Config>('library_rename', { config: state.config, path, title: name })
      state.config = next
      state.config.library ??= []
      state.libraryRename = null
      renderPane()
      updateChrome()
      document.querySelector<HTMLButtonElement>(`.copy-card[data-copy-path="${CSS.escape(path)}"] [data-library-action="rename"]`)?.focus({ preventScroll: true })
      return
    }
    if (action === 'remove') {
      const copy = (state.config.library ?? []).find(item => item.path === path)
      if (!copy) return
      const ok = await confirmAction(
        t('Remove copy'),
        `<p>${esc(t('Remove this copy from your library? Game files, saves and caches stay on disk.'))}</p>`,
        t('Remove'),
      )
      if (!ok) return
      await flushPendingWrites()
      const previousProfile = activeConsoleProfile()
      const next = await invoke<Config>('library_remove', { config: state.config, path: copy.path })
      state.config = next
      state.config.library ??= []
      await reconcileLibraryConsole(previousProfile)
      state.libraryRename = null
      await afterLibraryChange(previousGame, previousFile)
      focusActiveCopy()
    }
  } catch (error) {
    setNotice(libraryError(error), true)
  }
}

function prewarmBusy(): boolean {
  return !!state.prewarmPath || !!state.process?.active || state.starting || state.stopping || state.updateInstalling || !!state.setupBusy || state.runtimeBusy
}

let clearingPrewarmCache = false

async function clearPrewarmCache(): Promise<void> {
  if (prewarmBusy() || clearingPrewarmCache) return
  clearingPrewarmCache = true
  try {
    await flushPendingWrites()
    await invoke<void>('clear_prewarm_cache', { path: state.config.paths.cacheDir })
    const copies = state.config.library ?? []
    for (const copy of copies) {
      copy.shaders = 'needed'
      copy.prepared = 0
      copy.preparedAt = undefined
      copy.prepareMode = undefined
      copy.coreTextures = false
    }
    state.prewarmQueue = []
    state.prewarmPaused = false
    state.prewarmAutoStarted = false
    state.shaderStats = new ShaderStats()
    try {
      state.cacheCounts = await invoke<HomeTreeCounts>('cache_counts', { config: state.config })
    } catch {
      state.cacheCounts = undefined
    }
    if (state.boot) state.boot.cacheCounts = state.cacheCounts
    await saveConfig(t(copies.length
      ? 'Texture and shader cache cleared. Prewarm rebuild started.'
      : 'Texture and shader cache cleared. Run prewarm to rebuild it.'))
    if (copies.length) {
      state.prewarmQueue = copies.map(copy => copy.path)
      await startNextPrewarm()
    }
    if (state.tab === 'System') renderPane()
  } catch (error) {
    setNotice(error, true)
  } finally {
    clearingPrewarmCache = false
  }
}

async function startNextPrewarm(): Promise<void> {
  if (state.prewarmPath || prewarmBusy()) return
  while (state.prewarmQueue.length) {
    const next = state.prewarmQueue.shift()!
    const copy = (state.config.library ?? []).find(item => item.path === next)
    if (!copy) continue
    try {
      await flushPendingWrites()
      const requestedLevel = prewarmLevel()
      const requestedMode = prewarmMode(requestedLevel)
      state.prewarmPath = copy.path
      state.prewarmRunLevel = requestedLevel
      state.prewarmRunMode = requestedMode
      state.prewarmFallback = false
      state.prewarmPaused = false
      const actualLevel = await invoke<PrewarmLevel | undefined>('prewarm_start', { config: state.config, path: copy.path, changes: {} })
      if (actualLevel === 'essential' || actualLevel === 'complete' || actualLevel === 'complete-core') {
        state.prewarmRunLevel = actualLevel
        state.prewarmRunMode = prewarmMode(actualLevel)
      }
      state.prewarmFallback = requestedLevel !== 'essential' && state.prewarmRunLevel === 'essential'
      if (state.tab === 'Play') renderPane()
      updateChrome()
      return
    } catch (error) {
      state.prewarmPath = null
      state.prewarmRunMode = null
      state.prewarmRunLevel = null
      state.prewarmFallback = false
      setNotice(libraryError(error), true)
    }
  }
  if (state.tab === 'Play') renderPane()
  updateChrome()
}

async function runPrewarmAction(action: string, value: string): Promise<void> {
  if (state.updateInstalling) return
  if (action === 'level') {
    if (prewarmBusy()) return
    const level: PrewarmLevel = value === 'essential'
      ? 'essential'
      : value === 'complete-core' ? 'complete-core' : 'complete'
    if (state.config.prewarmLevel === level) return
    state.config.prewarmLevel = level
    await saveConfig(t('Prewarm level'))
    if (state.tab === 'Play') renderPane()
    return
  }
  if (action === 'mode') {
    if (prewarmBusy()) return
    const mode = value === 'gentle' || value === 'fast' ? value : 'quiet'
    if ((state.config.prewarmMode ?? 'quiet') === mode) return
    state.config.prewarmMode = mode
    await saveConfig(t('Prewarm mode'))
    if (state.tab === 'Play') renderPane()
    return
  }
  if (prewarmBusy()) return
  if (action === 'all') {
    const queue = (state.config.library ?? []).filter(copyNeedsPrewarm).map(copy => copy.path)
    if (!queue.length) return
    state.prewarmQueue = queue
    await startNextPrewarm()
    return
  }
  if (action === 'start') {
    state.prewarmQueue = [value]
    await startNextPrewarm()
  }
}

async function finishPrewarm(): Promise<void> {
  const path = state.prewarmPath
  if (!path) return
  const mode = state.prewarmRunMode ?? prewarmMode()
  const runLevel = state.prewarmRunLevel ?? prewarmLevel()
  const fallback = state.prewarmFallback
  const stats = state.shaderStats
  const status = state.process
  const done = stats.done ?? status?.done ?? 0
  const skipped = stats.skipped ?? 0
  const pipelines = stats.pipelines ?? 0
  const prepared = stats.prewarmLevel != null && stats.prepared != null
    ? stats.prepared
    : Math.max(0, done - skipped)
  const cancelled = !!status?.cancelled || !!stats.cancelled
  const failed = !!status?.failed
  const hasReport = !stats.compatibility && (stats.newlyTranslated != null || stats.prewarmLevel != null)
  const unifiedComplete = stats.prewarmLevel != null && stats.prewarmComplete
  const coreReady = runLevel === 'complete-core' && stats.prewarmLevel === 'complete-core'
    && unifiedComplete && !stats.stages?.[2]?.skipped
  let shaders: 'needed' | 'partial' | 'ready'
  if (cancelled || failed) {
    shaders = prepared > 0 ? 'partial' : 'needed'
  } else if (!hasReport) {
    shaders = done > 0 ? 'partial' : 'needed'
  } else if (fallback) {
    shaders = done > 0 || prepared > 0 ? 'partial' : 'needed'
  } else if (stats.prewarmLevel != null) {
    shaders = unifiedComplete ? 'ready' : (done > 0 || prepared > 0 ? 'partial' : 'needed')
  } else {
    shaders = stats.preparedComplete ? 'ready' : done > 0 || prepared > 0 ? 'partial' : 'needed'
  }
  let recordFailed = false
  try {
    await recordPrewarm(path, shaders, pipelines, prepared, mode, coreReady)
  } catch (error) {
    recordFailed = true
    setNotice(libraryError(error), true)
  } finally {
    state.prewarmPath = null
    state.prewarmRunMode = null
    state.prewarmRunLevel = null
    state.prewarmFallback = false
    state.prewarmPaused = false
  }
  if (!recordFailed) {
    try {
      state.cacheCounts = await invoke<HomeTreeCounts>('cache_counts', { config: state.config })
    } catch {}
    if (cancelled) {
      state.prewarmQueue = []
      setNotice(t('Operation canceled'))
    } else if (fallback && !failed) {
      setNotice(t('No pipeline manifest found. Prepared known shaders instead. Play once, then run Complete prewarm again.'))
    } else if (shaders === 'ready') {
      setNotice(t('Shader preparation finished'))
    } else if (!failed) {
      setNotice('Shader preparation incomplete', true)
    }
  } else {
    state.prewarmQueue = []
  }
  if (state.tab === 'Play') renderPane()
  updateChrome()
  if (!cancelled && !recordFailed) void startNextPrewarm()
}

function maybeAutoPrewarm(): void {
  if (state.prewarmAutoStarted || !state.config.prewarmAuto) return
  if (state.firstRunPending || state.boot?.platform?.importPath) return
  if (prewarmBusy()) return
  const copies = (state.config.library ?? []).filter(copyNeedsPrewarm)
  if (!copies.length) return
  state.prewarmAutoStarted = true
  state.prewarmQueue = copies.map(copy => copy.path)
  void startNextPrewarm()
}

function wireEvents(): void {
  app.addEventListener('click', async event => {
    const target = event.target as HTMLElement

    const profileForm = el('new-profile')
    if (profileForm && !target.closest('#profile-controls')) profileForm.hidden = true

    if (target.id === 'drawer-backdrop') {
      setPaletteOpen(false)
      return
    }

    const toggle = target.closest<HTMLInputElement>('input[type="checkbox"][data-action]')
    if (toggle?.dataset.action && !state.updateInstalling) {
      toggle.dataset.enabled = String(toggle.checked)
      try {
        await runAction(toggle.dataset.action, toggle as unknown as HTMLButtonElement)
      } catch (error) {
        setNotice(error, true)
      }
      return
    }
    const button = target.closest<HTMLButtonElement>('button')
    if (!button || (state.updateInstalling && !button.closest('.win-controls'))) return

    try {
      if (button.dataset.runnerAction) {
        await runRunnerAction(button.dataset.runnerAction)
      } else if (button.dataset.uiScale) {
        writeUiScale(button.dataset.uiScale)
        for (const b of document.querySelectorAll<HTMLButtonElement>('[data-ui-scale]')) {
          const selected = b.dataset.uiScale === button.dataset.uiScale
          b.setAttribute('aria-checked', String(selected))
          b.tabIndex = selected ? 0 : -1
        }
        if (state.changedOnly) drawSettingsTabContent()
        else syncSettingsCounts()
        await applyUiScale()
        return
      } else if (handleBindingClick(button)) {
        return
      } else if (button.dataset.jumpSettings || button.dataset.settingsTab) {
        selectSettingsSection((button.dataset.jumpSettings || button.dataset.settingsTab) as SettingsTab, selectTab, button.dataset.focusPath)
        if (button.hasAttribute('data-show-overrides')) {
          const pins = document.querySelector<HTMLDetailsElement>('.runner-pins')
          if (pins) {
            pins.open = true
            pins.querySelector('summary')?.focus()
            pins.scrollIntoView({ block: 'center' })
          }
        }
      } else if (button.dataset.tab) {
        state.capturingBind = null
        selectTab(button.dataset.tab, button.getAttribute('role') !== 'tab')
      } else if (button.dataset.onboard) {
        await runFirstRunAction(button, pickPath, launchProcess)
      } else if (button.dataset.shortcut) {
        await editShortcut(button.dataset.shortcut, flushPendingWrites)
      } else if (button.dataset.libraryAction) {
        state.capturingBind = null
        await runLibraryAction(button.dataset.libraryAction, button.dataset.path ?? '')
      } else if (button.dataset.homeAction) {
        state.capturingBind = null
        if (button.dataset.homeAction === 'rescan') {
          const ok = await refreshHomeTree(true)
          if (!ok) setNotice('Could not rescan the KOELSCH directory tree.', true)
          else setNotice('Rescanned KOELSCH directory tree.')
        } else if (button.dataset.homeAction === 'open') {
          try {
            await invoke<void>('open_home_folder', { config: state.config, folder: button.dataset.homeFolder ?? 'root' })
          } catch (error) {
            setNotice(String(error), true)
          }
        }
        if (state.tab === 'Settings' && state.settingsTab === 'folders') drawSettingsTabContent()
      } else if (button.dataset.librarySort) {
        state.librarySort = button.dataset.librarySort === 'name' ? 'name' : 'recent'
        renderPane()
        el('library-sort-' + state.librarySort)?.focus({ preventScroll: true })
      } else if (button.dataset.prewarmStart) {
        state.capturingBind = null
        await runPrewarmAction('start', button.dataset.prewarmStart)
      } else if (button.dataset.prewarmAll !== undefined) {
        await runPrewarmAction('all', '')
      } else if (button.dataset.prewarmLevel) {
        await runPrewarmAction('level', button.dataset.prewarmLevel)
      } else if (button.dataset.prewarmMode) {
        await runPrewarmAction('mode', button.dataset.prewarmMode)
      } else if (button.dataset.prewarmPause !== undefined) {
        if (state.prewarmPath && state.process?.active) {
          const next = !state.prewarmPaused
          await invoke<void>('prewarm_control', { config: state.config, action: next ? 'pause' : 'resume' })
          state.prewarmPaused = next
          updatePrewarmProgress()
        }
      } else if (button.dataset.prewarmCancel !== undefined) {
        if (state.prewarmPath && state.process?.active) {
          await invoke<void>('prewarm_control', { config: state.config, action: 'cancel' })
          state.prewarmPaused = false
          updatePrewarmProgress()
        }
      } else if (button.dataset.action === 'clear-prewarm-cache') {
        await clearPrewarmCache()
      } else if (button.dataset.action) {
        await runAction(button.dataset.action, button)
        if (button.dataset.action.startsWith('setup-') && state.firstRunPending && state.tab === 'Play') renderPane()
      } else if (button.dataset.pick) {
        await pickPath(button.dataset.pick as keyof Paths | 'mfgUnlocker')
      } else if (button.dataset.clearPath) {
        await changePath(button.dataset.clearPath as keyof Paths | 'mfgUnlocker', '')
      } else if (button.dataset.process) {
        await launchProcess(button.dataset.process as ProcessKind)
      } else if (button.dataset.runtime) {
        await runRuntimeAction(button.dataset.runtime, button.dataset.package)
      } else if (button.dataset.openRuntimeFolder !== undefined) {
        await openRuntimeFolder(button.dataset.openRuntimeFolder)
      } else if (button.dataset.segKind && button.dataset.segKey && button.dataset.segValue !== undefined) {
        const kind = button.dataset.segKind
        const key = button.dataset.segKey
        const val = button.dataset.segValue
        if (kind === 'setting') {
          saveTitleSetting(key, val)
          refreshSettingsViewPreservingFocus()
        } else if (key === 'console') {
          clearTrimUndo()
          applyConsoleProfile(val)
        } else if (key === 'handheldProfile') {
          applyHandheldProfile(val as 'balanced' | 'battery-saver' | 'plugged-in')
        } else {
          setLaunchOptionValue(key as keyof LaunchOptions, val)
        }
      } else if (button.dataset.revertKind && button.dataset.revertKey) {
        const kind = button.dataset.revertKind
        const key = button.dataset.revertKey
        if (kind === 'setting') {
          saveTitleSetting(key, 'default')
          refreshSettingsViewPreservingFocus()
        } else if (key === 'console') {
          clearTrimUndo()
          applyConsoleProfile(state.boot.defaultLaunch.console)
        } else if (key === 'mfgUnlocker') {
          await changePath('mfgUnlocker', '')
        } else {
          const defVal = state.boot.defaultLaunch[key as keyof LaunchOptions]
          setLaunchOptionValue(key as keyof LaunchOptions, defVal)
        }
      } else if (button.dataset.logFilter) {
        state.logFilter = button.dataset.logFilter as LogFilter
        for (const b of document.querySelectorAll<HTMLButtonElement>('[data-log-filter]')) {
          const selected = b.dataset.logFilter === state.logFilter
          b.setAttribute('aria-checked', String(selected))
          b.tabIndex = selected ? 0 : -1
        }
        refreshLogs()
      } else if (button.dataset.preset) {
        const nextPreset = button.dataset.preset as PresetId
        state.config.theme = buildThemeForPreset(nextPreset)
        applyThemeToDocument(state.config.theme)
        drawPaletteDrawer()
        updatePaletteTrigger()
        if (state.changedOnly) drawSettingsTabContent()
        await saveConfig(t('Color Theme'))
      }
    } catch (error) {
      setNotice(error, true)
    }
  })

  app.addEventListener('focusout', event => {
    const form = el('new-profile')
    if (!state.editingProfile && form?.contains(event.target as Node) && !form.contains(event.relatedTarget as Node | null)) {
      form.hidden = true
    }
  })

  app.addEventListener('submit', event => {
    const form = event.target as HTMLFormElement
    if (form.dataset.libraryRename !== undefined) {
      event.preventDefault()
      const input = form.querySelector<HTMLInputElement>('.copy-rename-input')
      if (input) void runLibraryAction('rename-submit', form.dataset.path ?? '', input.value)
      return
    }
    if (form.id !== 'new-profile') return
    event.preventDefault()
    const input = el<HTMLInputElement>('profile-name')
    if (input) void editProfile({ kind: form.dataset.kind === 'rename' ? 'rename' : 'create', name: input.value })
  })

  app.addEventListener('change', event => {
    if (state.updateInstalling) return
    const target = event.target as HTMLInputElement | HTMLSelectElement
    if (target.dataset.profileSelect !== undefined) {
      const form = el('new-profile')
      if (target.value) {
        if (form) form.hidden = true
        void editProfile({ kind: 'select', name: target.value })
      } else {
        target.value = state.config.activeProfile
        if (profileEditBlocked()) return
        if (target.id === 'play-profile') selectTab('Settings')
        showProfileEditor('create')
      }
    } else if (target.dataset.runnerField) {
      void editRunner(target.dataset.runnerField, target.value).catch(error => setNotice(error, true))
    } else if (target.dataset.preferredGpu !== undefined) {
      void changeGpu(target.value).catch(error => setNotice(error, true))
    } else if (target.dataset.mod && target instanceof HTMLInputElement) {
      const action: ModChange = JSON.parse(decodeURIComponent(target.dataset.mod))
      const checked = target.checked
      void changeMods(() => setMod(action, checked))
    } else if (target.dataset.autoscroll && target instanceof HTMLInputElement) {
      setAutoScroll(target.checked)
    } else if (target.dataset.prewarmAuto !== undefined && target instanceof HTMLInputElement) {
      state.config.prewarmAuto = target.checked
      if (target.checked) state.prewarmAutoStarted = false
      void saveConfig(t('Auto-prewarm missing pipelines before launch')).then(() => {
        if (state.config.prewarmAuto) maybeAutoPrewarm()
        if (state.tab === 'Play') renderPane()
      })
    } else if (target.dataset.launcher === 'handheldMode' && target instanceof HTMLInputElement) {
      clearTrimUndo()
      setHandheldMode(target.checked)
      updateChrome()
    } else if (target.dataset.vendorMaster && target instanceof HTMLInputElement) {
      setVendorMaster(target.dataset.vendorMaster as VendorTab, target.checked)
    } else if (target.dataset.launcher === 'rememberWindowState' && target instanceof HTMLInputElement) {
      void setWindowPreference(target).then(() => {
        if (state.tab !== 'Settings') return
        if (state.changedOnly) drawSettingsTabContent()
        else syncSettingsCounts()
      })
    } else if (target.dataset.kbRange && state.changedOnly) {
      drawSettingsTabContent()
    } else if (target.dataset.launcherLanguage) {
      void changeLanguage(target.value).catch(error => setNotice(error, true))
    } else if (target.dataset.path) {
      void changePath(target.dataset.path as keyof Paths | 'mfgUnlocker', target.value.trim())
    } else if (target.dataset.titleSwitch && target instanceof HTMLInputElement) {
      const key = target.dataset.titleSwitch
      const off = titleSwitchOff[key]
      if (off) {
        saveTitleSetting(key, target.checked ? 'on' : off)
        refreshSettingsViewPreservingFocus()
      }
    } else if (target.dataset.setting) {
      saveTitleSetting(target.dataset.setting, target.value)
      refreshSettingsViewPreservingFocus()
    } else if (target.dataset.option) {
      handleLaunchInput(target, target.dataset.option as keyof LaunchOptions)
    } else if (handleBindingChange(target)) {
      syncSettingsCounts()
      if (state.changedOnly && !target.closest('.is-modified')) drawSettingsTabContent()
      return
    } else if (target.dataset.swatchHex) {
      const token = target.dataset.swatchHex
      if (!isValidHex(target.value)) {
        const resolved = resolveEffectiveTokens(state.config.theme)
        target.value = resolved[token]
        target.removeAttribute('aria-invalid')
      }
    }
  })

  app.addEventListener('input', event => {
    if (state.updateInstalling) return
    const target = event.target as HTMLInputElement

    if (target.dataset.path === 'cacheDir') {
      // Invalidate older checks as soon as typing resumes, before the next blur.
      state.cacheEdit = { value: target.value }
    } else if (target.id === 'setting-search') {
      state.search = target.value
      const canvas = el('canvas')
      if (canvas) canvas.scrollTop = 0
      drawSettingsTabContent()
    } else if (target.dataset.option && target.type === 'range') {
      const key = target.dataset.option
      const readout = el(`slider-readout-${key}`)
      if (readout) readout.textContent = `${target.value}%`
      target.style.setProperty('--fill', `${target.value}%`)
    } else if (target.dataset.slider) {
      const key = target.dataset.slider
      const idx = Number.parseInt(target.value, 10)
      if (key === 'upscaler_sharpening') {
        const steps = ['off', '0.1', '0.2', '0.3', '0.4', '0.5', '0.6', '0.7', '0.8', '0.9', '1']
        saveTitleSetting(key, steps[idx] ?? 'default', undefined, 180)
        syncSliderInPlace(key)
      } else if (key === 'first_person_fov' || hdrSliderFields.includes(key)) {
        saveTitleSetting(key, fovSetting(state.definitions.get(key)?.choices ?? [], idx), undefined, 180)
        syncSliderInPlace(key)
      } else if (percentageKeys.has(key)) {
        const choice = state.definitions.get(key)?.choices[idx]
        if (choice) saveTitleSetting(key, choice, undefined, 180)
        syncSliderInPlace(key)
      } else if (key === 'gamma') {
        saveTitleSetting(key, String(idx), undefined, 180)
        syncSliderInPlace(key)
      }
    } else if (handleBindingRange(target)) {
      syncSettingsCounts()
      return
    } else if (target.dataset.swatchPicker) {
      const key = target.dataset.swatchPicker
      const isCore = CORE_TOKEN_KEYS.includes(key as (typeof CORE_TOKEN_KEYS)[number])
      applyTokenColorChange(key, target.value, isCore)
    } else if (target.dataset.swatchHex) {
      const key = target.dataset.swatchHex
      if (isValidHex(target.value)) {
        const isCore = CORE_TOKEN_KEYS.includes(key as (typeof CORE_TOKEN_KEYS)[number])
        applyTokenColorChange(key, target.value, isCore)
      } else {
        target.setAttribute('aria-invalid', 'true')
      }
    }
  })

  app.addEventListener(
    'toggle',
    event => {
      const target = event.target as HTMLElement
      if (target.id === 'palette-tokens-disclosure') {
        state.tokensOpen = (target as HTMLDetailsElement).open
      } else if (target.id === 'kb-look-disclosure' && !state.search.trim() && !state.changedOnly) {
        state.lookKeysOpen = (target as HTMLDetailsElement).open
      }
    },
    true,
  )

  document.addEventListener(
    'keydown',
    event => {
      state.capturedButton = null
      if (state.updateInstalling || (event.target instanceof Element && event.target.closest('dialog'))) return
      if (state.capturingBind) {
        if (event.key !== 'Escape' && event.target instanceof Element && event.target.closest('#notice button')) return
        event.preventDefault()
        event.stopPropagation()
        if (event.key === 'Escape') {
          state.capturingBind = null
          drawSettingsTabContent()
          return
        }
        const token = domKeyToToken(event)
        if (token) commitCapturedKey(token)
        return
      }
      if (state.paletteOpen) {
        if (event.key === 'Escape') {
          event.preventDefault()
          setPaletteOpen(false)
        }
        return
      }

      if (event.key === 'Escape' && document.querySelector('.action-menu:popover-open')) return
      const profileForm = el('new-profile')
      if (event.key === 'Escape' && profileForm && !profileForm.hidden) {
        event.preventDefault()
        profileForm.hidden = true
        el('settings-profile')?.focus()
        return
      }
      if (event.key === 'Escape' && state.libraryRename) {
        event.preventDefault()
        state.libraryRename = null
        renderPane()
        focusActiveCopy()
        return
      }
      if (handleSettingsShortcut(event)) return
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') {
        event.preventDefault()
        if (state.tab !== 'Settings') selectTab('Settings')
        else drawSettingsTabContent()
        el<HTMLInputElement>('setting-search')?.focus()
        return
      }

      if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return
      const current = event.target
      if (!(current instanceof HTMLButtonElement)) return
      const group = current.closest('[role="tablist"], [role="radiogroup"]')
      if (!group) return
      const items = [...group.querySelectorAll<HTMLButtonElement>('button:not(:disabled)')]
      const next = navigationIndex(event.key, items.indexOf(current), items.length, document.documentElement.dir === 'rtl')
      if (next === null) return
      event.preventDefault()
      if (items[next] !== current) {
        items[next].focus()
        items[next].click()
      }
    },
    true,
  )

  document.addEventListener(
    'mousedown',
    event => {
      state.capturedButton = null
      if (!state.capturingBind) return
      const target = event.target as HTMLElement | null
      if (target?.closest('[data-kb-cancel], [data-kb-bind-esc], #notice button')) return
      event.preventDefault()
      event.stopPropagation()
      const token = mouseButtonToToken(event.button)
      if (token) {
        state.capturedButton = event.button
        commitCapturedKey(token)
      }
    },
    true,
  )

  // Capture completes on mousedown. Its follow-up events must not activate
  // whichever control appears under the pointer after the row is redrawn.
  for (const type of ['click', 'auxclick', 'contextmenu'] as const) {
    document.addEventListener(type, event => {
      if (state.capturedButton === event.button && (event.detail > 0 || type === 'contextmenu')) {
        event.preventDefault()
        event.stopPropagation()
      } else if (state.capturingBind && type === 'contextmenu') {
        event.preventDefault()
      }
    }, true)
  }

  document.addEventListener(
    'wheel',
    event => {
      if (!state.capturingBind || event.deltaY === 0) return
      if (event.target instanceof Element && event.target.closest('#notice button')) return
      event.preventDefault()
      event.stopPropagation()
      commitCapturedKey(event.deltaY < 0 ? 'WheelUp' : 'WheelDown')
    },
    { capture: true, passive: false },
  )

  window.addEventListener('focus', () => {
    if (state.tab === 'Mods') void refreshMods()
    void refreshSettings()
  })

  let backgroundTick = 0
  window.setInterval(() => {
    backgroundTick++
    // On battery, Handheld Mode caps background launcher polling to ~10 s.
    if (handheldOnBattery() && backgroundTick % 4 !== 0) return
    if (!document.hidden && (state.tab === 'Settings' || state.tab === 'Play')) {
      void refreshSettings()
    }
    maybeAutoPrewarm()
  }, 2500)

  window.setInterval(() => {
    if (!state.process?.active || !state.telemetry.startedAt) return
    updateTopbarLiveChip()
    updateShaderDrawer()
  }, 1000)

  // Refresh battery/AC/thermal facts slowly so the header pill follows power changes.
  let statusTick = 0
  window.setInterval(() => {
    if (state.hardwarePending || (!state.config.launch.handheldMode && !state.hardware?.handheld)) return
    if (handheldOnBattery() && ++statusTick % 3 !== 0) return
    void invoke<Hardware>('hardware_info', { config: state.config }).then(hw => {
      state.hardware = hw
      applyHandheldUi()
      updateHandheldPill()
      if (state.tab === 'Settings') drawSettingsTabContent()
    }).catch(() => undefined)
  }, 10000)
}

async function refreshSetup(): Promise<void> {
  const redraw = () => {
    if (!state.firstRunPending || state.tab !== 'Play') return
    if (state.saveSourcesNotice && state.saveSourcesNotice === state.notice) setNotice()
    renderPane()
  }
  const checks = refreshPcChecks().then(() => {
    updateSystemBadge()
    if (state.firstRunPending) redraw()
    else if (state.tab === 'Play') updateFactsBar()
  })
  await Promise.all([checks, refreshSaveSources().then(redraw)])
}

function handleProcessStatus(payload: DiagnosticStatus): void {
  const wasActive = !!state.process?.active
  state.process = payload
  const prewarmRun = !!state.prewarmPath && state.process.kind === 'shaders'
  if (state.tab === 'Mods' && wasActive !== state.process.active) redrawMods()
  if (state.process.active && !wasActive) {
    resetLiveMetrics(state.process.kind)
    if (state.process.kind === 'shaders' && !prewarmRun) beginPreparation()
  }
  const autoPlay = wasActive && !state.process.active && state.process.kind === 'shaders' && !prewarmRun && finishPreparation()
  const prewarmDone = wasActive && !state.process.active && state.process.kind === 'shaders' && !!state.prewarmPath
  if (!state.process.active) {
    state.stopping = false
    if (state.process.kind === 'shaders') {
      state.shaderStats.compileLimit = null
      state.shaderResult = { interrupted: state.process.cancelled || state.process.failed }
      if (!state.process.cancelled && !state.process.failed && state.shaderStats.preparedComplete) {
        const incomplete = t('Shader preparation incomplete')
        if (state.notice?.text === 'Shader preparation incomplete' || state.notice?.text === incomplete) {
          setNotice()
        }
      }
    }
    state.telemetry.startedAt = null
    const hasSummary = state.process.kind === 'shaders' && state.tab === 'Play' &&
      !state.process.failed && !state.process.cancelled && state.shaderStats.newlyTranslated != null
    if (!hasSummary) showProcessResult(state.process)
    if (state.process.kind === 'play') {
      if (state.tab === 'Saves') void refreshSaveSources()
      void refreshSettings()
      void refreshBindings()
    }
  }
  if (state.firstRunPending && wasActive !== state.process.active) firstRunProcessChanged()
  if (typeof updatePrewarmProgress === 'function') updatePrewarmProgress()
  updateChrome()
  if (prewarmDone) void finishPrewarm()
  if (autoPlay) void launchProcess('play')
}

async function main(): Promise<void> {
  // Quick play can already be running or finishing as the UI opens.
  const deliverStartupStatus = await listenForProcessStatus(handleProcessStatus)
  state.boot = await invoke<Bootstrap>('bootstrap')
  state.cacheCounts = state.boot.cacheCounts
  state.config = state.boot.config.linux ? structuredClone(state.boot.config) : state.boot.config
  state.config.rememberWindowState ??= true
  state.firstRunPending = state.boot.firstRun
  await setLanguage(state.config.language, state.boot.systemLanguage).catch(() => setLanguage('en', null))
  if (state.boot.platform?.importPath) {
    applyThemeToDocument(state.config.theme)
    await resolvePendingImport(app)
  }
  mountShell()
  state.definitions = new Map(state.boot.definitions.map(def => [def.key, def]))

  await Promise.all([
    listen<DiagnosticLogLine[]>('process-log', ({ payload }) => {
      for (const line of payload) ingestLogMetrics(line)
      appendLogs(payload, formatTimestamp())
    }),
    listen<RuntimeProgress>('runtime-progress', ({ payload }) => {
      state.runtimeProgress = payload
      updateTopbarLiveChip()
      if (state.tab === 'System') drawRuntimeProgress()
    }),
    listen<UpdateProgress>('update-progress', ({ payload }) => {
      state.updateProgress = payload
      drawUpdateUi()
    }),
  ])

  applyThemeToDocument(state.config.theme)
  wireEvents()
  renderPane()
  initHandheld()
  void syncWindowMaxState()
  window.addEventListener('resize', () => {
    void syncWindowMaxState()
  })

  if (state.boot.notice) {
    setNotice(state.boot.notice + '\n' + state.boot.configPath, true)
  }
  const repair = state.boot.platform?.messages.find(([id]) => id === 'repairInstall' || id === 'repairPaths' || id === 'coreConflict')
  if (repair && !state.boot.notice) setNotice(repair[1], true)
  deliverStartupStatus(state.boot.startupStatus)

  void Promise.resolve(refreshReady()).then(() => {
    if (typeof maybeAutoPrewarm === 'function') maybeAutoPrewarm()
  })
  void refreshSettings()
  void refreshBindings()
  if (state.config.paths.larpExe) {
    void refreshRuntimes(false)
  }
  drawUpdateUi()
  if (state.boot.platform?.updateMode !== 'manual') window.setTimeout(() => {
    void checkForUpdates(false)
  }, 1200)

  // Keep the Play checklist visible while recommendations load in the background.
  void refreshSetup()

  void detectHardware().catch(error => setNotice(error, true))
}

function maybeAutoHandheld(attempt = 0): void {
  if (state.updateInstalling || state.editingProfile) return
  if (!state.hardware?.handheld || state.config.handheldChosen) return
  if (!state.settingsLoaded) {
    if (attempt < 20) window.setTimeout(() => maybeAutoHandheld(attempt + 1), 150)
    else return
  }
  if (state.config.launch.handheldMode) {
    state.config.handheldChosen = true
    void saveConfig(t('Handheld Optimization Mode')).catch(() => undefined)
  } else {
    // Detected devices start in Handheld Balanced and can undo every change in one click.
    setHandheldMode(true)
  }
  applyHandheldUi()
  updateHandheldPill()
}

async function changeGpu(value: string): Promise<void> {
  const previous = state.config.preferredGpu ?? ''
  if (value === previous) return
  state.config.preferredGpu = value || undefined
  const previousFailure = state.lastSaveFailure
  await saveConfig(t('Graphics adapter'))
  if (state.lastSaveFailure && state.lastSaveFailure !== previousFailure) {
    state.config.preferredGpu = previous || undefined
    if (state.tab === 'System') renderPane()
    return
  }
  clearTrimUndo()
  state.hardwarePending = true
  try {
    await detectHardware()
  } catch (error) {
    setNotice(error, true)
  }
  void refreshSetup()
  void refreshRuntimes(false)
}

async function detectHardware(): Promise<void> {
  try {
    state.hardware = await invoke<Hardware>('hardware_info', { config: state.config })
    const hw = state.hardware
    const adapterIds = [hw?.gpuId, ...(hw?.additionalAdapters ?? []).map(adapter => adapter.id)]
      .filter((id): id is string => !!id)
    if (state.config.preferredGpu && adapterIds.length && !adapterIds.includes(state.config.preferredGpu)) {
      state.config.preferredGpu = undefined
      void saveConfig().catch(() => undefined)
    }
    if (hw?.cpuVendor && !state.config.cpuDefaultsApplied) {
      const launch = state.config.launch
      const defaults = {
        amdX3dPinning: hw.cpuVendor === 'amd' && (hw.cpuZen ?? 0) >= 3,
        amdZenAvx512: hw.cpuVendor === 'amd' && hw.cpuAvx512 === true,
        intelHybridIsolation: hw.cpuVendor === 'intel' && hw.cpuHybrid === true,
        cpuBoostTimerLock: true,
      }
      Object.assign(launch, defaults)
      state.config.cpuDefaultsApplied = true
      // Auto defaults are the Default profile baseline, not a user fork.
      if (state.boot?.defaultLaunch) Object.assign(state.boot.defaultLaunch, defaults)
      void saveConfig().catch(() => undefined)
    }
    if (!state.settingsTabUserChosen && state.settingsTab === 'graphics' && vendor(state.hardware) === 'intel') {
      state.settingsTab = 'intel'
    }
  } finally {
    state.hardwarePending = false
    if (state.tab === 'Play') {
      updateFactsBar()
      updateQuickGraphics()
    } else if (state.tab === 'Settings') {
      drawSettingsTabContent()
    } else if (state.tab === 'System') renderPane()
    applyHandheldUi()
    updateHandheldPill()
    maybeAutoHandheld()
    updateChrome()
    const meta = el('topbar-meta')
    if (meta && state.tab === 'Play') meta.textContent = getTopbarSubtitle()
  }
}

void main().catch(error => {
  if (!el('notice')) mountShell()
  setNotice(error, true)
})
