import type { DiagnosticStatus } from './api/diagnostics'
import type { CompatibilityReport, TitleCatalog } from './api/titles'
import type { CurrentSaves, SaveBackup } from './api/saves'
import { type ModList } from './mods'
import { ShaderStats } from './shaderStats'
import {
  type Bindings,
  type BindingsPayload,
  type Bootstrap,
  type Config,
  type Definition,
  type Hardware,
  type HomeTree,
  type HomeTreeCounts,
  type LibrarySort,
  type LiveTelemetry,
  type LogFilter,
  type Package,
  type PathCheckState,
  type Paths,
  type RuntimeProgress,
  type SaveSource,
  type SettingsTab,
  type SetupCheck,
  type Tab,
  type UpdateInfo,
  type UpdateProgress,
  type Values,
} from './types'

type CacheEdit = { value: string; saved?: Promise<boolean> }

type NoticeAction = { label: string; action: string; primary?: boolean }

// Bootstrap supplies boot and config before any page is mounted.
class LauncherState {
  boot!: Bootstrap
  config!: Config
  tab: Tab = 'Play'
  hardware: Hardware | undefined
  hardwarePending = true
  settingsLoaded = false
  values: Values = {}
  definitions = new Map<string, Definition>()
  process: DiagnosticStatus | undefined
  starting = false
  stopping = false
  editingProfile = false
  runtimeBusy = false
  runtimeLoading = false
  runtimeProgress: RuntimeProgress | undefined
  updateInfo: UpdateInfo | undefined
  updateChecking = false
  updateInstalling = false
  updateRevision = 0
  updateProgress: UpdateProgress | undefined
  dismissedVersion = ''
  vramObserved?: import('./budget').VramObserved
  packages: Package[] = []
  runtimesChecked = false
  runtimeRequest = 0
  settingsRequest = 0
  pendingPaths: Set<Promise<boolean>> | undefined
  cacheEdit: CacheEdit | undefined
  cacheWrite: { value: string; done: Promise<void> } | undefined
  configQueue: Promise<void> = Promise.resolve()
  settingsQueue: Promise<void> = Promise.resolve()
  pendingSettingWrites: Values = {}
  settingFlushTimer: number | undefined
  savingCount = 0
  saveError: { message: string; retry?: () => Promise<void> } | undefined
  saveFlashText = ''
  saveFlashTimer: number | undefined
  ready = false
  firstRunPending = false
  pathStates: Record<keyof Paths, PathCheckState> = {
    gameDir: { state: 'missing', detail: 'Checking…' },
    larpExe: { state: 'missing', detail: 'Checking…' },
    dataDir: { state: 'missing', detail: 'Checking…' },
    cacheDir: { state: 'missing', detail: 'Checking…' },
    bindings: { state: 'optional', detail: 'Optional' },
    shaderReplace: { state: 'optional', detail: 'Auto' },
    modsDir: { state: 'optional', detail: 'Optional' },
  }
  notice: { text: string; error: boolean; actions?: NoticeAction[] } | undefined
  logSearch = ''
  logFilter: LogFilter = 'all'
  librarySort: LibrarySort = 'recent'
  libraryRename: string | null = null
  prewarmPath: string | null = null
  prewarmRunMode: 'full' | 'balanced' | null = null
  prewarmRunLevel: 'essential' | 'complete' | 'complete-core' | null = null
  prewarmFallback = false
  prewarmQueue: string[] = []
  prewarmAutoStarted = false
  prewarmPaused = false
  autoScroll = true
  logsExpanded = false
  search = ''
  settingsTab: SettingsTab = 'graphics'
  settingsTabUserChosen = false
  changedOnly = false
  paletteOpen = false
  tokensOpen = false
  colorSaveTimer: number | undefined
  bindingsState: Bindings | undefined
  bindingsSource: BindingsPayload['source'] | undefined
  bindingsLoading = false
  bindingsError: string | undefined
  bindingsSaveTimer: number | undefined
  bindingsRevision = 0
  bindingsQueue: Promise<void> = Promise.resolve()
  lastSaveFailure: { error: unknown } | undefined
  capturedButton: number | null = null
  capturingBind: { action: string; index: number | null } | null = null
  lookKeysOpen = false
  telemetry: LiveTelemetry = { startedAt: null, fps: null, frameMs: null }
  shaderStats = new ShaderStats()
  shaderResult: { interrupted: boolean; notice?: LauncherState['notice'] } | undefined
  mods: ModList | undefined
  modsBusy = false
  homeTree: HomeTree | undefined
  cacheCounts: HomeTreeCounts | undefined
  homeBusy = false
  modsRequest = 0
  titlesCatalog?: TitleCatalog
  titlesError?: string
  titlesRequest = 0
  compatibilityReport?: CompatibilityReport
  compatibilityError?: string
  compatibilityRequest = 0
  libraryBadges: Record<string, string> = {}
  saveTitleId = '7952987A'
  setupChecks: SetupCheck[] = []
  setupLoading = false
  setupRevision = 0
  passedChecksOpen = false
  setupBusy: string | null = null
  setupResults: Record<string, string> = {}
  setupResultErrors?: Record<string, boolean>
  saveOverview?: {
    dataDir: string
    titleId?: string | null
    current?: CurrentSaves
    currentError?: string
    backups?: SaveBackup[]
    backupsError?: string
    sourcesError?: string
  }
  saveUndo?: { dataDir: string; backupId: string; titleId?: string | null }
  saveSources: SaveSource[] | null = null
  savesExtra: string | null = null
  saveSourcesRequest = 0
  saveSourcesNotice: LauncherState['notice']
}

const state = new LauncherState()

export { state, type CacheEdit, type NoticeAction }
