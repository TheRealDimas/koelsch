import assert from 'node:assert/strict'
import { registerHooks } from 'node:module'
import test from 'node:test'

registerHooks({
  resolve(specifier, context, next) {
    if (specifier.endsWith('.css')) return { url: 'data:text/javascript,', shortCircuit: true }
    const local = specifier.startsWith('.') && context.parentURL?.includes('/launcher/src/')
    return next(local && !specifier.endsWith('.ts') ? specifier + '.ts' : specifier, context)
  },
})

const { state } = await import('../src/state.ts')
const { renderSection } = await import('../src/pages/settings/rows.ts')

function tree(portable = false) {
  return {
    root: portable ? 'D:/Portable/KOELSCH' : 'C:/KOELSCH',
    portable,
    cache: 'C:/KOELSCH/cache',
    shaders: 'C:/KOELSCH/cache/shaders',
    textures: 'C:/KOELSCH/cache/dstorage',
    pipelines: 'C:/KOELSCH/cache/pipelines',
    data: 'C:/KOELSCH/data',
    saves: 'C:/KOELSCH/data/saves',
    runtimes: 'C:/KOELSCH/runtimes',
    shaderReplace: 'C:/KOELSCH/shader-replace',
    mods: 'C:/KOELSCH/mods',
    crashes: 'C:/KOELSCH/crashes',
    benchmarks: 'C:/KOELSCH/benchmarks',
    counts: {
      dxil: 4, bin: 2, dstorageEntries: 12, dstorageBytes: 3 * 1048576,
      psoBlobs: 5, shaderReplaceDxil: 2, cacheDxil: 4, cacheFiles: 9,
      shaderReplaceFiles: 3, runtimeFiles: 8, modFiles: 7, totalFiles: 30,
      cacheBytes: 4096, translatedShaders: 1234, pipelineRecords: 4321,
      coreTextures: 2, detailedTextures: 5, completeTextures: 7,
      textureCategories: [3, 1, 1, 1, 1], textureCacheBytes: 2 * 1048576,
    },
  }
}

function prepare(homeTree) {
  state.config = {
    paths: {
      gameDir: '', larpExe: 'C:/KOELSCH/runtimes/koelsch.exe', dataDir: 'C:/KOELSCH/data',
      cacheDir: 'C:/KOELSCH/cache', bindings: '',
    },
    library: [], libraryRoots: [], launch: {}, prewarmLevel: 'complete',
  }
  state.boot = { platform: { profile: false, pickers: [], updateMode: 'auto' }, cacheCounts: undefined }
  state.pathStates = Object.fromEntries(
    ['gameDir', 'larpExe', 'dataDir', 'cacheDir', 'bindings', 'shaderReplace', 'modsDir']
      .map(key => [key, { state: 'ok', detail: 'Ready' }]),
  )
  state.homeTree = homeTree
  state.homeBusy = false
  state.process = undefined
  state.prewarmPath = null
  state.updateInstalling = false
  state.setupBusy = null
  state.runtimeBusy = false
  state.cacheEdit = undefined
  state.definitions = new Map()
  state.values = {}
}

const foldersSection = { id: 'folders', label: 'Folders', keys: [] }

test('Settings -> Folders renders the KOELSCH_HOME tree with counts and folder actions', () => {
  prepare(tree())
  const html = renderSection(foldersSection, false)
  assert.match(html, /KOELSCH_HOME Active Directory Tree/)
  assert.match(html, /class="home-tree-mode">KOELSCH_HOME/)
  assert.match(html, /id="home-tree-root">C:\/KOELSCH/)
  assert.match(html, /data-home-action="rescan"[^>]*>[\s\S]*?Rescan All/)
  assert.match(html, /data-home-action="open" data-home-folder="root">Open Root/)
  assert.match(html, /data-home-folder="shaders"[\s\S]*?1[.,]234 translated shaders · 4[.,]321 pipelines/)
  assert.match(html, /data-home-folder="textures"[\s\S]*?7 Complete Textures \(Core 2 · Detailed 5\) · 12 DirectStorage entries \(3 MB decoded\) · 2 MB complete texture cache/)
  assert.match(html, /data-home-folder="runtimes"[\s\S]*?8 runtime files/)
  assert.match(html, /data-home-folder="shaderReplace"[\s\S]*?2 \.dxil · 3 files/)
  assert.match(html, /data-home-folder="mods"[\s\S]*?7 mod files/)
  assert.match(html, /data-home-folder="saves"[\s\S]*?User saves are preserved/)
  assert.match(html, /data-home-action="open" data-home-folder="mods"/)
  assert.match(html, /data-home-action="open" data-home-folder="saves"/)
})

test('Settings -> Folders marks portable roots and disables Rescan All while busy', () => {
  prepare(tree(true))
  state.homeBusy = true
  const html = renderSection(foldersSection, false)
  assert.match(html, /class="home-tree-mode">Portable/)
  assert.match(html, /id="home-tree-root">D:\/Portable\/KOELSCH/)
  assert.match(html, /data-home-action="rescan" disabled>[\s\S]*?Rescanning…/)
})
