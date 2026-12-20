import assert from 'node:assert/strict'
import test from 'node:test'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'
import { launcherScript, statements } from './launcher-source.mjs'

const names = ['fitAutoZoom', 'windowZoom']
const constants = ['AUTO_SCALE_BOOST', 'MAXIMIZED_SCALE_FACTOR']
const parts = statements.filter(node =>
  (ts.isFunctionDeclaration(node) && names.includes(node.name?.text)) ||
  (ts.isVariableStatement(node) && constants.includes(node.declarationList.declarations[0].name.getText())))
assert.equal(parts.length, names.length + constants.length)
const context = {}
runInNewContext(launcherScript(parts.map(node => node.getText().replace(/^export /, '')).join('\n')), context)

test('automatic zoom gives the interface a little more room', () => {
  assert.equal(context.fitAutoZoom(1040, 700, 1, false), 1.05)
  assert.equal(context.fitAutoZoom(1040, 700, 1, true), 1)
  assert.equal(context.fitAutoZoom(1600, 900, 1, false), 1.35)
  assert.equal(context.fitAutoZoom(1600, 900, 1, true), 1.3)
  assert.equal(context.fitAutoZoom(1920, 1080, 1, false), 1.6)
  assert.equal(context.fitAutoZoom(1920, 1080, 1, true), 1.55)
  assert.equal(context.fitAutoZoom(1366, 768, 1, false), 1.15)
  assert.equal(context.fitAutoZoom(1366, 768, 1, true), 1.1)
  assert.equal(context.fitAutoZoom(1024, 768, 1, false), 1.05)
  assert.equal(context.fitAutoZoom(1024, 768, 1, true), 1)
  assert.equal(context.fitAutoZoom(2560, 1440, 2, true), 1.05)
  assert.equal(context.fitAutoZoom(800, 600, 1, true), 0.85)
})

test('manual zoom shrinks only a little when the window is maximized', () => {
  assert.equal(context.windowZoom(1.3, false), 1.3)
  assert.equal(context.windowZoom(1.3, true), 1.24)
  assert.equal(context.windowZoom(1, true), 0.95)
  assert.equal(context.windowZoom(0.9, true), 0.86)
})
