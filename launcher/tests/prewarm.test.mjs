import assert from 'node:assert/strict'
import test from 'node:test'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'
import { launcherScript, statements } from './launcher-source.mjs'

const names = ['prewarmLevel', 'prewarmMode', 'prewarmLevelHint', 'stageTitle',
  'fullPipelineTotal', 'copyNeedsPrewarm', 'activePrewarm', 'prewarmActive', 'prewarmCompleted', 'prewarmVisible', 'stageState', 'stagePct',
  'stageCounter', 'categoryLabel', 'categoriesHtml', 'stagesHtml', 'percentText', 'progressValues', 'prewarmProgressHtml',
  'updatePrewarmProgress', 'statusFor', 'levelButton', 'modeButton', 'renderPrewarm']
const parts = statements.filter(node => ts.isFunctionDeclaration(node) && names.includes(node.name?.text))
assert.equal(parts.length, names.length)
const script = launcherScript(parts.map(node => node.getText().replace(/^export /, '')).join('\n'))

function emptyStage(index, name) {
  const categories = index === 3 ? ['roads-world', 'vehicles', 'npcs-characters', 'interiors-buildings', 'water-fx']
    .map(key => ({ key, processed: 0, total: 0, cacheBytes: 0, failed: 0, ready: false })) : []
  return { index, name, done: null, total: null, failed: 0, rate: null, etaMs: null,
    skipped: false, skippedReason: '', complete: false, fields: {}, categories }
}

function fixture(library, shaderStats = {}) {
  const state = {
    config: { library, prewarmLevel: 'essential', prewarmMode: 'quiet' },
    prewarmQueue: [],
    prewarmPath: null,
    prewarmPaused: false,
    process: null,
    telemetry: null,
    shaderStats: {
      stages: [emptyStage(1, 'shaders'), emptyStage(2, 'pipelines'), emptyStage(3, 'textures')],
      activeStage: null,
      ...shaderStats,
    },
    esc: String,
    icons: { shaders: 'icon' },
    getLanguage: () => 'en',
    formatDuration: ms => Math.round(ms / 1000) + 's',
    formatBytes: bytes => Math.round(bytes / (1024 * 1024)) + ' MiB',
    t: (key, ...values) => key.replace(/\{(\d+)\}/g, (_, index) => values[index]),
    tx: String,
    libraryCopies: () => state.config.library,
  }
  runInNewContext(script, state)
  return state
}

test('prewarm exposes the three unified levels with stage labels', () => {
  const s = fixture([{ path: 'game', title: 'Game', shaders: 'ready', pipelines: 25758,
    prepared: 25758, prepareMode: 'balanced' }])
  s.config.prewarmLevel = 'essential'
  let html = s.renderPrewarm()
  assert.match(html, /Shader & Pipeline Prewarm/)
  assert.match(html, /data-prewarm-level="essential"[^>]*>Essential</)
  assert.match(html, /Complete \(All Shaders &amp; 100,000\+ Pipelines\)|Complete \(All Shaders & 100,000\+ Pipelines\)/)
  assert.match(html, /Complete \+ Core Textures \(Zero Pop-In\)/)
  assert.match(html, /Stage 1\/3: Shaders/)
  assert.match(html, /Stage 2\/3: Pipelines \(100k\+\)/)
  assert.match(html, /Stage 3\/3: Detailed Textures/)
  assert.match(html, /data-prewarm-pause/)
  assert.match(html, /data-prewarm-cancel/)
  assert.match(html, /class="prewarm-status ready"><span class="dot"><\/span>Ready/)
  assert.match(html, /Pipelines 25,758/)
  assert.equal(s.prewarmLevel(), 'essential')
  assert.equal(s.prewarmMode(), 'balanced')
  assert.equal(s.copyNeedsPrewarm(s.config.library[0]), false)

  s.config.library = [{ path: 'game', title: 'Game', shaders: 'ready', pipelines: 104321,
    prepared: 25758, prepareMode: 'full' }]
  s.config.prewarmLevel = 'complete'
  html = s.renderPrewarm()
  assert.match(html, /Complete \(All Shaders & 104,321 Pipelines\)/)
  assert.doesNotMatch(html, /100,000\+ Pipelines/)
  assert.equal(s.prewarmMode(), 'full')
  assert.equal(s.copyNeedsPrewarm(s.config.library[0]), false)

  s.config.prewarmLevel = 'complete-core'
  assert.equal(s.copyNeedsPrewarm(s.config.library[0]), true)
  s.config.library[0].coreTextures = true
  assert.equal(s.copyNeedsPrewarm(s.config.library[0]), false)
  html = s.renderPrewarm()
  assert.match(html, /Core textures/)
  assert.equal(s.prewarmMode(), 'full')
  assert.match(s.prewarmLevelHint(), /The runtime picks a 38%, 52% or 62% VRAM cap/)
})

test('stage progress shows exact counters, active phase and skipped textures', () => {
  const stage1 = { ...emptyStage(1, 'shaders'), done: 25758, total: 25985, complete: true }
  const stage2 = { ...emptyStage(2, 'pipelines'), done: 104321, total: 104321, failed: 0, complete: true }
  const categories = emptyStage(3, 'textures').categories.map((category, index) => ({
    ...category, total: 2, processed: index < 3 ? 2 : index === 3 ? 2 : 0,
    cacheBytes: 128 * 1024 * 1024,
  }))
  categories[4] = { ...categories[4], processed: 2, total: 2 }
  const stage3 = { ...emptyStage(3, 'textures'), done: 10, total: 10,
    fields: { cap_bytes: 2 * 1024 * 1024 * 1024, cache_bytes: 640 * 1024 * 1024 }, complete: true, categories }
  const s = fixture([{ path: 'game', title: 'Game', shaders: 'never' }],
    { stages: [stage1, stage2, stage3], activeStage: null, prewarmLevel: 'complete-core' })
  s.config.prewarmLevel = 'complete-core'
  let html = s.prewarmProgressHtml()
  assert.match(html, /25,758 \/ 25,985 shaders/)
  assert.match(html, /104,321 \/ 104,321 pipelines/)
  assert.match(html, /10 \/ 10 textures · Disk cache 640 MiB/)
  assert.match(html, /Roads &amp; World|Roads & World/)
  assert.match(html, /NPCs &amp; Characters|NPCs & Characters/)
  assert.match(html, /Interiors &amp; Buildings|Interiors & Buildings/)
  assert.match(html, /Water &amp; FX|Water & FX/)
  assert.match(html, /prewarm-ready-badge">● Ready/)
  assert.equal(s.percentText(), '100%')

  const s2 = fixture([{ path: 'game', title: 'Game', shaders: 'never' }],
    { stages: [stage1,
      { ...emptyStage(2, 'pipelines'), done: 5000, total: 104321, rate: 12.5, etaMs: 9000 },
      { ...emptyStage(3, 'textures'), skipped: true, skippedReason: 'not-requested', complete: true }],
      activeStage: 2 })
  s2.config.prewarmLevel = 'complete'
  s2.prewarmPath = 'game'
  s2.process = { active: true, kind: 'shaders' }
  const activeHtml = s2.renderPrewarm()
  assert.match(activeHtml, /prewarm-progress"/)
  assert.match(activeHtml, /Stage 2\/3 · /)
  assert.match(activeHtml, /data-prewarm-stage="2" aria-current="step"/)
  assert.match(activeHtml, /Not requested/)
  assert.match(activeHtml, /12\.5 PSOs\/sec/)
  assert.match(activeHtml, /9s/)
  assert.equal(s2.statusFor(s2.config.library[0]).label, 'Preparing shaders')

  const activeCategories = emptyStage(3, 'textures').categories.map((category, index) => ({
    ...category, total: 2, processed: index < 2 ? 2 : 1, cacheBytes: 64 * 1024 * 1024,
  }))
  const s3 = fixture([{ path: 'game', title: 'Game', shaders: 'never' }],
    { stages: [stage1, stage2,
      { ...emptyStage(3, 'textures'), done: 7, total: 10, fields: { cap_bytes: 2 * 1024 * 1024 * 1024, cache_bytes: 320 * 1024 * 1024 }, categories: activeCategories }],
      activeStage: 3, rate: 99, etaMs: 0 })
  s3.config.prewarmLevel = 'complete-core'
  s3.prewarmPath = 'game'
  s3.process = { active: true, kind: 'shaders' }
  const textureHtml = s3.renderPrewarm()
  assert.doesNotMatch(textureHtml, /99\.0 PSOs\/sec/)
  assert.match(textureHtml, /7 \/ 10 textures · Disk cache 320 MiB/)
  assert.match(textureHtml, /data-prewarm-stage="3" aria-current="step"/)
  assert.doesNotMatch(textureHtml, /prewarm-ready-badge/)
  s3.shaderStats.stages[2].done = 10
  s3.shaderStats.stages[2].total = 10
  assert.match(s3.renderPrewarm(), /Finishing…/)

  // A completed complete-core run keeps the Stage 3 category Ready badges visible.
  const finished3 = { ...stage3, categories: categories.map(category => ({ ...category, ready: true })) }
  const s4 = fixture([{ path: 'game', title: 'Game', shaders: 'ready' }],
    { stages: [stage1, stage2, finished3], activeStage: null, prewarmLevel: 'complete-core', finalState: 'finished' })
  s4.config.prewarmLevel = 'complete-core'
  const doneHtml = s4.renderPrewarm()
  assert.match(doneHtml, /class="prewarm-progress" id="prewarm-progress" aria-live="polite">/)
  assert.match(doneHtml, /Shader preparation finished/)
  assert.match(doneHtml, /prewarm-ready-badge">● Ready/)
  assert.match(doneHtml, /data-prewarm-cancel disabled/)

  // A stage failure suppresses every category Ready badge.
  const failedStage = { ...finished3, failed: 1, categories: finished3.categories.map(category => ({ ...category, ready: false })) }
  const s5 = fixture([{ path: 'game', title: 'Game', shaders: 'ready' }],
    { stages: [stage1, stage2, failedStage], activeStage: null, prewarmLevel: 'complete-core', finalState: 'finished' })
  assert.doesNotMatch(s5.renderPrewarm(), /prewarm-ready-badge/)
})

test('persisted complete-core readiness requires core and detailed texture manifests', () => {
  const s = fixture([{ path: 'game', title: 'Game', shaders: 'never', prepareMode: 'full' }])
  s.config.prewarmLevel = 'complete-core'
  s.cacheCounts = { translatedShaders: 100, pipelineRecords: 200, coreTextures: 0, detailedTextures: 0, completeTextures: 0 }
  assert.equal(s.copyNeedsPrewarm(s.config.library[0]), true)
  s.cacheCounts = { translatedShaders: 100, pipelineRecords: 200, coreTextures: 1, detailedTextures: 0, completeTextures: 1 }
  assert.equal(s.copyNeedsPrewarm(s.config.library[0]), true)
  s.cacheCounts = { translatedShaders: 100, pipelineRecords: 200, coreTextures: 0, detailedTextures: 2, completeTextures: 2 }
  assert.equal(s.copyNeedsPrewarm(s.config.library[0]), true)
  s.cacheCounts = { translatedShaders: 100, pipelineRecords: 200, coreTextures: 1, detailedTextures: 2, completeTextures: 3 }
  assert.equal(s.copyNeedsPrewarm(s.config.library[0]), false)
  assert.equal(s.statusFor(s.config.library[0]).label, 'Ready')
  assert.match(s.statusFor(s.config.library[0]).detail, /Textures 3/)
})
