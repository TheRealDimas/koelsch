import assert from 'node:assert/strict'
import test from 'node:test'
import { ShaderStats } from '../src/shaderStats.ts'

test('compile limits change and recover without replacing preparation progress', () => {
  const stats = new ShaderStats()
  stats.ingest('PROGRESS 2/5')
  for (const reason of ['commit', 'ram']) {
    for (const workers of [2, 1]) {
      assert.ok(stats.ingest(`COMPILE_LIMIT ${reason} ${workers}`))
      assert.deepEqual(stats.compileLimit, { reason, workers })
      assert.equal(stats.summary(false), 'Shader preparation incomplete · Processed 2 / 5')
    }
  }
  for (const text of ['COMPILE_LIMIT ram 0', 'COMPILE_LIMIT commit 3', 'COMPILE_LIMIT none 1',
    'COMPILE_LIMIT other 2', 'log: COMPILE_LIMIT none 0', 'COMPILE_LIMIT ram 2 extra']) {
    assert.equal(stats.ingest(text), false)
    assert.deepEqual(stats.compileLimit, { reason: 'ram', workers: 1 })
  }
  assert.ok(stats.ingest('COMPILE_LIMIT none 0'))
  assert.equal(stats.compileLimit, null)
  stats.ingest('COMPILE_LIMIT commit 2')
  stats.ingest('prepared 5/5 shaders (1 cached, 4 newly translated, 4 pipelines, 0 skipped)')
  assert.equal(stats.compileLimit, null)
  assert.equal(stats.pipelines, 4)
})

test('cold and warm runs process the same containers and count skips separately', () => {
  for (const [cached, translated] of [[0, 25753], [25753, 0]]) {
    const stats = new ShaderStats()
    stats.ingest('PROGRESS 25985/25985')
    const line = 'prepared     25753/25985 shaders (' + cached + ' cached, ' + translated + ' newly translated, 25753 pipelines, 232 skipped)'
    stats.ingest(line)
    stats.ingest(line)
    assert.equal(stats.done, 25985)
    assert.equal(stats.total, 25985)
    assert.equal(stats.pipelines, 25753)
    assert.equal(stats.skipped, 232)
    assert.ok(stats.summary(false).includes('Cached ' + cached.toLocaleString()))
    assert.ok(stats.summary(false).includes('Newly translated ' + translated.toLocaleString()))
  }
})

test('compatibility output reports translations and per-stage pipelines, not cache hits', () => {
  const stats = new ShaderStats()
  stats.ingest('containers   42 (7 duplicates skipped)')
  stats.ingest('programs     31 translated of 35 (540 IR instructions)')
  stats.ingest('DXIL         13 emitted of 15 vertex and pixel programs; 13 validated, 11 pipelines')
  stats.ingest('             5 emitted of 5 compute programs; 5 validated, 5 pipelines')
  assert.equal(stats.summary(false), 'Shader preparation finished · Translated 31 / 35 · Pipelines 16')
})

test('partial and interrupted runs retain progress without inventing counts', () => {
  const stats = new ShaderStats()
  stats.ingest('PROGRESS 2/5')
  assert.equal(stats.summary(false), 'Shader preparation incomplete · Processed 2 / 5')
  stats.ingest('PROGRESS 5/5')
  assert.equal(stats.summary(true), 'Shader preparation incomplete · Processed 5 / 5')
  assert.equal(new ShaderStats().summary(true), 'Shader preparation incomplete')
})

test('zero containers and explicit legacy counters keep their zeroes', () => {
  const stats = new ShaderStats()
  stats.ingest('PROGRESS 0/0')
  stats.ingest('prepared     0/0 shaders (no shader containers found)')
  assert.equal(stats.summary(false), 'Shader preparation finished · Processed 0 / 0')
  stats.ingest('cache hits=0 pipelines=0')
  assert.equal(stats.summary(false), 'Shader preparation finished · Processed 0 / 0 · Cached 0 · Pipelines 0')
})

test('a final prepared report supersedes compatibility progress and can be relabeled', () => {
  const stats = new ShaderStats()
  stats.ingest('programs 3 translated of 5')
  assert.equal(stats.label, 'Translated')
  stats.ingest('prepared 4/5 shaders (1 cached, 3 newly translated, 4 pipelines, 1 skipped)')
  assert.equal(stats.summary(false, text => '[' + text + ']', 'en'),
    '[Shader preparation finished] · [Processed] 5 / 5 · [Cached] 1 · [Newly translated] 3 · [Pipelines] 4 · [Skipped] 1')
  assert.equal(stats.label, 'Processed')
  assert.ok(stats.summary(false).includes('Processed 5 / 5'))
})

test('scanning lines report file totals and hand off to shader progress', () => {
  const stats = new ShaderStats()
  stats.ingest('PREWARM_STAGE 1/3 shaders')
  const scan = 'containers   scanning for shaders (files scanned: 60/120, unique shaders: 20, processed: 12)'
  assert.ok(stats.ingest(scan))
  assert.equal(stats.scanning, true)
  assert.equal(stats.label, 'Scanned')
  assert.deepEqual([stats.scanFiles, stats.scanTotalFiles, stats.scanUnique, stats.scanProcessed], [60, 120, 20, 12])
  assert.equal(stats.stagePercent(1), 10)
  assert.equal(stats.done, null)
  assert.equal(stats.total, null)

  stats.ingest('containers   scanning for shaders (files scanned: 120/120, unique shaders: 40, processed: 40)')
  assert.equal(stats.stagePercent(1), 20)

  assert.ok(stats.ingest('PROGRESS 0/100'))
  assert.equal(stats.scanning, false)
  assert.equal(stats.label, 'Processed')
  assert.equal(stats.stagePercent(1), 20)
  stats.ingest('PROGRESS 50/100')
  assert.equal(stats.stagePercent(1), 60)

  // Quick warm rescans while workers translate; keep the known shader total.
  stats.ingest('containers   scanning for shaders (files scanned: 1/120, unique shaders: 1, processed: 0)')
  assert.equal(stats.scanning, false)
  assert.equal(stats.scanFiles, 120)
  assert.equal(stats.total, 100)
})

test('legacy scan lines without a total stay indeterminate until shader progress', () => {
  const stats = new ShaderStats()
  assert.ok(stats.ingest('containers   scanning for shaders (files scanned: 9, unique shaders: 7, processed: 4)'))
  assert.equal(stats.scanning, true)
  assert.equal(stats.scanFiles, 9)
  assert.equal(stats.scanTotalFiles, null)
  assert.equal(stats.stagePercent(1), null)
})

test('three-stage prewarm protocol tracks shaders, pipelines and core textures', () => {
  const stats = new ShaderStats()
  assert.ok(stats.ingest('PREWARM_MODE complete-core'))
  assert.ok(stats.ingest('PREWARM_STAGE 1/3 shaders'))
  assert.ok(stats.ingest('PROGRESS 120/200'))
  assert.deepEqual([stats.stages[0].done, stats.stages[0].total], [120, 200])
  assert.ok(stats.ingest('prepared     200/200 shaders (0 cached, 200 newly translated, 0 pipelines, 0 auxiliary skipped, 0 failed)'))
  assert.ok(stats.ingest('PREWARM_STAGE_DONE 1/3 200 200 failed=0'))
  assert.ok(stats.ingest('PREWARM_STAGE 2/3 pipelines'))
  assert.ok(stats.ingest('WARM_READY   104321'))
  assert.deepEqual([stats.stages[1].done, stats.stages[1].total], [0, 104321])
  assert.ok(stats.ingest('WARM_PROGRESS 500/104321 cached=0 compiled=12 failed=0 skipped=0 rate=25.0 eta_ms=4000 elapsed_ms=2000'))
  assert.deepEqual([stats.stages[1].done, stats.stages[1].total], [500, 104321])
  assert.equal(stats.stages[1].rate, 25)
  assert.equal(stats.stages[1].etaMs, 4000)
  const warm = 'warm         104321/104321 pipelines (0 cached, 104321 compiled, 0 failed, 5 skipped) rate=95.0 PSOs/sec elapsed_ms=1200'
  assert.ok(stats.ingest(warm))
  assert.ok(stats.ingest('PREWARM_STAGE_DONE 2/3 104321 104321 failed=0'))
  assert.ok(stats.ingest('PREWARM_STAGE 3/3 textures'))
  assert.ok(stats.ingest('PREWARM_STAGE_CATEGORY 3/3 npcs-characters 5 5 268435456 failed=0 ready=1'))
  assert.ok(stats.ingest('PREWARM_STAGE_CATEGORY 3/3 water-fx 2 2 1048576 failed=0 ready=1'))
  assert.ok(stats.ingest('PREWARM_STAGE_PROGRESS 3/3 7 7 failed=0 cache_bytes=1048576 cap_bytes=2147483648 ram_cache=1 ram_cache_bytes=524288'))
  assert.ok(stats.ingest('PREWARM_STAGE_DONE 3/3 7 7 failed=0'))
  assert.ok(stats.ingest('WARM_STATE finished'))
  assert.ok(stats.ingest('PREWARM_STATE finished'))
  assert.equal(stats.stages[2].fields.cap_bytes, 2147483648)
  assert.equal(stats.stages[2].fields.cache_bytes, 1048576)
  assert.equal(stats.stages[2].categories.length, 5)
  const npcs = stats.stages[2].categories.find(category => category.key === 'npcs-characters')
  assert.deepEqual([npcs.processed, npcs.total, npcs.cacheBytes, npcs.ready], [5, 5, 268435456, true])
  const water = stats.stages[2].categories.find(category => category.key === 'water-fx')
  assert.equal(water.ready, true)
  const roads = stats.stages[2].categories.find(category => category.key === 'roads-world')
  assert.equal(roads.ready, false, 'an empty category is not shown as Ready')
  assert.equal(stats.stagePercent(1), 100)
  assert.equal(stats.stagePercent(2), 100)
  assert.equal(stats.stagePercent(3), 100)
  assert.equal(stats.prewarmComplete, true)
  assert.equal(stats.done, 104321)
})

test('complete skips textures cleanly while complete-core requires the manifest stage', () => {
  const base = ['PREWARM_MODE complete', 'PREWARM_STAGE 1/3 shaders',
    'PREWARM_STAGE_DONE 1/3 10 10 failed=0', 'PREWARM_STAGE 2/3 pipelines',
    'PREWARM_STAGE_DONE 2/3 10 10 failed=0', 'PREWARM_STAGE 3/3 textures',
    'PREWARM_STAGE_SKIPPED 3/3 not-requested', 'PREWARM_STAGE_DONE 3/3 0 0 failed=0',
    'PREWARM_STATE finished']
  const complete = new ShaderStats()
  for (const line of base) complete.ingest(line)
  assert.equal(complete.stages[2].skipped, true)
  assert.equal(complete.prewarmComplete, true)

  const core = new ShaderStats()
  for (const line of ['PREWARM_MODE complete-core', ...base.slice(1)]) core.ingest(line)
  assert.equal(core.prewarmComplete, false)
})

test('texture category failures keep detailed prewarm incomplete and reject unknown keys', () => {
  const stats = new ShaderStats()
  assert.equal(stats.ingest('PREWARM_STAGE_CATEGORY 3/3 unknown 1 1 1 failed=0 ready=1'), false)
  stats.ingest('PREWARM_MODE complete-core')
  stats.ingest('PREWARM_STAGE 1/3 shaders')
  stats.ingest('PREWARM_STAGE_DONE 1/3 1 1 failed=0')
  stats.ingest('PREWARM_STAGE 2/3 pipelines')
  stats.ingest('PREWARM_STAGE_DONE 2/3 1 1 failed=0')
  stats.ingest('PREWARM_STAGE 3/3 textures')
  stats.ingest('PREWARM_STAGE_CATEGORY 3/3 interiors-buildings 1 2 4096 failed=1 ready=0')
  stats.ingest('PREWARM_STAGE_DONE 3/3 2 2 failed=1')
  stats.ingest('WARM_STATE finished')
  stats.ingest('PREWARM_STATE finished')
  const interiors = stats.stages[2].categories.find(category => category.key === 'interiors-buildings')
  assert.deepEqual([interiors.processed, interiors.total, interiors.failed, interiors.ready], [1, 2, 1, false])
  assert.equal(stats.prewarmComplete, false)
})

test('complete-core with zero detailed textures is not reported as ready', () => {
  const stats = new ShaderStats()
  for (const line of ['PREWARM_MODE complete-core', 'PREWARM_STAGE 1/3 shaders',
    'PREWARM_STAGE_DONE 1/3 1 1 failed=0', 'PREWARM_STAGE 2/3 pipelines',
    'PREWARM_STAGE_DONE 2/3 1 1 failed=0', 'PREWARM_STAGE 3/3 textures',
    'PREWARM_STAGE_PROGRESS 3/3 0 0 failed=0 cache_bytes=0 cap_bytes=2147483648 ram_cache=0 ram_cache_bytes=0',
    'PREWARM_STAGE_DONE 3/3 0 0 failed=0', 'WARM_STATE finished', 'PREWARM_STATE finished']) {
    stats.ingest(line)
  }
  assert.equal(stats.stagePercent(3), 100)
  assert.equal(stats.prewarmComplete, false)
  assert.ok(stats.stages[2].categories.every(category => !category.ready))
})

test('expected auxiliary skips complete with zero unexpected translation failures', () => {
  for (const [cached, translated] of [[25758, 0], [0, 25758]]) {
    const stats = new ShaderStats()
    const line = 'prepared     25758/25985 shaders (' + cached + ' cached, ' + translated +
      ' newly translated, 25758 pipelines, 227 auxiliary skipped, 0 failed)'
    assert.ok(stats.ingest(line))
    assert.equal(stats.prepared, 25758)
    assert.equal(stats.done, 25985)
    assert.equal(stats.total, 25985)
    assert.equal(stats.pipelines, 25758)
    assert.equal(stats.auxiliary, 227)
    assert.equal(stats.expectedSkipped, 227)
    assert.equal(stats.failed, 0)
    assert.equal(stats.skipped, 227)
    assert.equal(stats.preparedComplete, true)
    const summary = stats.summary(false)
    assert.ok(summary.startsWith('Shader preparation finished'))
    assert.ok(summary.includes('Auxiliary / Non-stage containers skipped: 227'))
    assert.ok(!summary.includes('incomplete'))
  }
  const failed = new ShaderStats()
  assert.ok(failed.ingest('prepared     25758/25985 shaders (25758 cached, 0 newly translated, 25758 pipelines, 226 auxiliary skipped, 1 failed)'))
  assert.equal(failed.done, 25985)
  assert.equal(failed.failed, 1)
  assert.equal(failed.preparedComplete, false)
  assert.ok(failed.summary(false).startsWith('Shader preparation incomplete'))
})
