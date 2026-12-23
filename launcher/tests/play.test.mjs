import assert from 'node:assert/strict'
import test from 'node:test'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'
import { advancedEngineFields, graphicsTabFields, hdrSliderFields, postfxFields, upscalingTabFields, worldFields } from '../src/controls.ts'
import { ShaderStats } from '../src/shaderStats.ts'
import { launcherScript, statements } from './launcher-source.mjs'

// Exercise the actual page logic, mocking only the host, storage and queues.
const names = ['getFieldDimState', 'runAction', 'upscalingPresetLabel', 'applyGraphicsPreset', 'applyBestPreset', 'applyPreset', 'applyPresetSettings', 'presetOverrides', 'upscalingPreset', 'graphicsPresets',
  'showFirstRun', 'requiredSetupFailure', 'firstRunReady', 'firstRunPlayHint', 'firstRunSubtitle',
  'matchesPreset', 'settingValue', 'formatChoiceLabel', 'beginPreparation', 'finishPreparation',
  'applyWithUndo', 'presetUndo', 'presetHistory', 'clearPresetHistory', 'activeConsoleProfile', 'consoleProfileEdit',
  'setPlayWhenDone', 'playWhenDone', 'preparationInputs', 'preparationPaths', 'shadersReady', 'preparedPipelines', 'activeReadyPipelines', 'isPlaying',
  'playHeading', 'statusText', 'updateTopbarLiveChip', 'updateActionbar', 'updateShaderDrawer', 'runtimeNote', 'dlssFgStackState',
  'requestPlayAfterFocus', 'renderFactsBarInner', 'progressValues', 'stageState']
const variables = ['TITLE_CASE', 'profiles', 'historyEntry', 'activeInputs', 'preparedInputs', 'launchAfter', 'focusAfterStart']
const parts = statements.filter(node =>
  (ts.isFunctionDeclaration(node) && names.includes(node.name?.text)) ||
  (ts.isVariableStatement(node) && variables.includes(node.declarationList.declarations[0].name.getText())))
assert.equal(parts.length, names.length + variables.length)
const script = launcherScript(parts.map(node => node.getText().replace(/^export /, '')).join('\n'))

function fixture(nvidia = true) {
  const elements = {}
  const writes = []
  const state = {
    advancedEngineFields, graphicsTabFields, hdrSliderFields, postfxFields, upscalingTabFields, worldFields, elements, writes,
    ready: true, hardwarePending: false, settingsLoaded: true, values: { frame_rate: '40' }, pendingSettingWrites: {},
    config: { launch: { console: 'series-s', resolution: '1920x1080' }, paths: { cacheDir: 'cache', dataDir: 'data' } },
    forkDefaultProfile() {},
    shaderStats: new ShaderStats(), telemetry: { startedAt: 1000 }, Date: { now: () => 11000 },
    setupChecks: [], selectedRuntimes: () => ({ pending: [], recommended: [] }),
    isNvidiaGpu: () => nvidia, compactGpuName: () => 'GPU', refreshSettingsViewPreservingFocus() {},
    el: id => elements[id], icons: { play: 'play', stop: 'stop' }, esc: String, tx: String,
    t: (key, ...values) => key.replace(/\{(\d+)\}/g, (_, index) => values[index]),
    pathsReady: () => true, getLanguage: () => 'en', formatDuration: ms => String(ms),
    saveConfig: async () => { writes.push('config') },
    flushSettingWrites() { writes.push({ ...state.pendingSettingWrites }); state.pendingSettingWrites = {} },
  }
  runInNewContext(script, state)
  return state
}

test('presets use one batch, preserve resolution and cap, and describe actual GPU choices', () => {
  for (const nvidia of [true, false]) {
    const s = fixture(nvidia)
    for (const [id, mode, draw, density, texture] of [
      ['max-fps', 'performance', '50%', '40%', '1 level down'],
      ['performance', 'balanced', '70%', '50%', 'full'],
      ['balanced', 'quality', '80%', '75%', 'full'],
      ['quality', 'quality', '100%', '100%', 'full'],
    ]) {
      s.applyGraphicsPreset(id)
      const batch = s.writes.pop()
      if (nvidia) assert.equal(s.writes.shift(), 'config')
      assert.equal(s.writes.length, 0)
      assert.equal(batch.frame_generation, '2x')
      assert.equal(batch.frame_generator, nvidia ? 'dlss' : 'fsr')
      assert.equal(batch.upscaler, batch.frame_generator)
      assert.equal(batch.upscaler_mode, mode)
      assert.equal(batch.draw_scale, draw)
      assert.equal(batch.crowd_density, density)
      assert.equal(batch.traffic_density, density)
      assert.equal(batch.texture_detail, texture)
      assert.equal(batch.reflex, undefined)
      assert.equal(s.config.launch.useMfgUnlocker, nvidia ? true : undefined)
      assert.equal(s.config.launch.console, 'series-s')
      assert.equal(s.config.launch.resolution, '1920x1080')
      assert.equal(s.values.frame_rate, '40')
      const selected = s.graphicsPresets().find(s.matchesPreset)
      assert.equal(selected.id, id)
      assert.match(selected.description, nvidia ? /DLSS FG 2×/ : /FSR FG 2×/)
      assert.ok(selected.description.includes(draw) && selected.description.includes(density))
      if (!nvidia) assert.doesNotMatch(selected.description, /Reflex|DLAA|MFG/)
    }
  }
})

test('individual changes clear the preset and the Settings shortcut remains limited to upscaling', () => {
  const s = fixture()
  s.hardwarePending = true
  s.applyGraphicsPreset('quality')
  assert.deepEqual(s.writes, [])
  s.hardwarePending = false
  s.applyGraphicsPreset('balanced')
  for (const [target, key, value] of [[s.values, 'upscaler', 'fsr'], [s.values, 'upscaler_mode', 'performance'],
    [s.values, 'draw_scale', '90%'], [s.values, 'texture_detail', '1 level down']]) {
    const previous = target[key]
    target[key] = value
    assert.equal(s.graphicsPresets().find(s.matchesPreset), undefined, key)
    if (previous == null) delete target[key]
    else target[key] = previous
    assert.equal(s.graphicsPresets().find(s.matchesPreset).id, 'balanced')
  }
  for (const [target, key, value] of [[s.config.launch, 'resolution', 'default'], [s.config.launch, 'console', 'series-x'],
    [s.values, 'frame_rate', '60']]) {
    const previous = target[key]
    target[key] = value
    assert.equal(s.graphicsPresets().find(s.matchesPreset)?.id, 'balanced', key)
    if (previous == null) delete target[key]
    else target[key] = previous
  }
  s.applyBestPreset()
  assert.deepEqual(s.writes.at(-1), {
    upscaler: 'dlss', upscaler_mode: 'quality', frame_generator: 'dlss', frame_generation: '2x',
  })
})

test('Play when done is consumed once and only a successful current run establishes readiness', () => {
  const s = fixture()
  assert.equal(s.shadersReady(), false)
  assert.equal(s.playHeading()[0], 'Play')
  assert.match(s.renderFactsBarInner(), /Shaders · Not checked/)
  s.beginPreparation()
  s.setPlayWhenDone(true)
  s.process = { kind: 'shaders', active: false }
  s.shaderStats.ingest('prepared 5/5 shaders (3 cached, 2 newly translated, 3 pipelines, 0 skipped)')
  assert.equal(s.finishPreparation(), true)
  assert.equal(s.shadersReady(), true)
  assert.equal(s.playHeading()[0], 'Ready to play')
  assert.match(s.renderFactsBarInner(), /class="dot ok"><\/span><span>Shaders · Ready \(3 pipelines\)/)
  assert.equal(s.playWhenDone(), false)
  assert.equal(s.finishPreparation(), false)
  s.values.depth_of_field = 'off'
  assert.equal(s.shadersReady(), false)
})

test('persisted shader and pipeline cache records establish readiness', () => {
  const s = fixture()
  s.config.paths.gameDir = 'C:/Game'
  s.cacheCounts = { translatedShaders: 25758, pipelineRecords: 94158, completeTextures: 89610 }
  assert.equal(s.shadersReady(), true)
  assert.equal(s.preparedPipelines(), 94158)
  assert.equal(s.playHeading()[0], 'Ready to play')
  assert.match(s.renderFactsBarInner(), /class="dot ok"><\/span><span>Shaders · Ready \(94,158 pipelines\)/)
})

test('auxiliary skips complete preparation and ready copies show their dynamic pipeline total', () => {
  const s = fixture()
  s.config.paths.gameDir = 'C:/Game'
  s.beginPreparation()
  s.setPlayWhenDone(true)
  s.process = { kind: 'shaders', active: false }
  s.shaderStats.ingest('prepared     25758/25985 shaders (25758 cached, 0 newly translated, 25758 pipelines, 227 auxiliary skipped, 0 failed)')
  assert.equal(s.finishPreparation(), true)
  assert.match(s.renderFactsBarInner(), /class="dot ok"><\/span><span>Shaders · Ready \(25,758 pipelines\)/)

  const warned = fixture()
  warned.config.paths.gameDir = 'C:/Game'
  warned.beginPreparation()
  warned.setPlayWhenDone(true)
  warned.process = { kind: 'shaders', active: false }
  warned.shaderStats.ingest('prepared     4/5 shaders (0 cached, 4 newly translated, 4 pipelines, 0 auxiliary skipped, 0 unsupported, 1 failed)')
  assert.equal(warned.finishPreparation(), true)

  const failedAll = fixture()
  failedAll.config.paths.gameDir = 'C:/Game'
  failedAll.beginPreparation()
  failedAll.setPlayWhenDone(true)
  failedAll.process = { kind: 'shaders', active: false }
  failedAll.shaderStats.ingest('prepared     0/5 shaders (0 cached, 0 newly translated, 0 pipelines, 0 auxiliary skipped, 0 unsupported, 5 failed)')
  assert.equal(failedAll.finishPreparation(), false)

  const stored = fixture()
  stored.config.paths.gameDir = 'C:/Game'
  stored.config.library = [{ path: 'c:/game', title: 'Game', shaders: 'ready', pipelines: 25758,
    prepared: 25758, prepareMode: 'balanced' }]
  assert.match(stored.renderFactsBarInner(), /class="dot ok"><\/span><span>Shaders · Ready \(25,758 pipelines\)/)
  stored.config.library[0].shaders = 'partial'
  assert.match(stored.renderFactsBarInner(), /Shaders · Not checked/)
})

test('cancelling, failure, compatibility, incomplete output and changed paths never auto-launch', () => {
  for (const change of [
    s => { s.process.cancelled = true }, s => { s.process.failed = true }, s => { s.stopping = true },
    s => { s.shaderStats.compatibility = true }, s => { s.shaderStats.ingest('PROGRESS 3/10') },
    s => { s.config.paths.cacheDir = 'changed' }, s => { s.config.paths.gameDir = 'changed' },
  ]) {
    const s = fixture()
    s.beginPreparation()
    s.setPlayWhenDone(true)
    s.process = { kind: 'shaders', active: false }
    change(s)
    assert.equal(s.finishPreparation(), false)
    assert.equal(s.playWhenDone(), false)
    assert.equal(s.shadersReady(), false)
  }
})

test('shader drawer distinguishes preparation, compatibility translation and finishing', () => {
  const s = fixture()
  s.firstRunPending = false
  const drawer = {}, message = {}, cached = {}, result = {}, summary = {}
  Object.assign(s.elements, {
    'shader-drawer': drawer, 'shader-msg': message, 'shader-c-cached': cached,
    'shader-result': result, 'shader-result-text': summary,
  })
  s.process = { kind: 'shaders', active: true }
  const log = text => {
    assert.ok(s.shaderStats.ingest(text))
    s.updateShaderDrawer()
  }
  log('PROGRESS 2/5')
  assert.equal(drawer.hidden, false)
  assert.equal(message.textContent, 'Preparing shaders')
  assert.doesNotMatch(cached.textContent, /[0-9%]/)
  log('PROGRESS 5/5')
  assert.equal(message.textContent, 'Finishing…')
  log('prepared 5/5 shaders (3 cached, 2 newly translated, 3 pipelines, 0 skipped)')
  assert.equal(cached.textContent, '3')
  s.process.active = false
  s.shaderResult = { interrupted: false }
  s.updateShaderDrawer()
  assert.equal(drawer.hidden, true)
  assert.equal(result.hidden, false)
  assert.match(summary.textContent, /Cached 3 · Newly translated 2/)

  s.process = { kind: 'shaders', active: true }
  s.shaderResult = undefined
  s.shaderStats = new ShaderStats()
  log('programs 2 translated of 5')
  assert.equal(message.textContent, 'Translating shaders in compatibility mode')
  s.process = { kind: 'play', active: true }
  s.updateShaderDrawer()
  assert.equal(drawer.hidden, true)
})

test('footer has no idle status, can cancel with missing data, and estimates remaining time off Play', () => {
  const s = fixture()
  assert.equal(s.statusText(), '')
  assert.equal(s.playHeading()[0], 'Play')
  s.firstRunPending = true
  assert.deepEqual([...s.playHeading()], ['Set up KOELSCH', 'KOELSCH finds most things on its own.'])
  assert.equal(s.statusText(), '')
  s.firstRunPending = false
  s.ready = false
  assert.equal(s.statusText(), 'Finish setup to play')
  s.process = { kind: 'shaders', active: true }
  for (const id of ['topbar-launch', 'launch-more', 'prepare-play', 'shader-progress', 'play-after-label', 'play-after', 'shader-pct', 'shader-counts', 'shader-eta']) {
    s.elements[id] = { classList: { toggle() {} } }
  }
  s.updateActionbar()
  assert.match(s.elements['topbar-launch'].innerHTML, /Cancel/)
  assert.equal(s.elements['topbar-launch'].disabled, false)
  assert.equal(s.elements['play-after'].disabled, true)
  assert.equal(s.elements['shader-eta'].textContent, 'Estimating…')
  assert.equal(s.elements['shader-counts'].textContent, '')
  s.shaderStats.ingest('PROGRESS 2/5')
  s.updateActionbar()
  assert.equal(s.elements['shader-pct'].textContent, '40%')
  assert.equal(s.elements['shader-counts'].textContent, '2 / 5')
  assert.equal(s.elements['shader-eta'].textContent, 'About 15000 left')
  s.ready = true
  s.process = { kind: 'play', active: true }
  assert.equal(s.playHeading()[1], 'Changes here apply the next time you start the game. Press F10 in game to change settings now.')
  assert.equal(s.statusText(), 'Running · 10000')
  s.process = { kind: 'play', active: false, failed: true, crash: {} }
  assert.deepEqual([...s.playHeading()], ['The game closed unexpectedly', ''])
  s.process.crash = null
  assert.equal(s.playHeading()[0], 'Play')
})

test('Prepare drawer and footer include scan progress before shader translation', () => {
  const s = fixture()
  s.prewarmPath = 'game'
  s.process = { kind: 'shaders', active: true }
  for (const id of ['shader-drawer', 'shader-msg', 'shader-pct', 'shader-counts', 'shader-eta', 'shader-track',
    'shader-fill', 'shader-c-translated', 'shader-counter-label']) {
    s.elements[id] = { textContent: '', style: {}, hidden: false, classList: { toggle() {} },
      setAttribute() {}, removeAttribute() {} }
  }
  for (const line of [
    'PREWARM_MODE complete', 'PREWARM_STAGE 1/3 shaders',
    'containers   scanning for shaders (files scanned: 30/120, unique shaders: 12, processed: 12)',
  ]) s.shaderStats.ingest(line)
  s.updateShaderDrawer()
  assert.equal(s.elements['shader-msg'].textContent, 'Scanning game shader archives (~1–2 min on first pass)…')
  assert.equal(s.elements['shader-pct'].textContent, '2%')
  assert.equal(s.elements['shader-counter-label'].textContent, 'Shaders found')
  assert.equal(s.elements['shader-c-translated'].textContent, '12')
  assert.equal(s.elements['shader-counts'].textContent, '30 / 120 files scanned', 'the scan fraction must name files, not shaders')

  s.shaderStats.ingest('PROGRESS 0/100')
  s.updateShaderDrawer()
  assert.equal(s.elements['shader-msg'].textContent, 'Preparing shaders')
  assert.equal(s.elements['shader-pct'].textContent, '7%')
  assert.equal(s.elements['shader-counter-label'].textContent, 'Processed')
  assert.equal(s.elements['shader-c-translated'].textContent, '0 / 100')
  assert.equal(s.elements['shader-counts'].textContent, '0 / 100')
})

test('the first scan snapshot shows found shaders separately from the file count', () => {
  const s = fixture()
  s.process = { kind: 'shaders', active: true }
  for (const id of ['shader-drawer', 'shader-msg', 'shader-pct', 'shader-counts', 'shader-eta', 'shader-track',
    'shader-fill', 'shader-c-translated', 'shader-counter-label']) {
    s.elements[id] = { textContent: '', style: {}, hidden: false, classList: { toggle() {} },
      setAttribute() {}, removeAttribute() {} }
  }
  for (const line of [
    'PREWARM_STAGE 1/3 shaders',
    'containers   scanning for shaders (files scanned: 1/110, unique shaders: 1, processed: 0)',
  ]) s.shaderStats.ingest(line)
  s.updateShaderDrawer()
  assert.equal(s.elements['shader-counter-label'].textContent, 'Shaders found')
  assert.equal(s.elements['shader-c-translated'].textContent, '1')
  assert.equal(s.elements['shader-counts'].textContent, '1 / 110 files scanned')
  s.shaderStats.scanUnique = null
  s.updateShaderDrawer()
  assert.equal(s.elements['shader-c-translated'].textContent, '—')
})

test('footer bar uses the same stage-aware progress and counts as the Logs panel', () => {
  const s = fixture()
  s.prewarmPath = 'game'
  s.process = { kind: 'shaders', active: true }
  for (const id of ['shader-pct', 'shader-counts', 'shader-eta']) s.elements[id] = { textContent: '' }
  for (const line of [
    'PREWARM_MODE complete', 'PREWARM_STAGE 1/3 shaders',
    'PREWARM_STAGE_DONE 1/3 25758 25985 failed=0', 'PREWARM_STAGE 2/3 pipelines',
    'WARM_READY 104321',
    'WARM_PROGRESS 5000/104321 cached=4000 compiled=1000 failed=0 rate=12.5 eta_ms=9000',
  ]) s.shaderStats.ingest(line)
  s.updateShaderDrawer()
  assert.equal(s.elements['shader-pct'].textContent, '35%')
  assert.equal(s.elements['shader-counts'].textContent, '5,000 / 104,321')
  assert.equal(s.elements['shader-eta'].textContent, 'About 9000 left')
})

test('first run keeps a secondary menu and keyboard preparation focuses the checkbox only once', () => {
  for (const moved of [false, true]) {
    const s = fixture()
    const doc = s.document = { body: {} }
    for (const id of ['topbar-launch', 'launch-more', 'prepare-play', 'shader-progress', 'play-after-label', 'play-after']) {
      s.elements[id] = { classList: { toggle(key, on) { this[key] = on } }, focus() { doc.activeElement = this } }
    }
    s.ready = false
    s.updateActionbar()
    assert.equal(s.elements['topbar-launch'].disabled, true)
    assert.equal(s.elements['launch-more'].disabled, false)
    assert.equal(s.elements['launch-more'].classList.primary, false)
    s.ready = true
    s.requestPlayAfterFocus()
    s.starting = true
    s.updateActionbar()
    s.setPlayWhenDone(true)
    s.starting = false
    s.updateActionbar()
    const before = doc.activeElement = moved ? {} : doc.body
    s.process = { active: true, kind: 'shaders' }
    s.updateActionbar()
    assert.equal(doc.activeElement, moved ? before : s.elements['play-after'])
    doc.activeElement = doc.body
    s.updateActionbar()
    assert.equal(doc.activeElement, doc.body)
  }
})

test('busy footer identifies the package and percentage regardless of prior failures', () => {
  const s = fixture()
  s.process = { active: false, failed: true }
  s.runtimeBusy = true
  s.packages = [{ id: 'fsr', title: 'AMD FidelityFX FSR' }]
  s.runtimeProgress = { id: 'fsr', message: 'Downloading', bytes: 6, total: 10 }
  assert.equal(s.statusText(), 'Installing · AMD FidelityFX FSR · 60%')
})

test('inline downloads require a known missing runtime and never offer DLSS on another GPU', () => {
  const s = fixture()
  assert.equal(s.runtimeNote('dlss'), '')
  s.runtimesChecked = true
  s.packages = [{ id: 'xess', status: 'Missing' }]
  s.values.frame_generator = 'dlss'
  assert.equal(s.runtimeNote('dlss'), '')
  s.values.frame_generation = '3x'
  assert.match(s.runtimeNote('dlss'), /data-action="install-dlss-fg"/)
  assert.match(s.runtimeNote('xess'), /data-runtime="xess"/)
  s.packages = ['streamline', 'mfg', 'dlss', 'xess'].map(id => ({ id, status: 'Verified' }))
  assert.equal(s.runtimeNote('dlss'), '')
  assert.equal(s.runtimeNote('xess'), '')
  s.isNvidiaGpu = () => false
  s.packages = [{ id: 'mfg', status: 'Missing' }]
  assert.equal(s.runtimeNote('dlss'), '')
})

test('Play and Settings install only missing components and preserve a custom graphics mix', async () => {
  for (const tab of ['Play', 'Settings']) {
    const s = fixture()
    s.tab = tab
    s.runtimesChecked = true
    s.packages = [{ id: 'dlss', status: 'Verified' }, { id: 'mfg', status: 'Installed' }, { id: 'streamline', status: 'Missing' }]
    s.config.launch.useMfgUnlocker = false
    Object.assign(s.values, {
      frame_generation: '3x', frame_generator: 'dlss', upscaler: 'fsr', upscaler_mode: 'performance', reflex: 'off',
    })
    const before = structuredClone([s.config, s.values])
    const installs = []
    s.installRuntimeIds = async ids => {
      installs.push(...ids)
      for (const pkg of s.packages) if (ids.includes(pkg.id)) pkg.status = 'Verified'
    }
    const note = s.runtimeNote('dlss')
    assert.match(note, /Until they're installed, the game uses FSR/)
    assert.equal(note.match(/data-action="install-dlss-fg"/g)?.length, 1)
    await s.runAction('install-dlss-fg', { dataset: {} })
    assert.deepEqual(installs, ['streamline', 'mfg'])
    assert.deepEqual([s.config, s.values], before)
    assert.deepEqual(s.writes, [])
    assert.equal(s.runtimeNote('dlss'), '')
    await s.runAction('apply-best-preset')
    assert.equal(s.config.launch.useMfgUnlocker, true)
    assert.equal(s.values.frame_generation, '2x')
    assert.equal(s.writes.length, 2)
  }
})

test('N05 presets describe, write and match the effective values with pinned frame generation', () => {
  for (const nvidia of [true, false]) {
    const s = fixture(nvidia)
    s.config.linux = { pins: { frame_generation: 'off' } }
    s.definitions = new Map([['frame_generation', { label: 'Frame generation' }]])
    const feedback = []
    const flush = s.flushSettingWrites
    s.flushSettingWrites = label => { feedback.push(label); flush() }
    s.applyBestPreset()
    s.applyGraphicsPreset('balanced')
    const selected = s.graphicsPresets().find(s.matchesPreset)
    assert.equal(selected.id, 'balanced')
    for (const text of [selected.description, ...feedback]) {
      assert.doesNotMatch(text, /2[×x]/)
      assert.match(text, /Unchanged by preset · Frame generation: Off/)
    }
    assert.equal(feedback.length, 2)
    for (const changes of s.writes.filter(write => typeof write === 'object')) {
      assert.equal('frame_generation' in changes, false)
      assert.equal(changes.upscaler, nvidia ? 'dlss' : 'fsr')
    }
    assert.equal(s.settingValue('frame_generation'), 'off')
    delete s.config.linux.pins.frame_generation
    s.applyBestPreset()
    assert.equal(s.settingValue('frame_generation'), '2x')
    assert.match(feedback.at(-1), /2×/)
  }
})
