import assert from 'node:assert/strict'
import test from 'node:test'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'
import { launcherScript, modules } from './launcher-source.mjs'

const library = modules.find(file => file.fileName === 'library.ts')
const names = ['activeCopy', 'levelFor', 'needsPrewarmBeforePlay', 'stateLabel']
const parts = library.statements.filter(node =>
  (ts.isFunctionDeclaration(node) && names.includes(node.name?.text)) ||
  (ts.isVariableStatement(node) && node.declarationList.declarations[0].name.getText() === 'key'))
assert.equal(parts.length, names.length + 1)
const script = launcherScript(parts.map(node => node.getText().replace(/^export /, '')).join('\n'))

function fixture(path, gameDir) {
  const copy = {
    path, ready: true, prewarmState: 'partial', prewarmLevel: 'essential',
  }
  const state = {
    tx: text => text,
    config: {
      prewarmAuto: true,
      prewarmLevel: 'essential',
      paths: { gameDir },
      library: [copy],
    },
    copy,
  }
  runInNewContext(script, state)
  return state
}

test('auto prewarm follows the saved state and level, including partial runs', () => {
  const s = fixture('/games/title', '/games/title')
  assert.equal(s.needsPrewarmBeforePlay(), true, 'partial prewarm needs another attempt')
  s.copy.prewarmState = 'ready'
  assert.equal(s.needsPrewarmBeforePlay(), false)
  assert.equal(s.stateLabel(s.copy), 'Prewarm ready')

  s.config.prewarmLevel = 'complete'
  assert.equal(s.needsPrewarmBeforePlay(), true, 'a ready copy at another level needs prewarm')
  assert.equal(s.stateLabel(s.copy), 'Prewarm needed')
  s.copy.prewarmLevel = 'complete'
  assert.equal(s.needsPrewarmBeforePlay(), false)
  assert.equal(s.stateLabel(s.copy), 'Prewarm ready')

  s.config.prewarmAuto = false
  s.config.prewarmLevel = 'essential'
  assert.equal(s.needsPrewarmBeforePlay(), false)
})

test('path matching keeps case on Linux and folds it on Windows', () => {
  const s = fixture('/Games/Title', '/games/title')
  assert.equal(s.needsPrewarmBeforePlay(), true, 'Windows paths compare without case')
  s.copy.path = '/games/other'
  s.config.library[0] = s.copy
  assert.equal(s.needsPrewarmBeforePlay(), false, 'another path is not the active copy')
  s.copy.path = '/Games/Title'
  s.config.linux = { pins: {} }
  assert.equal(s.needsPrewarmBeforePlay(), false, 'Linux paths compare with case')
})
