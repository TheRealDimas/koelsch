import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { registerHooks } from 'node:module'
import test from 'node:test'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'
import { launcherScript, statements } from './launcher-source.mjs'
import {
  amdFields, dualsenseFields, friendlyDescriptions, intelFields, launchFields, nvidiaFields, pathFields, percentageKeys, percentageSlider,
  segmentedTitleControls, titleRowOverrides, titleSwitchOff,
} from '../src/controls.ts'
import { LAUNCHER_LANGUAGES, setLanguage, t } from '../src/i18n.ts'
import {
  actionContexts, bindingChanged, bindingConflicts, bindingDefaults, defaultKeys, resetBinding,
} from '../src/pages/settings/bindings.ts'

registerHooks({
  resolve(specifier, context, next) {
    return next(specifier.startsWith('.') && !specifier.endsWith('.ts') ? specifier + '.ts' : specifier, context)
  },
})
const { settingsSections, startOnly } = await import('../src/pages/settings/sections.ts')
const { renderChoices } = await import('../src/ui.ts')
const { highlighted, matchesTerms, searchAliases, searchTerms } = await import('../src/pages/settings/search.ts')
const rust = path => readFileSync(new URL(path, import.meta.url), 'utf8')
const bindings = rust('../src-tauri/src/bindings.rs')
const title = rust('../../crates/larp-game/src/settings.rs')
const singles = JSON.parse(bindings.match(/const SINGLE_KEY_ACTIONS:[^=]+= &(\[[^;]+\]);/)[1].replace(/,\s*\]/, ']'))
const regular = [...title.matchAll(/key: "([^"]+)"[\s\S]*?target: ([^,\n]+)[\s\S]*?when: When::(\w+)/g)]
const raw = [...title.matchAll(/untested\("([^"]+)".*When::(\w+)/g)]
const definitions = [
  ...regular.map(([, key]) => ({ key, advanced: false })),
  ...raw.map(([, key]) => ({ key, advanced: true })),
]

test('each editable launcher, title, path and binding setting has exactly one section', () => {
  const sections = settingsSections(definitions)
  assert.equal(sections.length, 13)
  assert.equal(raw.length, 81)
  assert.deepEqual(sections.find(s => s.id === 'experimental').keys, raw.map(m => m[1]))
  const actions = [...bindings.match(/const ACTION_KEYS:[^=]+= &(\[[^;]+\]);/)[1].matchAll(/"(\w+)"/g)].map(m => m[1])
  const expected = [
    ...[...launchFields, ...pathFields, ...definitions].map(f => f.key),
    ...actions, ...Object.keys(bindingDefaults),
    'theme', 'palette', 'language', 'uiScale', 'version', 'importSaves', 'driverProfile',
    'rememberWindowState', 'desktopShortcut',
  ]
  const keys = sections.flatMap(s => s.keys)
  assert.equal(keys.length, new Set(keys).size)
  assert.deepEqual(keys.sort(), expected.sort())
  assert.deepEqual(Object.keys(actionContexts).sort(), actions.sort())
  assert.deepEqual([...startOnly].sort(), [
    ...regular.filter(m => m[3] === 'Start').map(m => m[1]),
    ...raw.filter(m => m[2] === 'Start').map(m => m[1]), 'prompts',
  ].sort())
})

test('Game pairs the experimental rain toggle with its live F10 override', () => {
  const game = settingsSections(definitions).find(s => s.id === 'game')
  const toggle = launchFields.find(f => f.key === 'rainFix')
  assert.equal(toggle.label, 'Rain Fix (Experimental)')
  assert.equal(toggle.control, 'toggle')
  assert.ok(game.keys.includes('rainFix'))
  assert.ok(game.keys.includes('rain_fix'))
  assert.equal(regular.find(m => m[1] === 'rain_fix')[3], 'Now')
})

test('NVIDIA RTX lists all 15 feature switches with their explanations', () => {
  const nvidia = settingsSections(definitions).find(s => s.id === 'nvidia')
  assert.equal(nvidia.label, 'NVIDIA RTX')
  assert.deepEqual(nvidia.keys, nvidiaFields)
  const expected = [
    ['nvidiaNtc', 'RTX Neural Texture Compression (NTC)', 'Compresses textures with AI to cut VRAM usage and prevent pop-in.'],
    ['neural_rendering', 'Pre-Upscale DLSS 5 Neural Rendering', 'Runs neural rendering at internal resolution before upscaling for higher FPS.'],
    ['nvidiaRtxIo', 'NVIDIA RTX IO (GPU Decompression)', 'Decompresses game assets directly on the GPU to eliminate traversal stutters.'],
    ['nvidiaRebarHeapTuning', 'ReBAR Heap Tuning', 'Maps unified memory straight into dedicated VRAM via Resizable BAR.'],
    ['nvidiaWorkGraphs', 'GPU Work Graphs & NVAPI Multi-Draw Indirect', 'Lets the GPU schedule draw calls itself, replacing slow software indirect guards.'],
    ['nvidiaMegaGeometry', 'RTX Mega Geometry', 'Updates complex ray-tracing meshes incrementally instead of rebuilding them every frame.'],
    ['nvidiaOmmDmm', 'Opacity Micromaps (OMM) & Displaced Micro-Meshes (DMM)', 'Speeds up ray-traced foliage, fences, and fine geometry.'],
    ['nvidiaSer', 'Shader Execution Reordering (SER)', 'Regroups divergent ray-tracing and RDNA2-translated shader threads for smoother frame times.'],
    ['nvidiaDirectQueuePso', 'NVAPI Direct Queue & PSO Cache Overrides', 'Applies padded copy/direct queue transfers while keeping cached shader and PSO blobs reusable.'],
    ['nvidiaDrsAutoTuning', 'NVAPI Driver Settings (DRS) Auto-Tuning', 'Automatically configures optimal shader cache and low-latency driver profiles on launch.'],
    ['nvidiaFastClearDepthBounds', 'NVAPI Fast-Clear & Depth Bounds Extensions', 'Skips shading pixels outside light volumes for faster night and neon scenes.'],
    ['nvidiaAsyncPriority', 'NVAPI Async Compute & Copy Queue Priority', 'Prevents background compute tasks from stalling frame presentation or causing cloth flicker.'],
    ['nvidiaVirtualMemoryAliasing', 'NVAPI Virtual Memory & Tiled Resource Aliasing', 'Shares VRAM pages across textures and buffers to prevent crashes on 8 GB GPUs.'],
    ['nvidiaVrsTier2', 'NVAPI Variable Rate Shading (VRS) Tier 2', 'Lowers shading detail in motion blur and screen edges to boost FPS.'],
    ['nvidiaAftermathDiagnostics', 'Nsight Aftermath Crash Diagnostics', 'Saves lightweight .nv-gpudmp files when a GPU hang occurs to pinpoint faulty shaders.'],
    ['nvidiaDeepDvc', 'NVIDIA DeepDVC Clarity & Vibrance', 'Boosts contrast and color vibrance in the final picture for a sharper, more vivid image.'],
  ]
  assert.deepEqual(nvidia.keys, [
    'nvidiaNtc', 'neural_rendering', 'neural_rendering_scale',
    ...expected.filter(([key]) => key !== 'nvidiaNtc' && key !== 'neural_rendering').map(([key]) => key),
    'nvidiaDeepDvcIntensity',
  ])
  for (const [key, label, description] of expected) {
    if (key === 'neural_rendering') {
      assert.equal(titleRowOverrides.neural_rendering.label, label)
      assert.equal(titleRowOverrides.neural_rendering.description, description)
      assert.equal(titleSwitchOff.neural_rendering, 'off')
      assert.ok(definitions.some(def => def.key === key))
      continue
    }
    const field = launchFields.find(f => f.key === key)
    assert.equal(field.control, 'toggle', key)
    assert.equal(field.tab, 'nvidia', key)
    assert.equal(field.label, label, key)
    assert.equal(field.description, description, key)
  }
  const intensity = launchFields.find(f => f.key === 'nvidiaDeepDvcIntensity')
  assert.equal(intensity.control, 'slider')
  assert.equal(intensity.tab, 'nvidia')
  assert.equal(intensity.label, 'DeepDVC Intensity')
  assert.equal(intensity.description, 'Sets how strongly DeepDVC boosts contrast and vibrance.')
  assert.equal(intensity.min, 0)
  assert.equal(intensity.max, 100)
  assert.equal(intensity.unit, '%')
})

test('AMD Radeon lists all six feature switches with their plain-English explanations', () => {
  const amd = settingsSections(definitions).find(s => s.id === 'amd')
  assert.equal(amd.label, 'AMD Radeon')
  assert.deepEqual(amd.keys, amdFields)
  const expected = [
    ['amdFsrFrameGen', 'AMD FSR Upscaling & Frame Generation', 'Boosts FPS using FidelityFX temporal/ML upscaling and generated intermediate frames.'],
    ['amdAntiLag2', 'AMD Anti-Lag 2', 'Reduces controller and mouse input delay, especially when Frame Generation is active.'],
    ['amdRayDenoiserVrs', 'AMD FidelityFX VRS Tier 2', 'Enables Tier 2 variable-rate shading on Radeon GPUs when supported.'],
    ['amdAgsWave64', 'AGS Native RDNA Wave64 Pass-Through', 'Verifies the AGS runtime and native 64-lane wave support on Radeon GPUs.'],
    ['amdAgsDepthBoundsSam', 'AGS Depth Bounds & Smart Access Memory (SAM)', 'Skips out-of-bounds light pixels and maps unified console memory straight to Radeon VRAM.'],
    ['amdRgdCrashDiagnostics', 'Radeon GPU Detective (RGD) Crash Diagnostics', 'Captures detailed RDNA execution markers when a GPU hang occurs to pinpoint faulty shaders.'],
  ]
  assert.deepEqual(amd.keys, expected.map(([key]) => key))
  for (const [key, label, description] of expected) {
    const field = launchFields.find(f => f.key === key)
    assert.equal(field.control, 'toggle', key)
    assert.equal(field.tab, 'amd', key)
    assert.equal(field.label, label, key)
    assert.equal(field.description, description, key)
  }
})

test('Intel Arc lists all 7 feature switches with their explanations', () => {
  const intel = settingsSections(definitions).find(s => s.id === 'intel')
  assert.equal(intel.label, 'Intel Arc')
  assert.deepEqual(intel.keys, intelFields)
  const expected = [
    ['intelXessAiUpscaling', 'Intel XeSS AI Upscaling (XMX)', 'Uses Arc XMX matrix cores to reconstruct sharp high-resolution frames from lower internal resolutions.'],
    ['intelXessMultiFrameGeneration', 'Intel XeSS Multi-Frame Generation (2×–4×)', 'Generates up to 3 extra frames per rendered frame on Arc GPUs for smoother motion.'],
    ['intelXeLowLatency', 'Intel Xe Low Latency (XeLL)', 'Synchronizes CPU input polling with GPU rendering to cut controller and mouse lag.'],
    ['intelIgclRebarOptimization', 'IGCL Driver & ReBAR Heap Optimization', 'Maps unified console memory straight into Arc VRAM via Resizable BAR and warns if ReBAR is off.'],
    ['intelXeWaveSimdScheduling', 'Xe-Core Wave & SIMD Shader Scheduling', 'Tunes translated Xbox shaders for Intel Xe SIMD lanes to prevent register spills and stutters.'],
    ['intelVrsTier2ExecuteIndirect', 'Arc Hardware VRS Tier 2 & ExecuteIndirect', 'Uses hardware variable-rate shading and GPU indirect draw dispatch to boost FPS in dense scenes.'],
    ['intelDstorageXeDecompression', 'DirectStorage GPU Decompression (Xe Compute)', 'Decompresses game assets on Arc compute units to eliminate fast-driving texture pop-in.'],
  ]
  assert.deepEqual(intel.keys, expected.map(([key]) => key))
  for (const [key, label, description] of expected) {
    const field = launchFields.find(f => f.key === key)
    assert.equal(field.control, 'toggle', key)
    assert.equal(field.tab, 'intel', key)
    assert.equal(field.label, label, key)
    assert.equal(field.description, description, key)
  }
})

test('Intel launch toggles save their boolean state and flash label', () => {
  const names = ['handleLaunchInput', 'setLaunchOptionValue']
  const functions = statements.filter(node => ts.isFunctionDeclaration(node) && names.includes(node.name?.text))
  const config = { launch: {} }
  const saved = []
  class FakeInput {}
  const state = {
    config, launchFields, HTMLInputElement: FakeInput,
    t: text => text, refreshSettingsViewPreservingFocus() {},
    saveConfig: async label => { saved.push(label) },
  }
  runInNewContext(launcherScript(functions.map(node => node.getText()).join('\n')), state)
  const toggle = key => Object.assign(new FakeInput(), { type: 'checkbox', reportValidity: () => true, key })
  for (const field of launchFields.filter(f => f.control === 'toggle' && f.tab === 'intel')) {
    config.launch[field.key] = false
    const on = toggle(field.key)
    on.checked = true
    state.handleLaunchInput(on, field.key)
    assert.equal(config.launch[field.key], true, field.key)
    assert.equal(saved.at(-1), field.label + ': On', field.key)
    const off = toggle(field.key)
    off.checked = false
    state.handleLaunchInput(off, field.key)
    assert.equal(config.launch[field.key], false, field.key)
    assert.equal(saved.at(-1), field.label + ': Off', field.key)
  }
  assert.equal(saved.length, 14)
})

test('AMD launch toggles save their boolean state and flash label', () => {
  const names = ['handleLaunchInput', 'setLaunchOptionValue']
  const functions = statements.filter(node => ts.isFunctionDeclaration(node) && names.includes(node.name?.text))
  const config = { launch: {} }
  const saved = []
  class FakeInput {}
  const state = {
    config, launchFields, HTMLInputElement: FakeInput,
    t: text => text, refreshSettingsViewPreservingFocus() {},
    saveConfig: async label => { saved.push(label) },
  }
  runInNewContext(launcherScript(functions.map(node => node.getText()).join('\n')), state)
  const toggle = key => Object.assign(new FakeInput(), { type: 'checkbox', reportValidity: () => true, key })
  for (const field of launchFields.filter(f => f.control === 'toggle' && f.tab === 'amd')) {
    config.launch[field.key] = false
    const on = toggle(field.key)
    on.checked = true
    state.handleLaunchInput(on, field.key)
    assert.equal(config.launch[field.key], true, field.key)
    assert.equal(saved.at(-1), field.label + ': On', field.key)
    const off = toggle(field.key)
    off.checked = false
    state.handleLaunchInput(off, field.key)
    assert.equal(config.launch[field.key], false, field.key)
    assert.equal(saved.at(-1), field.label + ': Off', field.key)
  }
  assert.equal(saved.length, 12)
})

test('NVIDIA launch toggles save their boolean state and flash label', () => {
  const names = ['handleLaunchInput', 'setLaunchOptionValue']
  const functions = statements.filter(node => ts.isFunctionDeclaration(node) && names.includes(node.name?.text))
  const config = { launch: {} }
  const saved = []
  class FakeInput {}
  const state = {
    config, launchFields, HTMLInputElement: FakeInput,
    t: text => text, refreshSettingsViewPreservingFocus() {},
    saveConfig: async label => { saved.push(label) },
  }
  runInNewContext(launcherScript(functions.map(node => node.getText()).join('\n')), state)
  const toggle = key => Object.assign(new FakeInput(), { type: 'checkbox', reportValidity: () => true, key })
  for (const field of launchFields.filter(f => f.control === 'toggle' && f.tab === 'nvidia')) {
    config.launch[field.key] = false
    const on = toggle(field.key)
    on.checked = true
    state.handleLaunchInput(on, field.key)
    assert.equal(config.launch[field.key], true, field.key)
    assert.equal(saved.at(-1), field.label + ': On', field.key)
    const off = toggle(field.key)
    off.checked = false
    state.handleLaunchInput(off, field.key)
    assert.equal(config.launch[field.key], false, field.key)
    assert.equal(saved.at(-1), field.label + ': Off', field.key)
  }
  assert.equal(saved.length, 30)
})

const stickKeys = ['left_stick_sensitivity', 'left_stick_curve', 'right_stick_sensitivity', 'right_stick_curve']

test('Controller lists each live stick setting exactly once after DualSense', () => {
  const sections = settingsSections(definitions)
  assert.deepEqual(sections.find(s => s.id === 'controller').keys, [...dualsenseFields, ...stickKeys])
  for (const key of stickKeys) {
    assert.equal(sections.flatMap(s => s.keys).filter(k => k === key).length, 1, key)
    assert.equal(regular.find(m => m[1] === key)[3], 'Now', key)
  }
})

test('both curve controls select Linear for missing and explicit linear values', () => {
  for (const key of ['left_stick_curve', 'right_stick_curve']) {
    const options = segmentedTitleControls[key]
    assert.deepEqual(options.map(o => [o.value, o.label]), [['default', 'Linear'], ['quadratic', 'Quadratic']])
    for (const value of ['default', 'linear', 'quadratic']) {
      const html = renderChoices('setting', key, key, value, options)
      const selected = [...html.matchAll(/aria-checked="true"[^>]*>([^<]+)<\/button>/g)]
      assert.deepEqual(selected.map(m => m[1]), [value === 'quadratic' ? 'Quadratic' : 'Linear'], key + ' ' + value)
    }
  }
})

test('percentage sliders round-trip all runtime choices, including irregular steps and 100% defaults', () => {
  assert.deepEqual([...percentageKeys].sort(), [
    'crowd_density', 'draw_scale', 'left_stick_sensitivity', 'panel_scale', 'right_stick_sensitivity', 'traffic_density',
  ])
  for (const key of percentageKeys) {
    const name = title.split('key: "' + key + '"')[1].match(/choices: (\w+)/)[1]
    const choices = [...title.split('const ' + name + ':')[1].split('];')[0].matchAll(/c\("(\d+%)"/g)].map(m => m[1])
    if (key.endsWith('_stick_sensitivity')) {
      assert.deepEqual(choices, [
        '25%', '50%', '60%', '70%', '80%', '90%', '100%', '110%', '120%', '130%', '140%', '150%', '175%', '200%',
      ], key)
    }
    assert.ok(choices.length >= 5)
    for (const [index, value] of choices.entries()) {
      const slider = percentageSlider(choices, value)
      assert.equal(slider.index, index)
      assert.equal(slider.text, value)
      assert.equal(slider.isDefault, false)
      assert.equal(slider.max, choices.length - 1)
    }
    const auto = percentageSlider(choices, 'default')
    assert.equal(auto.text, '100%')
    assert.equal(auto.isDefault, true)
    assert.equal(auto.index, choices.indexOf('100%'))
  }
})

test('all 13 catalogs and English fallback cover the eight stick messages', async () => {
  globalThis.document = { documentElement: {} }
  const messages = new Set(stickKeys.flatMap(key => [
    regular.find(m => m[1] === key)[0].match(/label: "([^"]+)"/)[1],
    friendlyDescriptions[key],
    ...(segmentedTitleControls[key] ?? []).map(o => o.label),
  ]))
  assert.equal(messages.size, 8)
  const locales = LAUNCHER_LANGUAGES.map(([code]) => code).filter(code => code !== 'auto' && code !== 'en')
  assert.equal(new Set(locales).size, 13)
  try {
    for (const code of locales) {
      const catalog = (await import('../src/locales/' + code + '.ts')).default
      await setLanguage(code, null)
      for (const message of messages) {
        assert.ok(catalog[message]?.trim(), code + ' missing ' + message)
        assert.equal(t(message), catalog[message], code + ' ' + message)
      }
    }
  } finally {
    await setLanguage('en', null)
  }
  for (const message of messages) assert.equal(t(message), message)
})

test('search combines translated and source hints, keys, raw settings, and safely highlighted punctuation', async () => {
  globalThis.document = { documentElement: {} }
  await setLanguage('de', null)
  const translated = t('Console Profile')
  assert.notEqual(translated, 'Console Profile')
  assert.ok(matchesTerms(searchAliases('console'), searchTerms(translated + ' Series S')))
  const rawSetting = { key: 'bvh_quality', label: 'Ray-tracing structure quality', description: 'Ray detail', choices: ['high'] }
  assert.ok(matchesTerms(searchAliases(rawSetting.key, rawSetting), searchTerms('BVH_ detail high')))
  assert.ok(!matchesTerms(searchAliases('Horn'), searchTerms('headlights')))
  assert.equal(highlighted('A+B <b> a+b', searchTerms('a+b')), '<mark>A+B</mark> &lt;b&gt; <mark>a+b</mark>')
  assert.equal(highlighted('<script>', searchTerms('<')), '<mark>&lt;</mark>script&gt;')
  await setLanguage('en', null)
})

test('both DLSS 5 spellings find neural rendering and its resolution in every language', async () => {
  globalThis.document = { documentElement: {} }
  const scale = { label: 'Neural Rendering resolution' }
  try {
    for (const [language] of LAUNCHER_LANGUAGES) {
      if (language === 'auto') continue
      await setLanguage(language, null)
      for (const query of ['DLSS5', 'dlss5', 'DLSS 5']) {
        for (const key of ['neural_rendering', 'neural_rendering_scale']) {
          assert.ok(matchesTerms(searchAliases(key), searchTerms(query)), [language, key, query].join(' '))
        }
      }
      const aliases = searchAliases('neural_rendering_scale', scale)
      assert.ok(matchesTerms(aliases, searchTerms('DLSS5 resolution')))
      assert.ok(matchesTerms(aliases, searchTerms('DLSS 5 ' + t(scale.label))))
      assert.ok(!matchesTerms(searchAliases('frame_generation'), searchTerms('DLSS5')))
    }
  } finally {
    await setLanguage('en', null)
  }
})

test('binding row defaults exactly match Rust, with the non-editable enabled flag left untouched', () => {
  const defaults = bindings.split('impl Default for Bindings')[1].split('fn default_path')[0]
  const expected = Object.fromEntries([...defaults.matchAll(/\("(\w+)", &(\[[^\]]*\])\[\.\.\]\)/g)].map(m => [m[1], JSON.parse(m[2])]))
  assert.deepEqual(defaultKeys, expected)
  const props = Object.fromEntries([...defaults.matchAll(/^\s+(\w+): ("[^"]+"|true|false|[\d.]+)(?:\.to_owned\(\))?,/gm)]
    .map(m => [m[1].replace(/_(.)/g, (_, c) => c.toUpperCase()), JSON.parse(m[2])]))
  assert.deepEqual({ enabled: true, ...bindingDefaults }, props)
  const b = { enabled: false, ...bindingDefaults, keys: structuredClone(defaultKeys) }
  b.keys.A.reverse()
  b.invertY = true
  for (const key of ['A', 'invertY']) {
    assert.equal(bindingChanged(b, key), true)
    resetBinding(b, key)
    assert.equal(bindingChanged(b, key), false)
  }
  assert.equal(b.enabled, false)
  assert.notEqual(b.keys.A, defaultKeys.A)
})

test('#1564 Space and Shift stay available for on-foot prompts, with clashes on the same action context only', () => {
  assert.equal(bindingConflicts(defaultKeys, singles).size, 0)
  const conflicts = bindingConflicts({ ...defaultKeys, B: ['R', '0x20'], Sprint: ['RShift'] }, singles)
  assert.deepEqual(conflicts.get('X'), [{ index: 0, others: ['B'] }])
  // B also cancels in the vehicle context. It collides with both actions,
  // while Jump and Handbrake never collide with each other.
  assert.deepEqual(conflicts.get('B'), [{ index: 1, others: ['X', 'Handbrake'] }])
  assert.deepEqual(conflicts.get('Handbrake'), [{ index: 0, others: ['B'] }])
  assert.deepEqual(conflicts.get('A'), [{ index: 0, others: ['Sprint'] }])
  assert.ok(!conflicts.has('AircraftPitchForward'))
  assert.equal(bindingConflicts({ A: ['LShift'], Sprint: ['0xA1'] }, singles).size, 0)
})

test('#278 Horn, driving, aircraft, crouch and dive respect seat-specific overrides and single-key slots', () => {
  const keys = { Horn: ['LCtrl'], LS: ['Ctrl'], Dive: ['Ctrl'], AircraftPitchBack: ['Ctrl'], Handbrake: ['Space'] }
  assert.equal(bindingConflicts(keys, singles).size, 0)
  const conflicts = bindingConflicts({ ...keys, Horn: ['Space', 'H'], Headlights: ['H'], AircraftGear: ['0xA2'] }, singles)
  assert.deepEqual(conflicts.get('Horn'), [{ index: 0, others: ['Handbrake'] }])
  assert.ok(!conflicts.has('Headlights'))
  assert.deepEqual(conflicts.get('AircraftGear'), [{ index: 0, others: ['AircraftPitchBack'] }])
  assert.deepEqual(bindingConflicts({ Horn: ['0x48'], Headlights: ['H'] }, singles).get('Horn'), [{ index: 0, others: ['Headlights'] }])
})

test('Clear removes one colliding slot and saves once, preserving unrelated keys and actions', () => {
  const handlers = statements.filter(n => ts.isFunctionDeclaration(n) && ['handleBindingClick', 'commitCapturedKey'].includes(n.name?.text))
  const saves = []
  const state = {
    boot: { singleKeyActions: singles }, bindingsState: { keys: { B: ['R', 'Space', 'Backspace'], X: ['Space'], Horn: ['H'] } },
    drawSettingsTabContent() {}, el() {}, t: String, persistBindings(label) { saves.push(label) },
  }
  runInNewContext(launcherScript(handlers.map(h => h.getText()).join('\n')), state)
  assert.equal(state.handleBindingClick({ dataset: { kbRemove: 'B', kbIndex: '1' } }), true)
  assert.deepEqual(structuredClone(state.bindingsState.keys), { B: ['R', 'Backspace'], X: ['Space'], Horn: ['H'] })
  state.capturingBind = { action: 'Horn', index: null }
  state.commitCapturedKey('N')
  assert.deepEqual(state.bindingsState.keys.Horn, ['H'])
  assert.deepEqual(saves, ['Keybind removed'])
})

function resetFixture() {
  const names = ['changedSettings', 'resetActiveSettingsTab', 'isFieldModified', 'isTitleModified', 'isLaunchModified', 'settingValue']
  const handlers = statements.filter(node => ts.isFunctionDeclaration(node) && names.includes(node.name?.text))
  const calls = []
  const state = {
    tab: 'Settings', settingsTab: 'graphics', search: '', changedOnly: false, t, settingsSections,
    definitions: new Map(definitions.map(d => [d.key, { ...d, launchOnly: d.key === 'resolution' }])),
    config: { launch: { console: 'series-x', resolution: 'default' }, language: 'auto', paths: { gameDir: 'game', bindings: 'custom.ini' } },
    boot: { defaultLaunch: { console: 'series-s', resolution: 'default' } },
    values: { frame_rate: '30', draw_scale: '85%', bvh_quality: 'high' }, pendingSettingWrites: { frame_rate: '60' },
    bindingChanged, bindingsState: { ...bindingDefaults, invertY: true, keys: defaultKeys },
    hasCustomTokenOverrides: () => false, detectActivePreset: () => 'ember', readUiScale: () => 'auto',
    confirmSection: async () => false, saveConfig: () => calls.push('config'),
    activeConsoleProfile: () => 'series-s', consoleProfileEdit: () => ({ launch: { console: 'series-s' }, settings: {} }),
    clearTrimUndo: () => {},
    flushSettingWrites: () => calls.push({ ...state.pendingSettingWrites }), drawSettingsTabContent() {},
  }
  runInNewContext(launcherScript(handlers.map(node => node.getText().replace(/^export /, '')).join('\n')), state)
  return { state, calls, changed: () => [...state.changedSettings(settingsSections(definitions))].sort() }
}

test('Changed combines live edits, optional paths, bindings and raw settings without counting install paths', () => {
  const { state, changed } = resetFixture()
  assert.deepEqual(changed(), ['bindings', 'bvh_quality', 'console', 'draw_scale', 'frame_rate', 'invertY'])
  state.pendingSettingWrites.frame_rate = 'default'
  state.config.paths.bindings = ''
  state.bindingsState.invertY = false
  state.config.language = 'de'
  state.readUiScale = () => '1.3'
  state.hasCustomTokenOverrides = () => true
  assert.deepEqual(changed(), ['bvh_quality', 'console', 'draw_scale', 'language', 'theme', 'uiScale'])
  state.config.rememberWindowState = false
  assert.deepEqual(changed(), ['bvh_quality', 'console', 'draw_scale', 'language', 'rememberWindowState', 'theme', 'uiScale'])
})

test('section reset requires confirmation, cannot run through filters and only resets that section', async () => {
  const { state, calls, changed } = resetFixture()
  await state.resetActiveSettingsTab({})
  state.confirmSection = async () => true
  state.changedOnly = true
  await state.resetActiveSettingsTab({})
  state.changedOnly = false
  state.search = 'frame'
  await state.resetActiveSettingsTab({})
  assert.deepEqual(calls, [])
  state.search = ''
  await state.resetActiveSettingsTab({})
  assert.deepEqual(calls, [{ frame_rate: 'default' }, 'config'])
  assert.deepEqual(changed(), ['bindings', 'bvh_quality', 'draw_scale', 'invertY'])
  assert.equal(state.config.launch.console, 'series-s')
})
