import assert from 'node:assert/strict'
import test from 'node:test'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'
import { ShaderStats } from '../src/shaderStats.ts'
import { launcherScript, statements } from './launcher-source.mjs'

// Exercise the Logs progress panel with the same functions used by the app.
const names = ['stageTitle', 'activePrewarm', 'prewarmActive', 'prewarmCompleted', 'prewarmVisible',
  'stageState', 'stagePct', 'stageCounter', 'categoryLabel', 'categoriesHtml', 'stagesHtml', 'percentText',
  'progressValues', 'prewarmProgressHtml', 'shaderPreparing', 'prewarmRun', 'stageProgressPresent',
  'logsProgressVisible', 'logsPanelVisible', 'setLogsProgressCleared', 'logsProgressTitle', 'logsProgressCellsHtml',
  'logsProgressRate', 'logsProgressEta', 'logsProgressHtml', 'updateLogsProgress', 'updatePrewarmProgress']
const parts = statements.filter(node => ts.isFunctionDeclaration(node) && names.includes(node.name?.text))
const flag = statements.filter(node => ts.isVariableStatement(node) &&
  node.declarationList.declarations.some(declaration => declaration.name.getText() === 'logsProgressCleared'))
assert.equal(parts.length, names.length)
assert.equal(flag.length, 1)
const script = launcherScript([...flag, ...parts].map(node => node.getText().replace(/^export /, '')).join('\n'))

function fixture() {
  const state = {
    config: { library: [], prewarmLevel: 'complete' },
    prewarmPath: null,
    prewarmRunLevel: null,
    prewarmPaused: false,
    process: null,
    telemetry: null,
    shaderResult: undefined,
    shaderStats: new ShaderStats(),
    esc: String,
    t: (key, ...values) => key.replace(/\{(\d+)\}/g, (_, index) => values[index]),
    tx: String,
    getLanguage: () => 'en',
    formatDuration: ms => Math.round(ms / 1000) + 's',
    formatBytes: bytes => Math.round(bytes / (1024 * 1024)) + ' MiB',
    Date: { now: () => 10_000 },
  }
  runInNewContext(script, state)
  return state
}

test('Logs progress panel mirrors shader log lines and shows counts', () => {
  const s = fixture()
  let html = s.logsProgressHtml()
  assert.match(html, /id="logs-progress" aria-live="polite" hidden>/)

  s.process = { active: true, kind: 'shaders' }
  s.shaderStats.ingest('PROGRESS 2/5')
  html = s.logsProgressHtml()
  assert.match(html, /id="logs-progress" aria-live="polite">/)
  assert.match(html, /id="logs-progress-title">Preparing shaders</)
  assert.match(html, /id="logs-progress-pct">40%</)
  assert.match(html, /aria-valuenow="40"/)
  assert.match(html, /id="logs-c-progress">2 \/ 5</)
  assert.match(html, /id="logs-progress-stages" hidden>/)
  assert.match(html, /id="logs-progress-actions" hidden>/)

  s.shaderStats.ingest('prepared 5/5 shaders (3 cached, 2 newly translated, 3 pipelines, 0 skipped)')
  s.process = { active: false, kind: 'shaders' }
  s.shaderResult = { interrupted: false }
  html = s.logsProgressHtml()
  assert.match(html, /id="logs-progress-title">Shader preparation finished</)
  assert.match(html, /id="logs-c-progress">5 \/ 5</)
  assert.match(html, /id="logs-c-cached">3</)
  assert.match(html, /id="logs-c-pipelines">3</)
  assert.match(html, /id="logs-progress-eta">-/)
})

test('Logs prewarm panel shows stage counts, pause state and updates in place', () => {
  const s = fixture()
  const nodes = { 'prewarm-progress': undefined }
  const makeNode = id => nodes[id] = {
    id, hidden: false, textContent: '', innerHTML: '', style: {}, attrs: {},
    classList: { values: new Set(), toggle(name, on) { if (on) this.values.add(name); else this.values.delete(name) } },
    setAttribute(name, value) { this.attrs[name] = value },
    removeAttribute(name) { delete this.attrs[name] },
    querySelector: () => undefined,
  }
  for (const id of ['logs-progress', 'logs-progress-title', 'logs-progress-pct', 'logs-progress-track',
    'logs-progress-fill', 'logs-progress-counts', 'logs-progress-stages', 'logs-progress-rate',
    'logs-progress-eta', 'logs-progress-actions']) makeNode(id)
  const buttons = { pause: { textContent: '', disabled: false }, cancel: { textContent: '', disabled: false } }
  nodes['logs-progress'].querySelector = selector => selector.includes('pause') ? buttons.pause : buttons.cancel
  s.document = { getElementById: id => nodes[id] }

  s.prewarmPath = 'game'
  s.process = { active: true, kind: 'shaders' }
  s.telemetry = { startedAt: 4000 }
  for (const line of [
    'PREWARM_MODE complete',
    'PREWARM_STAGE 1/3 shaders',
    'PREWARM_STAGE_DONE 1/3 25758 25985 failed=0',
    'PREWARM_STAGE 2/3 pipelines',
    'WARM_READY 104321',
    'WARM_PROGRESS 5000/104321 cached=4000 compiled=1000 failed=0 rate=12.5 eta_ms=9000',
  ]) s.shaderStats.ingest(line)
  let html = s.logsProgressHtml()
  assert.match(html, /Prewarming shaders, pipelines and textures/)
  assert.match(html, /25,758 \/ 25,985 shaders/)
  assert.match(html, /5,000 \/ 104,321 pipelines/)
  assert.match(html, /data-prewarm-pause>Pause</)
  assert.match(html, /data-prewarm-cancel>Cancel</)
  assert.match(html, /12\.5 PSOs\/sec/)
  assert.match(html, /9s/)

  s.prewarmPaused = true
  s.updatePrewarmProgress()
  assert.equal(nodes['logs-progress'].hidden, false)
  assert.equal(nodes['logs-progress-title'].textContent, 'Paused')
  assert.equal(nodes['logs-progress-pct'].textContent, '35%')
  assert.equal(nodes['logs-progress-fill'].style.width, '35%')
  assert.deepEqual([...nodes['logs-progress-track'].classList.values], [])
  assert.match(nodes['logs-progress-counts'].innerHTML, /Processed<\/dt><dd id="logs-c-progress">5,000 \/ 104,321</)
  assert.match(nodes['logs-progress-stages'].innerHTML, /5,000 \/ 104,321 pipelines/)
  assert.equal(nodes['logs-progress-actions'].hidden, false)
  assert.equal(buttons.pause.textContent, 'Resume')
  assert.equal(buttons.pause.disabled, false)
  assert.equal(buttons.cancel.disabled, false)
  assert.equal(nodes['logs-progress-rate'].textContent, '12.5 PSOs/sec')
  assert.equal(nodes['logs-progress-eta'].textContent, '9s')

  s.prewarmPaused = false
  for (const line of [
    'warm         104321/104321 pipelines (104321 cached, 0 compiled, 0 failed, 0 skipped)',
    'PREWARM_STAGE_DONE 2/3 104321 104321 failed=0',
    'PREWARM_STAGE 3/3 textures',
    'PREWARM_STAGE_SKIPPED 3/3 not-requested',
    'PREWARM_STATE finished',
  ]) s.shaderStats.ingest(line)
  s.process = { active: false, kind: 'shaders' }
  s.prewarmPath = null
  s.shaderResult = { interrupted: false }
  s.updatePrewarmProgress()
  assert.equal(nodes['logs-progress-title'].textContent, 'Shader preparation finished')
  assert.equal(nodes['logs-progress-pct'].textContent, '100%')
  assert.equal(nodes['logs-progress-eta'].textContent, '-')
  assert.equal(nodes['logs-progress-rate'].textContent, '-')
  assert.equal(buttons.pause.disabled, true)
  assert.equal(buttons.cancel.disabled, true)

  // Clearing the console hides retained results until new shader lines arrive.
  assert.equal(s.setLogsProgressCleared(true), false)
  s.updatePrewarmProgress()
  assert.equal(nodes['logs-progress'].hidden, true)
  assert.match(s.logsProgressHtml(), /id="logs-progress" aria-live="polite" hidden>/)
  assert.equal(s.setLogsProgressCleared(false), true)
  s.updatePrewarmProgress()
  assert.equal(nodes['logs-progress'].hidden, false)

  // A running game hides the retained shader results from the Logs panel.
  s.process = { active: true, kind: 'play' }
  assert.match(s.logsProgressHtml(), /id="logs-progress" aria-live="polite" hidden>/)
})

test('Logs progress includes file scanning in the bar before shader translation', () => {
  const s = fixture()
  s.prewarmPath = 'game'
  s.process = { active: true, kind: 'shaders' }
  s.telemetry = { startedAt: 4000 }
  for (const line of [
    'PREWARM_MODE complete',
    'PREWARM_STAGE 1/3 shaders',
    'containers   scanning for shaders (files scanned: 30/120, unique shaders: 12, processed: 12)',
  ]) s.shaderStats.ingest(line)
  let html = s.logsProgressHtml()
  assert.match(html, /30 \/ 120 files scanned/)
  assert.match(html, /id="logs-c-progress">30 \/ 120 files scanned</)
  assert.match(html, /Shaders found<\/dt><dd id="logs-c-shaders">12</)
  assert.doesNotMatch(html, /id="logs-c-cached"/)
  assert.match(html, /id="logs-progress-pct">2%</)
  assert.match(html, /id="logs-progress-title">Prewarming shaders, pipelines and textures/)
  assert.ok(html.includes('Scanned</dt><dd id="logs-c-progress">30'))
  assert.doesNotMatch(html, /indeterminate/)
  assert.match(html, /aria-valuenow="2"/)
  assert.match(html, /data-prewarm-stage="1" aria-current="step"/)

  s.shaderStats.ingest('containers   scanning for shaders (files scanned: 120/120, unique shaders: 40, processed: 40)')
  html = s.logsProgressHtml()
  assert.match(html, /120 \/ 120 files scanned/)
  assert.match(html, /id="logs-c-progress">120 \/ 120 files scanned</)
  assert.match(html, /Shaders found<\/dt><dd id="logs-c-shaders">40</)
  assert.match(html, /id="logs-progress-pct">7%/)

  s.shaderStats.ingest('PROGRESS 0/100')
  html = s.logsProgressHtml()
  assert.match(html, /0 \/ 100 shaders/)
  assert.match(html, /id="logs-progress-pct">7%/, 'the bar must not move backwards after the scan')
  assert.equal(s.stagePct(1), 20)

  s.shaderStats.ingest('PROGRESS 50/100')
  html = s.logsProgressHtml()
  assert.match(html, /50 \/ 100 shaders/)
  assert.match(html, /id="logs-progress-pct">20%/)
  assert.equal(s.stagePct(1), 60)
})

test('Logs progress includes scanning in a single-bar preparation run', () => {
  const s = fixture()
  s.process = { active: true, kind: 'shaders' }
  s.telemetry = { startedAt: 4000 }
  s.shaderStats.ingest('containers   scanning for shaders (files scanned: 30/120, unique shaders: 12, processed: 0)')
  let html = s.logsProgressHtml()
  assert.match(html, /id="logs-progress-title">Preparing shaders/)
  assert.match(html, /Scanned<\/dt><dd id="logs-c-progress">30 \/ 120 files scanned</)
  assert.ok(html.includes('<dt>Shaders found</dt><dd id="logs-c-shaders">12</dd>'))
  assert.match(html, /id="logs-progress-pct">5%/)
  assert.match(html, /id="logs-c-progress">30 \/ 120/)
  assert.match(html, /id="logs-progress-stages" hidden>/)

  s.shaderStats.ingest('PROGRESS 0/100')
  html = s.logsProgressHtml()
  assert.match(html, /id="logs-progress-pct">20%/)
  assert.match(html, /id="logs-c-progress">0 \/ 100</)
  s.shaderStats.ingest('PROGRESS 50/100')
  html = s.logsProgressHtml()
  assert.match(html, /id="logs-progress-pct">60%/)
})

test('Logs progress reports stage failures without blocking completion', () => {
  const s = fixture()
  s.prewarmPath = 'game'
  s.process = { active: true, kind: 'shaders' }
  for (const line of [
    'PREWARM_MODE complete', 'PREWARM_STAGE 1/3 shaders',
    'PREWARM_STAGE_DONE 1/3 10 10 failed=0', 'PREWARM_STAGE 2/3 pipelines',
    'warm         100/100 pipelines (50 cached, 48 compiled, 2 failed, 0 skipped)',
    'PREWARM_STAGE_DONE 2/3 100 100 failed=2', 'PREWARM_STAGE_SKIPPED 3/3 not-requested',
    'PREWARM_STATE finished',
  ]) s.shaderStats.ingest(line)
  s.process = { active: false, kind: 'shaders' }
  s.prewarmPath = null
  s.shaderResult = { interrupted: false }
  assert.match(s.logsProgressHtml(), /id="logs-progress-title">Shader preparation finished</)
})
