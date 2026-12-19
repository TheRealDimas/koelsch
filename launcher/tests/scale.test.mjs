import assert from 'node:assert/strict'
import test from 'node:test'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'
import { launcherScript, statements } from './launcher-source.mjs'

const names = ['fitAutoZoom', 'windowZoom']
const parts = statements.filter(node =>
  (ts.isFunctionDeclaration(node) && names.includes(node.name?.text)) ||
  (ts.isVariableStatement(node) && node.declarationList.declarations[0].name.getText() === 'MAXIMIZED_AUTO_FACTOR'))
assert.equal(parts.length, names.length + 1)
const context = {}
runInNewContext(launcherScript(parts.map(node => node.getText().replace(/^export /, '')).join('\n')), context)

test('automatic zoom shrinks a little when the window is maximized', () => {
  assert.equal(context.fitAutoZoom(1920, 1080, 1, false), 1.5)
  assert.equal(context.fitAutoZoom(1920, 1080, 1, true), 1.4)
  assert.equal(context.fitAutoZoom(1366, 768, 1, false), 1.1)
  assert.equal(context.fitAutoZoom(1366, 768, 1, true), 1)
  assert.equal(context.fitAutoZoom(1024, 768, 1, false), 1)
  assert.equal(context.fitAutoZoom(1024, 768, 1, true), 0.9)
  assert.equal(context.fitAutoZoom(2560, 1440, 2, true), 0.95)
  assert.equal(context.fitAutoZoom(800, 600, 1, true), 0.85)
})

test('manual zoom also shrinks a little when the window is maximized', () => {
  assert.equal(context.windowZoom(1.3, false), 1.3)
  assert.equal(context.windowZoom(1.3, true), 1.17)
  assert.equal(context.windowZoom(1, true), 0.9)
  assert.equal(context.windowZoom(0.9, true), 0.81)
})
