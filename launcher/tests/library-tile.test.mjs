import assert from 'node:assert/strict'
import test from 'node:test'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'
import { launcherScript, statements } from './launcher-source.mjs'

// Render the Play library shelf through its actual markup functions.
const names = ['pathKey', 'libraryCopies', 'sortedCopies', 'formatLastPlayed', 'caseBadge', 'actionButtons',
  'caseSleeveHtml', 'compatibilityBadge', 'shaderStatus', 'cardHtml', 'addCopyHtml', 'renderLibrary']
const functions = statements.filter(node => ts.isFunctionDeclaration(node) && names.includes(node.name?.text))
const mark = statements.filter(node => ts.isVariableStatement(node) &&
  node.declarationList.declarations.some(declaration => declaration.name.getText() === 'xboxMark'))
assert.equal(functions.length, names.length)
assert.equal(mark.length, 1)
const script = launcherScript([...mark, ...functions].map(node => node.getText().replace(/^export /, '')).join('\n'))

function fixture(library, extra = {}) {
  const state = {
    config: { paths: { gameDir: 'C:/Game' }, library, linux: false },
    libraryBadges: {}, libraryRename: null, librarySort: 'recent', prewarmQueue: [],
    icons: new Proxy({}, { get: () => '<svg></svg>' }),
    tx: String,
    t: (key, ...values) => key.replace(/\{(\d+)\}/g, (_, index) => values[index]),
    esc: String,
    getLanguage: () => 'en',
    activeConsoleProfile: () => 'series-s',
    ...extra,
  }
  runInNewContext(script, state)
  return state
}

const copy = { path: 'C:/Game', title: 'Game', lastPlayed: 0, added: 1, shaders: 'ready', titleId: '7952987A' }

test('the big Add copy tile always sits in the shelf, next to copies or alone', () => {
  const s = fixture([copy])
  const html = s.renderLibrary()
  assert.match(html, /<div class="copy-grid"><article class="copy-card[^>]*>[\s\S]*<button type="button" class="copy-empty" data-library-action="add">/)
  assert.match(html, /<strong class="copy-empty-title">Add copy<\/strong>/)
  assert.match(html, /<span class="copy-empty-hint">Choose another folder with a copy of the game\.<\/span>/)

  const empty = fixture([]).renderLibrary()
  assert.match(empty, /<div class="copy-grid"><button type="button" class="copy-empty" data-library-action="add">/)
  assert.doesNotMatch(empty, /<article class="copy-card/)

  s.process = { active: true }
  assert.match(s.renderLibrary(), /<button type="button" class="copy-empty" data-library-action="add" disabled>/)
})
