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

test('the library card shows the last-played status where the prewarm status was', () => {
  for (const lastPlayed of [0, 1700000000]) {
    const s = fixture([{ ...copy, lastPlayed, shaders: 'never' }])
    const html = s.renderLibrary()
    const start = html.indexOf('<div class="copy-meta-line">')
    const meta = html.slice(start, html.indexOf('</div>', start))
    const compat = meta.indexOf('class="copy-compat"')
    const played = meta.indexOf('class="copy-played"')
    const shaders = meta.indexOf('class="copy-shaders never"')
    assert.ok(compat >= 0 && played > compat && shaders > played, meta)
    assert.match(meta, lastPlayed
      ? /copy-played">Last played [^<]+<\/span>[\s\S]*copy-shaders never"[\s\S]*>Not prewarmed<\/span>/
      : /copy-played">Not played yet<\/span>[\s\S]*copy-shaders never"[\s\S]*>Not prewarmed<\/span>/)
  }
})
