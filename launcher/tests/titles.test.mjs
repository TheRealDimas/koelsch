import assert from 'node:assert/strict'
import { readdirSync } from 'node:fs'
import test from 'node:test'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'
import { launcherScript, modules } from './launcher-source.mjs'

const file = modules.find(node => node.fileName === 'pages/titles.ts')
assert.ok(file, 'pages/titles.ts exists')
const titleFieldSelector = "const TITLE_FIELD_SELECTOR = 'input[id], select[id], textarea[id]'"
const addTitleFieldIds = ['title-add-id', 'title-add-name', 'title-add-exe', 'title-add-dir']
const dlcFieldIds = titleId => [`title-dlc-id-${titleId}`, `title-dlc-name-${titleId}`, `title-dlc-dir-${titleId}`]
const titleFixture = {
  id: '7952987A', name: 'Xbox Series Title', primary: true, executable: 'game.exe', gameDir: 'E:/Games', gameExists: true,
  saveDir: 'C:/saves', saveSlots: 2, modsDir: 'C:/mods', modsCount: 0,
  overridesDir: 'C:/overrides', overrides: [], enabledOverrides: 0,
  dlcDir: 'C:/dlc', dlc: [], enabledDlc: 0,
  viseDir: 'C:/vise', shadersDir: 'C:/shaders', directOverrideDir: 'C:/direct',
}

function renderTitleCard(context = {}) {
  const source = [declaration('dlcFieldIds'), declaration('titleCard'), 'titleCard(title)'].join('\n')
  return runInNewContext(launcherScript(source), {
    title: titleFixture,
    icons: { folder: '<svg></svg>' },
    t: value => value,
    tx: (source, ...args) => String(source).replace('{0}', String(args[0] ?? '')),
    esc: value => String(value),
    ...context,
  })
}

function declaration(name, fileName = 'pages/titles.ts') {
  const source = fileName === 'pages/titles.ts' ? file : modules.find(node => node.fileName === fileName)
  const node = source?.statements.find(item => ts.isFunctionDeclaration(item) && item.name?.text === name)
  assert.ok(node, `${name} exists`)
  return node.getText().replace(/^export /, '')
}

test('Add title form uses generic placeholders and keeps its editable fields', () => {
  const html = runInNewContext(launcherScript(declaration('renderAddTitleForm')) + '\nrenderAddTitleForm()', {
    esc: value => value,
    tx: value => value,
  })
  for (const id of addTitleFieldIds) {
    assert.match(html, new RegExp(`id="${id}"`))
  }
  assert.match(html, /placeholder="Executable \(optional\)"/)
  assert.doesNotMatch(html, /game_scarlett_master\.exe/)
})

test('title refresh updates only the title section and keeps typed add and DLC input and focus', () => {
  const ids = [...addTitleFieldIds, ...dlcFieldIds('7952987A')]
  const makeFields = values => Object.fromEntries(ids.map(id => [id, {
    id, value: values[id] ?? '', selectionStart: null, selectionEnd: null, focused: false,
    focus() { this.focused = true },
    setSelectionRange(start, end) { this.selectionStart = start; this.selectionEnd = end },
  }]))
  const typed = {
    'title-add-id': '1234ABCD',
    'title-add-name': 'My Game',
    'title-add-dir': 'C:/Game',
    'title-dlc-id-7952987A': '9PN4LLBR8RCH',
    'title-dlc-name-7952987A': 'Expansion',
    'title-dlc-dir-7952987A': 'C:/DLC',
  }
  for (const activeId of ['title-add-name', 'title-dlc-id-7952987A']) {
    let fields = makeFields(typed)
    fields[activeId].selectionStart = 2
    fields[activeId].selectionEnd = 5
    let replaced = ''
    let redraws = 0
    const section = {
      contains: node => Object.values(fields).includes(node),
      querySelectorAll: () => Object.values(fields),
      set outerHTML(value) {
        replaced = value
        fields = makeFields({})
      },
    }
    const document = {
      activeElement: fields[activeId],
      getElementById(id) {
        if (id === 'title-extensions') return section
        return fields[id] ?? null
      },
    }
    const state = {
      tab: 'Mods',
      document,
      renderTitleExtensions: () => '<section id="title-extensions">fresh</section>',
    }
    state.renderPane = () => { redraws++ }
    const script = [
      titleFieldSelector,
      declaration('collectTitleFields'),
      declaration('snapshotTitleFields'),
      declaration('restoreTitleFields'),
      declaration('titleElementById'),
      declaration('redrawTitles'),
      'redrawTitles()',
    ].join('\n')
    runInNewContext(launcherScript(script), state)
    assert.equal(replaced, '<section id="title-extensions">fresh</section>')
    assert.equal(redraws, 0)
    for (const [id, value] of Object.entries(typed)) assert.equal(fields[id].value, value, id)
    assert.equal(fields[activeId].focused, true, activeId)
    assert.equal(fields[activeId].selectionStart, 2, activeId)
    assert.equal(fields[activeId].selectionEnd, 5, activeId)
  }
})

test('title refresh never redraws the whole Mods pane on success or catalog error', async () => {
  for (const failure of [false, true]) {
    let replaced = 0
    let paneRedraws = 0
    const section = {
      contains: () => false,
      querySelectorAll: () => [],
      set outerHTML(_) { replaced++ },
    }
    const state = {
      tab: 'Mods',
      titlesRequest: 0,
      document: { activeElement: null, getElementById: id => id === 'title-extensions' ? section : null },
      titleCatalog: async () => {
        if (failure) throw new Error('catalog failed')
        return { registryPath: 'registry.json', titles: [] }
      },
      renderTitleExtensions: () => '<section id="title-extensions">fresh</section>',
      renderPane: () => { paneRedraws++ },
    }
    const script = [
      titleFieldSelector,
      declaration('collectTitleFields'),
      declaration('snapshotTitleFields'),
      declaration('restoreTitleFields'),
      declaration('titleElementById'),
      declaration('applyCatalog'),
      declaration('redrawTitles'),
      declaration('refreshTitles'),
      'refreshTitles()',
    ].join('\n')
    await runInNewContext(launcherScript(script), state)
    assert.equal(paneRedraws, 0, failure ? 'error path redraws whole pane' : 'success path redraws whole pane')
    assert.equal(replaced, 1)
    if (failure) assert.equal(state.titlesError, 'Error: catalog failed')
    else assert.equal(state.titlesError, undefined)
  }
})

test('title snapshots skip refreshed checkboxes and file inputs', () => {
  const fields = {
    draft: { id: 'title-dlc-id-7952987A', value: '9PN4LLBR8RCH', type: 'text' },
    toggle: { id: 'title-dlc-toggle-7952987A-9PN4LLBR8RCH', value: 'on', type: 'checkbox', checked: true },
    file: { id: 'title-file', value: 'C:/fake.exe', type: 'file' },
  }
  const script = [
    titleFieldSelector,
    declaration('collectTitleFields'),
    declaration('snapshotTitleFields'),
    'snapshotTitleFields(root)',
  ].join('\n')
  const snapshots = runInNewContext(launcherScript(script), {
    root: { querySelectorAll: () => Object.values(fields) },
  })
  assert.equal(snapshots.length, 1)
  assert.deepEqual([snapshots[0].id, snapshots[0].value], ['title-dlc-id-7952987A', '9PN4LLBR8RCH'])
})

test('process status changes on Mods refresh the mods section without a full pane redraw', () => {
  const calls = []
  const state = {
    tab: 'Mods',
    process: { active: true, kind: 'play' },
    payload: { kind: 'play', active: false, failed: false, cancelled: false },
    telemetry: {},
    redrawMods: () => calls.push('mods'),
    renderPane: () => calls.push('pane'),
    updateChrome: () => calls.push('chrome'),
    refreshSettings() {}, refreshBindings() {}, showProcessResult() {}, finishPreparation() { return false },
    setNotice() {}, firstRunPending: false, finishPrewarm() {}, launchProcess() {},
  }
  const script = declaration('handleProcessStatus', 'main.ts') + '\nhandleProcessStatus(payload)'
  runInNewContext(launcherScript(script), state)
  assert.deepEqual(calls, ['mods', 'chrome'])
})

test('saving a DLC clears its fields only after success', async () => {
  const ids = dlcFieldIds('7952987A')
  for (const succeeds of [true, false]) {
    const fields = Object.fromEntries(ids.map((id, index) => [id, {
      id, value: ['9PN4LLBR8RCH', 'Expansion', 'C:/DLC'][index],
    }]))
    const saved = []
    const trigger = { dataset: { titleId: '7952987A' } }
    const state = {
      config: { test: true },
      document: { getElementById: id => fields[id] ?? null },
      trigger,
      saveTitleDlc: async (...args) => {
        saved.push(args)
        if (!succeeds) throw new Error('save failed')
        return { registryPath: 'registry.json', titles: [] }
      },
    }
    const script = [
      'async function saveCatalog(work) { try { await work(); return true } catch (error) { state.error = String(error); return false } }',
      declaration('dlcFieldIds'),
      declaration('clearFields'),
      declaration('clearDlcFields'),
      declaration('inputValue'),
      declaration('runTitleAction'),
      "runTitleAction('titles-add-dlc', trigger)",
    ].join('\n')
    await runInNewContext(launcherScript(script), state)
    assert.deepEqual(saved, [[{ test: true }, '7952987A', '9PN4LLBR8RCH', 'Expansion', 'C:/DLC', true]])
    const expected = succeeds ? '' : { 'title-dlc-id-7952987A': '9PN4LLBR8RCH', 'title-dlc-name-7952987A': 'Expansion', 'title-dlc-dir-7952987A': 'C:/DLC' }
    for (const id of ids) assert.equal(fields[id].value, succeeds ? expected : expected[id], id)
    if (!succeeds) {
      assert.equal(fields['title-dlc-id-7952987A'].value, '9PN4LLBR8RCH')
      assert.equal(state.error, 'Error: save failed')
    }
  }
})

test('title folder buttons name each folder and keep their open kind', () => {
  const html = renderTitleCard()
  const buttons = [...html.matchAll(/<button\b[^>]*\bdata-action="title-open"[^>]*>([\s\S]*?)<\/button>/g)]
  const expected = [
    ['saves', 'Saves'], ['mods', 'Mods'], ['overrides', 'Overrides'],
    ['direct-overrides', 'Direct overrides'], ['dlc', 'DLC'], ['vise', 'VISE'], ['shaders', 'Shaders'],
  ]
  assert.equal(buttons.length, expected.length)
  for (const [index, [kind, label]] of expected.entries()) {
    const [button, body] = buttons[index]
    assert.match(button, new RegExp(`data-kind="${kind}"`))
    assert.match(button, new RegExp(`aria-label="Open ${label}"`))
    assert.match(body, new RegExp(`<span>${label}</span>`))
  }
})

test('title folder labels use translated catalog text and exist in all 13 locales', async () => {
  const localeDir = new URL('../src/locales/', import.meta.url)
  const files = readdirSync(localeDir).filter(file => file.endsWith('.ts'))
  assert.equal(files.length, 13)
  for (const file of files) {
    const { default: catalog } = await import(new URL(file, localeDir))
    for (const key of ['Folders', 'Saves', 'Mods', 'Overrides', 'Direct overrides', 'Shaders', 'Open {0}']) {
      assert.ok(catalog[key]?.trim(), `${file} missing ${key}`)
    }
  }
  const catalog = (await import(new URL('de.ts', localeDir))).default
  const translate = (source, ...args) => {
    const text = catalog[source] ?? source
    return args.length ? text.replace(/\{(\d+)\}/g, (_, index) => String(args[Number(index)] ?? `{${index}}`)) : text
  }
  const html = renderTitleCard({ t: translate, tx: translate, esc: value => String(value) })
  const buttons = [...html.matchAll(/<button\b[^>]*\bdata-action="title-open"[^>]*>([\s\S]*?)<\/button>/g)]
  const expected = [
    ['saves', 'Spielstände'], ['mods', 'Mods'], ['overrides', 'Overrides'],
    ['direct-overrides', 'Direkte Overrides'], ['dlc', 'DLC'], ['vise', 'VISE'], ['shaders', 'Shader'],
  ]
  assert.equal(buttons.length, expected.length)
  for (const [index, [kind, label]] of expected.entries()) {
    const [button, body] = buttons[index]
    assert.match(button, new RegExp(`data-kind="${kind}"`))
    assert.match(button, new RegExp(`aria-label="${label} öffnen"`))
    assert.match(body, new RegExp(`<span>${label}</span>`))
  }
})

test('Mods refresh replaces only the mods section and leaves title controls alone', () => {
  let replaced = ''
  let paneRedraws = 0
  let chromeUpdates = 0
  const current = {
    contains: () => false,
    set outerHTML(value) { replaced = value },
  }
  const state = {
    tab: 'Mods',
    document: {
      activeElement: null,
      querySelector: selector => selector === '.mods-page' ? current : null,
      getElementById: () => null,
    },
    renderModsSection: () => '<div class="mods-page">fresh</div>',
    renderPane: () => { paneRedraws++ },
    updateChrome: () => { chromeUpdates++ },
  }
  runInNewContext(launcherScript(declaration('redrawMods', 'pages/mods.ts') + '\nredrawMods()'), state)
  assert.equal(replaced, '<div class="mods-page">fresh</div>')
  assert.equal(paneRedraws, 0)
  assert.equal(chromeUpdates, 1)
})
