import assert from 'node:assert/strict'
import test from 'node:test'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'
import { launcherScript, statements } from './launcher-source.mjs'

const names = ['prewarmLevel', 'prewarmMode', 'fullPipelineTotal', 'copyNeedsPrewarm', 'activePrewarm',
  'prewarmActive', 'percentText', 'progressValues', 'prewarmProgressHtml', 'updatePrewarmProgress',
  'statusFor', 'levelButton', 'modeButton', 'renderPrewarm']
const parts = statements.filter(node => ts.isFunctionDeclaration(node) && names.includes(node.name?.text))
assert.equal(parts.length, names.length)
const script = launcherScript(parts.map(node => node.getText().replace(/^export /, '')).join('\n'))

function fixture(library) {
  const state = {
    config: { library },
    prewarmQueue: [],
    shaderStats: {},
    esc: String,
    icons: { shaders: 'icon' },
    getLanguage: () => 'en',
    t: (key, ...values) => key.replace(/\{(\d+)\}/g, (_, index) => values[index]),
    tx: String,
    libraryCopies: () => state.config.library,
  }
  runInNewContext(script, state)
  return state
}

test('prewarm exposes Quick and Full options with dynamic full pipeline totals', () => {
  const s = fixture([{ path: 'game', title: 'Game', shaders: 'ready', pipelines: 25758,
    prepared: 25758, prepareMode: 'balanced' }])
  s.config.prewarmLevel = 'essential'
  let html = s.renderPrewarm()
  assert.match(html, /Shader & Pipeline Prewarm/)
  assert.match(html, /Quick Prewarm \(Known Shaders\)/)
  assert.match(html, /Full Prewarm \(100,000\+ Pipelines\)/)
  assert.match(html, /data-prewarm-pause/)
  assert.match(html, /data-prewarm-cancel/)
  assert.match(html, /Shaders ready/)
  assert.match(html, /Pipelines 25,758/)
  assert.equal(s.prewarmLevel(), 'essential')
  assert.equal(s.prewarmMode(), 'balanced')

  s.config.library = [{ path: 'game', title: 'Game', shaders: 'ready', pipelines: 104321,
    prepared: 25758, prepareMode: 'full' }]
  s.config.prewarmLevel = 'complete'
  html = s.renderPrewarm()
  assert.match(html, /Full Prewarm \(104,321 Pipelines\)/)
  assert.doesNotMatch(html, /100,000\+ Pipelines/)
  assert.equal(s.prewarmMode(), 'full')
})
