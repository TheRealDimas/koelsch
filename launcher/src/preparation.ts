import { state } from './state'

// Readiness comes from the completed current run or from persisted shader and
// pipeline cache records read by the launcher at startup.
function preparationPaths(): string {
  const { gameDir, larpExe, dataDir, cacheDir, shaderReplace } = state.config.paths
  return JSON.stringify([gameDir, larpExe, dataDir, cacheDir, shaderReplace])
}

function preparationInputs(): string {
  const effects = ['depth_of_field', 'vignette', 'aim_vignette', 'dark_edges', 'heat_haze']
  return JSON.stringify([preparationPaths(), state.config.launch.prepareMode,
    ...effects.map(key => state.values[key])])
}

let activeInputs: { paths: string; settings: string } | undefined
let preparedInputs: string | undefined
let launchAfter = false

function shadersReady(): boolean {
  if (!!preparedInputs && preparedInputs === preparationInputs()) return true
  const counts = state.cacheCounts ?? state.boot?.cacheCounts
  return (counts?.translatedShaders ?? 0) > 0 && (counts?.pipelineRecords ?? 0) > 0
}

function activeReadyPipelines(): number | null {
  const normalize = (value: string) => {
    const path = (value ?? '').replaceAll('\\', '/').replace(/\/+$/, '')
    return state.config.linux ? path : path.toLowerCase()
  }
  const game = normalize(state.config.paths.gameDir)
  const copy = (state.config.library ?? []).find(item => normalize(item.path ?? '') === game)
  if (copy?.shaders === 'ready') return copy.pipelines ?? 0
  const counts = state.cacheCounts ?? state.boot?.cacheCounts
  if ((counts?.translatedShaders ?? 0) > 0 && (counts?.pipelineRecords ?? 0) > 0) return counts?.pipelineRecords ?? 0
  return null
}

/** Pipelines from the current preparation or the active stored copy, if ready. */
function preparedPipelines(): number | null {
  if (shadersReady()) return state.shaderStats.pipelines ?? activeReadyPipelines() ?? 0
  if (preparedInputs === undefined) return activeReadyPipelines()
  return null
}

function playWhenDone(): boolean {
  return launchAfter
}

function setPlayWhenDone(value: boolean): void {
  launchAfter = value
}

function beginPreparation(): void {
  activeInputs = { paths: preparationPaths(), settings: preparationInputs() }
  preparedInputs = undefined
}

// Consume the one-shot request even on cancellation, failure or a path change.
function finishPreparation(): boolean {
  const inputs = activeInputs
  activeInputs = undefined
  const requested = launchAfter
  launchAfter = false
  const status = state.process
  if (!inputs || !status || status.active || status.kind !== 'shaders' || status.cancelled ||
      status.failed || state.stopping || state.shaderStats.compatibility ||
      status.message === 'Shader translation finished in compatibility mode') return false
  const { done, total } = state.shaderStats
  if (total != null && (!total || done == null || done !== total || !state.shaderStats.shadersUsable)) return false
  if (inputs.paths !== preparationPaths()) return false
  if (state.shaderStats.newlyTranslated != null) preparedInputs = inputs.settings
  return requested && state.ready && !state.cacheWrite && (!state.cacheEdit || state.cacheEdit.value === state.config.paths.cacheDir)
}

export { beginPreparation, finishPreparation, playWhenDone, preparedPipelines, setPlayWhenDone, shadersReady }
