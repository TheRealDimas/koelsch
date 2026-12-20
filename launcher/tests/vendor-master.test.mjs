import assert from 'node:assert/strict'
import test from 'node:test'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'
import { launchFields } from '../src/controls.ts'
import { vendor } from '../src/runtimePlan.ts'
import { launcherScript, statements } from './launcher-source.mjs'

const presetNames = ['presetUndo', 'applyWithUndo', 'applyPreset', 'presetHistory', 'undoGraphicsPreset', 'presetOverrides']
const presetParts = statements.filter(node =>
  (ts.isFunctionDeclaration(node) && presetNames.includes(node.name?.text)) ||
  (ts.isVariableStatement(node) && node.declarationList.declarations[0].name.getText() === 'historyEntry'))
assert.equal(presetParts.length, presetNames.length + 1)

// Load the master-switch module's declarations with the real preset undo stack.
const ownParts = statements.filter(node => node.getSourceFile().fileName === 'vendor-master.ts' &&
  (ts.isFunctionDeclaration(node) || ts.isVariableStatement(node)))
assert.ok(ownParts.length > 8)
const script = launcherScript([...presetParts, ...ownParts].map(node => node.getText()).join('\n'))

const nvidia = { vendorId: 0x10de, gpu: 'NVIDIA GeForce RTX 4070' }
const amd = { vendorId: 0x1002, gpu: 'AMD Radeon RX 7800 XT' }
const intel = { vendorId: 0x8086, deviceId: 0xE20B, gpu: 'Intel(R) Arc(TM) B580 Graphics' }
const allVerified = {
  nvidia: ['ntc', 'rtxio', 'aftermath', 'streamline', 'nvapi', 'agility'],
  amd: ['amd-fidelityfx', 'amd-antilag2', 'amd-ags-rgd'],
  intel: ['xess', 'intel-igcl', 'rtxio'],
}

function fixture(hardware, launch = {}, verified = []) {
  const writes = []
  const s = {
    launchFields,
    vendor,
    hardware,
    hardwarePending: false,
    settingsLoaded: true,
    editingProfile: false,
    runtimesChecked: true,
    packages: verified.map(id => ({ id, status: 'Verified' })),
    config: { activeProfile: 'Test', linux: undefined, paths: { dataDir: 'data' }, launch: { ...launch } },
    values: {},
    pendingSettingWrites: {},
    writes,
    saveConfig: async () => { writes.push('config') },
    applyPresetSettings: async () => {},
    graphicsPresets: () => [],
    matchesPreset: () => false,
    refreshSettingsViewPreservingFocus() {},
    forkDefaultProfile() {},
    esc: value => String(value ?? '').replace(/[&<>"']/g, ch => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[ch]),
    t: (key, ...args) => key.replace(/\{(\d+)\}/g, (_, index) => String(args[index])),
  }
  runInNewContext(script, s)
  return s
}

test('vendor master cards render symmetrical switches and live On, Mixed / Custom and Off states', () => {
  const cases = [
    ['nvidia', nvidia, 15, 'Enable All NVIDIA RTX Optimizations',
      'Turns on every supported NVIDIA RTX performance, memory, and latency optimization for your GPU in one click.'],
    ['amd', amd, 6, 'Enable All AMD Radeon Optimizations',
      'Turns on every supported AMD FidelityFX, Anti-Lag 2, and RDNA hardware optimization for your GPU in one click.'],
    ['intel', intel, 7, 'Enable All Intel Arc Optimizations',
      'Turns on every supported Intel XeSS, Xe Low Latency, and Xe-Core optimization for your GPU in one click.'],
  ]
  for (const [tab, hardware, count, label, description] of cases) {
    const s = fixture(hardware, {}, allVerified[tab])
    const features = s.vendorFeatures(tab)
    assert.equal(features.length, count, tab)
    assert.equal(features.some(feature => feature.key === 'neural_rendering' || feature.key === 'neural_rendering_scale' ||
      feature.key === 'nvidiaDeepDvcIntensity'), false, tab)

    let html = s.renderVendorMasterCard(tab)
    assert.ok(html.includes(label), tab)
    assert.ok(html.includes(description), tab)
    assert.match(html, new RegExp(`data-vendor-master-card="${tab}" data-vendor-state="off"`), tab)
    assert.ok(html.includes(`>Off<`), tab)
    assert.ok(html.includes(`Enabled 0 of ${count} features`), tab)
    assert.match(html, /data-action="notice-open-runtimes"[^>]*>System → Runtimes<\/button>/, tab)
    const offInput = html.match(/<input [^>]*data-vendor-master="[^"]+"[^>]*>/)?.[0] ?? ''
    assert.ok(offInput.includes('aria-checked="false"') && !offInput.includes(' checked'), tab)

    for (const feature of features) s.config.launch[feature.key] = true
    html = s.renderVendorMasterCard(tab)
    assert.match(html, new RegExp(`data-vendor-master-card="${tab}" data-vendor-state="on"`), tab)
    assert.ok(html.includes(`>On<`), tab)
    assert.ok(html.includes(`Enabled ${count} of ${count} features`), tab)
    const onInput = html.match(/<input [^>]*data-vendor-master="[^"]+"[^>]*>/)?.[0] ?? ''
    assert.ok(onInput.includes('aria-checked="true"') && onInput.includes(' checked'), tab)

    s.config.launch[features[0].key] = false
    html = s.renderVendorMasterCard(tab)
    assert.match(html, new RegExp(`data-vendor-master-card="${tab}" data-vendor-state="mixed"`), tab)
    assert.ok(html.includes(`>Mixed / Custom<`), tab)
    assert.ok(html.includes(`Enabled ${count - 1} of ${count} features`), tab)
    const mixedInput = html.match(/<input [^>]*data-vendor-master="[^"]+"[^>]*>/)?.[0] ?? ''
    assert.ok(mixedInput.includes('aria-checked="mixed"') && !mixedInput.includes(' checked'), tab)
  }
})

test('master On enables verified features and skips toggles with missing optional runtimes', () => {
  // NVIDIA: NTC and RTX IO are missing; DeepDVC is verified and NVAPI features pass through Agility.
  let s = fixture(nvidia, {}, ['aftermath', 'streamline', 'agility'])
  s.setVendorMaster('nvidia', true)
  for (const feature of s.vendorFeatures('nvidia')) {
    const expected = feature.key !== 'nvidiaNtc' && feature.key !== 'nvidiaRtxIo'
    assert.equal(s.config.launch[feature.key], expected, feature.key)
  }
  let html = s.renderVendorMasterCard('nvidia')
  assert.match(html, /data-vendor-state="on"/)
  assert.ok(html.includes('Enabled 13 of 15 features — install missing optional runtimes to unlock the rest'))

  // AMD: Anti-Lag 2 is missing; FidelityFX and AGS features turn on.
  s = fixture(amd, {}, ['amd-fidelityfx', 'amd-ags-rgd'])
  s.setVendorMaster('amd', true)
  for (const feature of s.vendorFeatures('amd')) {
    assert.equal(s.config.launch[feature.key], feature.key !== 'amdAntiLag2', feature.key)
  }
  html = s.renderVendorMasterCard('amd')
  assert.match(html, /data-vendor-state="on"/)
  assert.ok(html.includes('Enabled 5 of 6 features — install missing optional runtimes to unlock the rest'))

  // Intel: XeSS 3 is missing; IGCL, Xe-Core wave and DirectStorage features turn on.
  s = fixture(intel, {}, ['intel-igcl', 'rtxio'])
  s.setVendorMaster('intel', true)
  for (const feature of s.vendorFeatures('intel')) {
    const skipped = ['intelXessAiUpscaling', 'intelXessMultiFrameGeneration', 'intelXeLowLatency'].includes(feature.key)
    assert.equal(s.config.launch[feature.key], !skipped, feature.key)
  }
  html = s.renderVendorMasterCard('intel')
  assert.match(html, /data-vendor-state="on"/)
  assert.ok(html.includes('Enabled 4 of 7 features — install missing optional runtimes to unlock the rest'))
})

test('master Off clears every vendor toggle and wrong-vendor hardware blocks the switch', () => {
  const launch = {}
  for (const field of launchFields.filter(field => field.tab === 'nvidia' && field.control === 'toggle')) launch[field.key] = true
  const s = fixture(nvidia, { ...launch, console: 'series-x' }, allVerified.nvidia)
  s.setVendorMaster('nvidia', false)
  for (const field of launchFields.filter(field => field.tab === 'nvidia' && field.control === 'toggle')) {
    assert.equal(s.config.launch[field.key], false, field.key)
  }
  assert.equal(s.config.launch.console, 'series-x')

  for (const [tab, hardware, hint] of [
    ['nvidia', amd, 'Requires an NVIDIA RTX GPU.'],
    ['amd', nvidia, 'Requires an AMD Radeon RDNA 2+ GPU.'],
    ['intel', amd, 'Requires an Intel Arc GPU.'],
  ]) {
    const blocked = fixture(hardware, {}, allVerified[tab])
    assert.equal(blocked.vendorBlocked(tab), true, tab)
    const before = structuredClone(blocked.config.launch)
    blocked.setVendorMaster(tab, true)
    assert.deepEqual(blocked.config.launch, before, tab)
    const card = blocked.renderVendorMasterCard(tab)
    assert.ok(card.includes(hint), tab)
    assert.match(card, /<input [^>]*data-vendor-master="[^"]+"[^>]* disabled>/, tab)
  }
})

test('master toggles register one atomic undo that restores every vendor toggle exactly', () => {
  const initial = {
    nvidiaNtc: true, nvidiaRtxIo: false, nvidiaRebarHeapTuning: true,
    nvidiaWorkGraphs: false, nvidiaMegaGeometry: true, nvidiaOmmDmm: false,
    nvidiaSer: false, nvidiaDirectQueuePso: true, nvidiaDrsAutoTuning: false,
    nvidiaFastClearDepthBounds: true, nvidiaAsyncPriority: false, nvidiaVirtualMemoryAliasing: true,
    nvidiaVrsTier2: false, nvidiaAftermathDiagnostics: true, nvidiaDeepDvc: false,
    neural_rendering: 'on', nvidiaDeepDvcIntensity: 64,
  }
  const s = fixture(nvidia, initial, allVerified.nvidia)
  const before = structuredClone(s.config.launch)
  s.setVendorMaster('nvidia', true)
  for (const feature of s.vendorFeatures('nvidia')) assert.equal(s.config.launch[feature.key], true, feature.key)
  assert.equal(s.config.launch.neural_rendering, 'on')
  assert.equal(s.config.launch.nvidiaDeepDvcIntensity, 64)
  assert.equal(s.writes.length, 1)
  const history = s.presetHistory()
  assert.deepEqual(Object.keys(history.undo.launch).sort(), s.vendorFeatures('nvidia').map(feature => feature.key).sort())
  assert.match(s.renderVendorMasterCard('nvidia'), /data-action="undo-preset"[^>]*data-vendor-undo="nvidia"[^>]*>Undo<\/button>/)

  s.undoGraphicsPreset()
  assert.deepEqual(s.config.launch, before)
  assert.equal(s.presetHistory()?.undo, undefined)
  assert.doesNotMatch(s.renderVendorMasterCard('nvidia'), /data-action="undo-preset"/)
})
