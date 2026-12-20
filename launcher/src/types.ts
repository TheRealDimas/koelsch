export type Values = Record<string, string>
export type Language =
  | 'auto'
  | 'ar'
  | 'en'
  | 'zh-CN'
  | 'zh-TW'
  | 'es'
  | 'pt-BR'
  | 'fr'
  | 'de'
  | 'ru'
  | 'it'
  | 'pl'
  | 'tr'
  | 'ja'
  | 'ko'
export type Tab = 'Play' | 'Settings' | 'Saves' | 'Mods' | 'System' | 'Logs'
export type ProcessKind = 'play' | 'shaders' | 'profile'
export type SettingsTab = 'graphics' | 'upscaling' | 'nvidia' | 'amd' | 'intel' | 'quality' | 'effects' | 'keybinds' | 'controller' | 'game' | 'folders' | 'advanced' | 'experimental'
export type SprintMode = 'click' | 'hold' | 'tap' | 'holda'
export type PromptStyle = 'auto' | 'keys' | 'xbox' | 'playstation'
export type AutoCenterMode = 'auto' | 'off' | 'on'
export type LogFilter = 'all' | 'game' | 'shaders' | 'launcher' | 'problems'
export type LibrarySort = 'recent' | 'name'

export type PrewarmLevel = 'essential' | 'complete' | 'complete-core'
export type PrewarmState = 'never' | 'needed' | 'partial' | 'ready'

export interface GameCopy {
  path: string
  title: string
  console: 'series-s' | 'series-x'
  added: number
  lastPlayed: number
  gameFile?: string
  executable?: string
  titleId?: string
  ready?: boolean
  scanRoot?: string
  shaders?: PrewarmState
  pipelines?: number
  prepared?: number
  preparedAt?: number
  prepareMode?: string
  coreTextures?: boolean
}

export interface LibraryArt {
  cover: string | null
  wide: string | null
  square: string | null
  store: string | null
  backdrop: string | null
}
export type HandheldProfile = 'balanced' | 'battery-saver' | 'plugged-in'
export type PresetId = 'ember' | 'obsidian' | 'paper' | 'zinc' | 'chalk' | 'ink'
export type BackendPresetId = 'ember' | 'obsidian' | 'paper' | 'zinc' | 'chalk'

export interface Paths {
  gameDir: string
  larpExe: string
  dataDir: string
  cacheDir: string
  bindings: string
  shaderReplace: string
  modsDir: string
}

export interface HomeTreeCounts {
  dxil: number
  bin: number
  dstorageEntries: number
  dstorageBytes?: number
  psoBlobs: number
  shaderReplaceDxil: number
  cacheDxil: number
  cacheFiles: number
  shaderReplaceFiles: number
  runtimeFiles: number
  modFiles: number
  totalFiles: number
  cacheBytes: number
  translatedShaders?: number
  pipelineRecords?: number
  coreTextures?: number
  detailedTextures?: number
  completeTextures?: number
  textureCategories?: number[]
  textureCacheBytes?: number
}

export interface HomeTree {
  root: string
  portable: boolean
  cache: string
  shaders: string
  textures: string
  pipelines: string
  data: string
  saves: string
  runtimes: string
  shaderReplace: string
  mods: string
  crashes: string
  benchmarks: string
  counts: HomeTreeCounts
}

export interface LaunchOptions {
  console: string
  resolution: string
  skipIntro: boolean
  streamBudget: number | null
  cardBudget: number | null
  keptMipsMb: number | null
  ultimateEdition: boolean
  viceCityPack: boolean
  dlssPreset: string
  dlssInt8: string
  rt: string
  mipBias: number | null
  subrenderWorkers: number
  lazyPipelines: boolean
  prepareMode: 'full' | 'balanced' | 'fast'
  perfOverlay: boolean
  hidePipelineBanner: boolean
  autoMinimize: boolean
  gameLanguage: string
  ultrawide: boolean
  disableNativeMods: boolean
  allowTearing: boolean
  vsync: boolean
  asyncCompute: boolean
  weatherFix: boolean
  rainFix: boolean
  gpuCrashDiagnostics: boolean
  dsInput: 'auto' | 'native' | 'sdl'
  dsTriggers: boolean
  dsTriggerStrength: string
  dsLightbar: string
  dsHaptics: boolean
  dstorageCacheGb: number | null
  useMfgUnlocker: boolean
  mfgUnlocker: string
  nvidiaNtc: boolean
  nvidiaRtxIo: boolean
  nvidiaRebarHeapTuning: boolean
  nvidiaWorkGraphs: boolean
  nvidiaMegaGeometry: boolean
  nvidiaOmmDmm: boolean
  nvidiaSer: boolean
  nvidiaDirectQueuePso: boolean
  nvidiaDrsAutoTuning: boolean
  nvidiaFastClearDepthBounds: boolean
  nvidiaAsyncPriority: boolean
  nvidiaVirtualMemoryAliasing: boolean
  nvidiaVrsTier2: boolean
  nvidiaAftermathDiagnostics: boolean
  nvidiaDeepDvc: boolean
  nvidiaDeepDvcIntensity: number
  amdFsrFrameGen: boolean
  amdAntiLag2: boolean
  amdRayDenoiserVrs: boolean
  amdAgsWave64: boolean
  amdAgsDepthBoundsSam: boolean
  amdRgdCrashDiagnostics: boolean
  intelXessAiUpscaling: boolean
  intelXessMultiFrameGeneration: boolean
  intelXeLowLatency: boolean
  intelIgclRebarOptimization: boolean
  intelXeWaveSimdScheduling: boolean
  intelVrsTier2ExecuteIndirect: boolean
  intelDstorageXeDecompression: boolean
  amdX3dPinning: boolean
  amdZenAvx512: boolean
  intelHybridIsolation: boolean
  cpuBoostTimerLock: boolean
  handheldMode: boolean
  handheldProfile: 'balanced' | 'battery-saver' | 'plugged-in'
}

export interface Theme {
  preset: string
  colors: Values
}

export interface LinuxOptions {
  runner: 'proton' | 'wine'
  proton: string
  wine: string
  protonPrefix: string
  winePrefix: string
  fsr: string
  gameFile: string
  automatic?: Partial<Record<'gameDir' | 'dataDir' | 'cacheDir', string>>
  pins: Partial<Record<'frame_rate' | 'display_mode' | 'upscaler' | 'upscaler_mode' | 'frame_generation', string>>
}

export interface PlatformFacts {
  updateMode: 'automatic' | 'manual'
  archive: string
  profile: boolean
  agility: boolean
  shortcut: boolean
  requiredChecks: string[]
  actions: string[]
  runtimeDir: string | null
  core: string
  shaderDir: string | null
  dataDir: string
  cacheDir: string
  logs: string
  runnerChoices: LinuxOptions['runner'][]
  defaultPins: LinuxOptions['pins']
  pickers: [string, 'directory' | 'fileOrDirectory' | 'file' | 'exe'][]
  prefixes: [string, string] | null
  importPath: string | null
  keyHints: [string, string][]
  messages: [string, string][]
}

export type OptimizerTier = 'low' | 'mid' | 'high'
export type OptimizerMode = '' | OptimizerTier | 'custom'

export interface OptimizerState {
  mode: OptimizerMode
  baseTier: '' | OptimizerTier
  prewarmVramPercent: number | null
  ramTextureStaging: boolean | null
  customName: string | null
}

export interface Config {
  linux?: LinuxOptions
  rememberWindowState: boolean
  paths: Paths
  launch: LaunchOptions
  activeProfile: string
  profiles: Record<string, { launch: LaunchOptions; settings: Values; optimizer?: OptimizerState }>
  optimizer?: OptimizerState
  theme: Theme
  language: Language
  library?: GameCopy[]
  libraryRoots?: string[]
  prewarmLevel?: PrewarmLevel
  prewarmAuto?: boolean
  prewarmMode?: 'gentle' | 'quiet' | 'fast'
  handheldChosen?: boolean
  cpuDefaultsApplied?: boolean
}

export interface Definition {
  key: string
  label: string
  description: string
  choices: string[]
  defaultDetail: string | null
  advanced: boolean
  launchOnly: boolean
}

export interface Bootstrap {
  platform: PlatformFacts
  startupStatus: import('./api/diagnostics').DiagnosticStatus | null
  firstRun: boolean
  appVersion: string
  systemLanguage: string | null
  config: Config
  configPath: string
  defaultLaunch: LaunchOptions
  singleKeyActions: string[]
  definitions: Definition[]
  notice: string | null
  cacheCounts?: HomeTreeCounts
}

export interface UpdateInfo {
  currentVersion: string
  latestVersion: string
  updateAvailable: boolean
  releaseName: string
  releaseUrl: string
  notes: string
  assetUrl: string | null
  assetSize: number | null
  checksumsUrl: string | null
  source?: string
}

export interface UpdateProgress {
  stage: string
  message: string
  bytes: number
  total: number | null
}

export interface Hardware {
  arch: 'turing' | 'ampere' | 'ada' | 'blackwell' | 'rdna2' | 'rdna3' | 'rdna4' | 'arc' | 'unknown'
  gpu: string | null
  vendorId: number | null
  vramBytes: number | null
  driverVersion?: string
  additionalAdapters?: { gpu: string, vramBytes: number, driverVersion?: string }[]
  logicalCores: number
  os: string
  handheld?: boolean
  handheldName?: string
  batteryPercent?: number
  batteryCharging?: boolean
  powerPlugged?: boolean
  thermalC?: number
  apuWatts?: number
  memoryBytes?: number
  availableMemoryBytes?: number
  physicalCores?: number
  deviceId?: number
  raytracingTier?: string
  enhancedBarriers?: boolean
  rebarActive?: boolean
  samActive?: boolean
  nvapiGeneration?: string
  agsGeneration?: string
  shaderCores?: number
  rtCores?: number
  gameDriveType?: string
  cacheDriveType?: string
  tier?: OptimizerTier
  tierReason?: string
  vramSafeLimitBytes?: number
  cpuVendor?: 'amd' | 'intel' | 'other'
  cpuModel?: string
  cpuZen?: number
  cpuX3d?: boolean
  cpuDualCcd?: boolean
  cpuAvx512?: boolean
  cpuAvx2?: boolean
  cpuVnni?: boolean
  cpuHybrid?: boolean
  cpuThreadDirector?: boolean
  cpuPCores?: number
  cpuECores?: number
  cpuPMask?: string
  cpuEMask?: string
}

export interface ProcessStatus {
  kind: ProcessKind
  active: boolean
  message: string
  done: number | null
  total: number | null
  failed: boolean
  cancelled: boolean
  startupError: 'agility' | 'gameBuild' | 'enhancedBarriers' | { d3d12: number } | null
}

export interface LogLine {
  source: string
  text: string
}

export interface Package {
  id: string
  title: string
  detail: string
  folder: string
  status: 'Verified' | 'Installed' | 'Missing'
  missing: string[]
  mismatched: string[]
}

export interface RuntimeProgress {
  id: string
  message: string
  bytes: number
  total: number | null
}

export interface PathCheckState {
  version?: string
  state: 'ok' | 'missing' | 'optional' | 'error'
  detail: string
}

export interface LiveTelemetry {
  startedAt: number | null
  fps: number | null
  frameMs: number | null
  hasIntervalTotal?: boolean
}

export interface Bindings {
  /** bindings.ini `Enabled`; false when the user turned the mouse & keyboard off (e.g. for TrueKeys). Not editable in the UI, only round-tripped. */
  enabled: boolean
  sensitivity: number
  nativeAim: boolean
  aimSensitivity: number
  invertY: boolean
  menuMouse: boolean
  prompts: PromptStyle
  keyboardDriving: boolean
  vehicleAutoCenter: AutoCenterMode
  nativeActions: boolean
  autoPadLayout: boolean
  wheelWeaponSwitch: boolean
  sprintMode: SprintMode
  keys: Record<string, string[]>
}

export interface BindingsPayload {
  source: { path: string; digest: string | null }
  bindings: Bindings | null
  error: string | null
}

export interface SetupCheck {
  id: string
  title: string
  status: 'ok' | 'warn' | 'bad' | 'info'
  detail: string
  fix?: string | null
  admin: boolean
  reboot: boolean
}

export interface SaveSource {
  dataDir: string
  label: string
  slots: number
  newest: number
}
