import { state } from './state'

// The backend validates folders, but does not inspect a cache at startup.
// Only a completed, non-legacy run for these inputs can establish readiness.
function preparationPaths(): string {
  const { gameDir, larpExe, dataDir, cacheDir, shaderReplace } = state.config.paths
  return JSON.stringify([gameDir, larpExe, dataDir, cacheDir, shaderReplace])
}

function preparationInputs(profile = state.config.launch.console, mode = state.config.launch.prepareMode): string {
  const effects = ['depth_of_field', 'vignette', 'aim_vignette', 'dark_edges', 'heat_haze']
  // Balanced and Full prepare pipelines for one console (`--console`). Fast has none.
  return JSON.stringify([preparationPaths(), mode === 'fast' ? null : profile,
    ...effects.map(key => state.values[key])])
}

let activeInputs: { paths: string; settings: string; profile: string } | undefined
// Benchmark variants can use a different profile from the one currently selected.
const preparedProfiles = new Map<string, string>()
let preparedInputs: string | undefined
let launchAfter = false

function shadersReady(profile?: string): boolean {
  if (profile !== undefined) return preparedProfiles.get(profile) === preparationInputs(profile)
  return !!preparedInputs && preparedInputs === preparationInputs()
}

function playWhenDone(): boolean {
  return launchAfter
}

function setPlayWhenDone(value: boolean): void {
  launchAfter = value
}

function beginPreparation(mode = state.config.launch.prepareMode): void {
  activeInputs = {
    paths: preparationPaths(),
    settings: preparationInputs(state.config.launch.console, mode),
    profile: state.config.launch.console,
  }
  preparedProfiles.delete(activeInputs.profile)
  preparedInputs = undefined
}

function preparationPending(): boolean {
  return activeInputs !== undefined
}

function cancelPreparation(): void {
  activeInputs = undefined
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
  if (total != null && (!total || done == null || done < total)) return false
  if (inputs.paths !== preparationPaths()) return false
  if (state.shaderStats.newlyTranslated != null) {
    preparedInputs = inputs.settings
    preparedProfiles.set(inputs.profile, inputs.settings)
  }
  return requested && state.ready && !state.cacheWrite && (!state.cacheEdit || state.cacheEdit.value === state.config.paths.cacheDir)
}

export { beginPreparation, cancelPreparation, finishPreparation, playWhenDone, preparationPending, setPlayWhenDone, shadersReady }
