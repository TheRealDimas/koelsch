// "PROGRESS" counts all containers. "prepared" counts successful containers
// in its numerator and lists skipped containers separately.
export type PrewarmStageId = 1 | 2 | 3

export type PrewarmTextureCategory = 'roads-world' | 'vehicles' | 'npcs-characters' | 'interiors-buildings' | 'water-fx'

export interface PrewarmCategoryState {
  key: PrewarmTextureCategory
  processed: number
  total: number
  cacheBytes: number
  failed: number
  ready: boolean
}

export const TEXTURE_CATEGORIES: readonly PrewarmTextureCategory[] = [
  'roads-world', 'vehicles', 'npcs-characters', 'interiors-buildings', 'water-fx',
]

export interface PrewarmStageState {
  index: PrewarmStageId
  name: string
  done: number | null
  total: number | null
  failed: number
  rate: number | null
  etaMs: number | null
  skipped: boolean
  skippedReason: string
  complete: boolean
  fields: Record<string, number>
  categories: PrewarmCategoryState[]
}

function emptyStage(index: PrewarmStageId, name: string): PrewarmStageState {
  return {
    index,
    name,
    done: null,
    total: null,
    failed: 0,
    rate: null,
    etaMs: null,
    skipped: false,
    skippedReason: '',
    complete: false,
    fields: {},
    categories: index === 3 ? TEXTURE_CATEGORIES.map(key => ({
      key, processed: 0, total: 0, cacheBytes: 0, failed: 0, ready: false,
    })) : [],
  }
}

function numberFields(rest: string): Record<string, number> {
  const fields: Record<string, number> = {}
  for (const token of rest.trim().split(/\s+/)) {
    const match = token.match(/^([a-z_]+)=([\d.]+)$/i)
    if (match) fields[match[1].toLowerCase()] = Number(match[2])
  }
  return fields
}

export class ShaderStats {
  done: number | null = null
  total: number | null = null
  prepared: number | null = null
  cached: number | null = null
  newlyTranslated: number | null = null
  pipelines: number | null = null
  skipped: number | null = null
  auxiliary: number | null = null
  unsupported: number | null = null
  expectedSkipped: number | null = null
  failed: number | null = null
  unexpectedFailures: number | null = null
  shaderFailures: number | null = null
  pipelineFailures: number | null = null
  invalidSummary = false
  compatibility = false
  compileLimit: { reason: 'commit' | 'ram', workers: number } | null = null
  warm = false
  scanning = false
  scanFiles: number | null = null
  scanTotalFiles: number | null = null
  scanUnique: number | null = null
  scanProcessed: number | null = null
  paused = false
  cancelled = false
  rate: number | null = null
  etaMs: number | null = null
  prewarmLevel: 'essential' | 'complete' | 'complete-core' | null = null
  activeStage: PrewarmStageId | null = null
  finalState: 'finished' | 'cancelled' | null = null
  stages: PrewarmStageState[] = [
    emptyStage(1, 'shaders'),
    emptyStage(2, 'pipelines'),
    emptyStage(3, 'textures'),
  ]

  private stage(index: PrewarmStageId): PrewarmStageState {
    return this.stages[index - 1]
  }

  private updateStageProgress(
    index: PrewarmStageId,
    done: number,
    total: number,
    fields: Record<string, number> = {},
  ): void {
    const stage = this.stage(index)
    stage.done = done
    stage.total = total
    stage.fields = { ...stage.fields, ...fields }
    if (fields.rate != null) stage.rate = fields.rate
    if (fields.eta_ms != null) stage.etaMs = fields.eta_ms
    if (fields.failed != null) stage.failed = fields.failed
    if (fields.skipped != null) stage.skipped = fields.skipped > 0
  }

  private endScan(): void {
    this.scanning = false
  }

  ingest(text: string): boolean {
    const pipelineChecks = text.match(/^\s*Shader preparation:\s*(\d+)\s+pipeline checks failed\./i)
    if (pipelineChecks) {
      this.pipelineFailures = Number(pipelineChecks[1])
      return true
    }
    const scan = text.match(/^\s*containers\s+scanning for shaders \(files scanned: (\d+)(?:\s*\/\s*(\d+))?, unique shaders: (\d+), processed: (\d+)\)\s*$/i)
    if (scan) {
      if (this.total == null) {
        this.scanning = true
        this.scanFiles = Number(scan[1])
        this.scanTotalFiles = scan[2] != null ? Number(scan[2]) : null
        this.scanUnique = Number(scan[3])
        this.scanProcessed = Number(scan[4])
      }
      return true
    }
    const mode = text.match(/^\s*PREWARM_MODE\s+(essential|complete-core|complete)\b/i)
    if (mode) {
      this.prewarmLevel = mode[1].toLowerCase() as 'essential' | 'complete' | 'complete-core'
      return true
    }
    const stageStart = text.match(/^\s*PREWARM_STAGE\s+([123])\/3\s+(\w+)/i)
    if (stageStart) {
      const index = Number(stageStart[1]) as PrewarmStageId
      this.activeStage = index
      const stage = this.stage(index)
      stage.name = stageStart[2].toLowerCase()
      stage.skipped = false
      stage.skippedReason = ''
      stage.complete = false
      return true
    }
    const stageCategory = text.match(/^\s*PREWARM_STAGE_CATEGORY\s+([123])\/3\s+([\w-]+)\s+(\d+)\s+(\d+)\s+(\d+)(.*)$/i)
    if (stageCategory) {
      const index = Number(stageCategory[1]) as PrewarmStageId
      const key = stageCategory[2].toLowerCase() as PrewarmTextureCategory
      const stage = this.stage(index)
      if (!TEXTURE_CATEGORIES.includes(key)) return false
      let category = stage.categories.find(item => item.key === key)
      if (!category) {
        category = { key, processed: 0, total: 0, cacheBytes: 0, failed: 0, ready: false }
        stage.categories.push(category)
      }
      const fields = numberFields(stageCategory[6])
      category.processed = Number(stageCategory[3])
      category.total = Number(stageCategory[4])
      category.cacheBytes = Number(stageCategory[5])
      category.failed = fields.failed ?? 0
      category.ready = (fields.ready ?? 0) > 0 || (category.total > 0 && category.processed >= category.total && category.failed === 0)
      return true
    }
    const stageProgress = text.match(/^\s*PREWARM_STAGE_PROGRESS\s+([123])\/3\s+(\d+)\s+(\d+)(.*)$/i)
    if (stageProgress) {
      const index = Number(stageProgress[1]) as PrewarmStageId
      const done = Number(stageProgress[2])
      const total = Number(stageProgress[3])
      this.updateStageProgress(index, done, total, numberFields(stageProgress[4]))
      return true
    }
    const stageDone = text.match(/^\s*PREWARM_STAGE_DONE\s+([123])\/3\s+(\d+)\s+(\d+)(.*)$/i)
    if (stageDone) {
      const index = Number(stageDone[1]) as PrewarmStageId
      const done = Number(stageDone[2])
      const total = Number(stageDone[3])
      const fields = numberFields(stageDone[4])
      const failed = fields.failed ?? 0
      const stage = this.stage(index)
      this.updateStageProgress(index, done, total, fields)
      if (index === 1) {
        this.endScan()
        if (this.prepared == null) {
          this.prepared = done
          if (this.unsupported == null && fields.unsupported != null) this.unsupported = fields.unsupported
        }
      }
      if (index === 2 && this.prewarmLevel === 'essential') this.pipelines = Math.max(0, done - failed)
      stage.failed = failed
      stage.complete = true
      stage.rate = 0
      stage.etaMs = 0
      for (const category of stage.categories) {
        if (failed === 0 && category.failed === 0 && category.total > 0 && category.processed >= category.total) {
          category.ready = true
        }
      }
      return true
    }
    const stageSkipped = text.match(/^\s*PREWARM_STAGE_SKIPPED\s+([123])\/3\s+(\S+)/i)
    if (stageSkipped) {
      const index = Number(stageSkipped[1]) as PrewarmStageId
      const stage = this.stage(index)
      if (index === 1) this.endScan()
      stage.skipped = true
      stage.skippedReason = stageSkipped[2]
      stage.done = 0
      stage.total = 0
      stage.complete = true
      stage.rate = 0
      stage.etaMs = 0
      return true
    }
    const prewarmState = text.match(/^\s*PREWARM_STATE\s+(finished|cancelled)/i)
    if (prewarmState) {
      const value = prewarmState[1].toLowerCase()
      this.finalState = value === 'cancelled' ? 'cancelled' : 'finished'
      if (value === 'cancelled') this.cancelled = true
      this.endScan()
      this.paused = false
      this.activeStage = null
      return true
    }
    const warmState = text.match(/^\s*WARM_STATE\s+(paused|running|cancelled|finished)/i)
    if (warmState) {
      const value = warmState[1].toLowerCase()
      this.paused = value === 'paused'
      if (value === 'cancelled') {
        this.cancelled = true
        this.finalState = 'cancelled'
        this.endScan()
        this.activeStage = null
      }
      if (value === 'finished') {
        this.finalState = 'finished'
        this.endScan()
        this.activeStage = null
      }
      if (value === 'running') this.cancelled = false
      return true
    }
    const warmReady = text.match(/^\s*WARM_READY\s+(\d+)\s*$/i)
    if (warmReady) {
      const total = Number(warmReady[1])
      if (this.activeStage != null) {
        const stage = this.stage(this.activeStage)
        stage.total = total
        if (stage.done == null) stage.done = 0
      }
      return true
    }
    const warmProgress = text.match(/^\s*WARM_PROGRESS\s+(\d+)\/(\d+)(.*)$/i)
    if (warmProgress) {
      const fields = numberFields(warmProgress[3])
      const done = Number(warmProgress[1])
      const total = Number(warmProgress[2])
      this.warm = true
      this.compatibility = false
      this.compileLimit = null
      this.endScan()
      this.done = done
      this.total = total
      if (this.activeStage != null) {
        this.updateStageProgress(this.activeStage, done, total, fields)
      }
      const cached = fields.cached
      const compiled = fields.compiled
      const failed = fields.failed
      const rate = fields.rate
      const etaMs = fields.eta_ms
      if (cached != null) this.cached = cached
      if (compiled != null) this.newlyTranslated = compiled
      if (failed != null) {
        this.failed = failed
        this.pipelineFailures = failed
        this.unexpectedFailures = failed
      }
      if (rate != null) this.rate = rate
      if (etaMs != null) this.etaMs = etaMs
      return true
    }
    const warmSummary = text.match(/^\s*warm\s+(\d+)\/(\d+)\s+pipelines\s+\((.*)\)(?:\s+rate=([\d.]+))?/i)
    if (warmSummary) {
      const fields = new Map<string, number>()
      let valid = true
      for (const part of warmSummary[3].split(',')) {
        const match = part.trim().match(/^(\d+)\s+(.+)$/)
        if (!match) {
          valid = false
          break
        }
        const label = match[2].trim().toLowerCase()
        if (fields.has(label) || !['cached', 'compiled', 'failed', 'skipped'].includes(label)) {
          valid = false
          break
        }
        fields.set(label, Number(match[1]))
      }
      const cached = fields.get('cached')
      const compiled = fields.get('compiled')
      const failed = fields.get('failed')
      const skipped = fields.get('skipped')
      if (!valid || cached == null || compiled == null || failed == null || skipped == null) {
        this.invalidSummary = true
        return false
      }
      const done = Number(warmSummary[1])
      const total = Number(warmSummary[2])
      this.warm = true
      this.compatibility = false
      this.compileLimit = null
      this.endScan()
      this.paused = false
      this.done = done
      this.total = total
      this.cached = cached
      this.newlyTranslated = compiled
      this.pipelines = cached + compiled
      this.failed = failed
      this.pipelineFailures = failed
      this.unexpectedFailures = failed
      if (warmSummary[4] != null) this.rate = Number(warmSummary[4])
      this.etaMs = 0
      if (this.activeStage === 2) {
        const stage = this.stage(2)
        stage.done = done
        stage.total = total
        stage.failed = failed
        stage.fields = { ...stage.fields, skipped }
        stage.rate = 0
        stage.etaMs = 0
      }
      return true
    }
    // This is the cap for new work, independent of progress and the size of the worker pool.
    if (text === 'COMPILE_LIMIT none 0') {
      this.compileLimit = null
      return true
    }
    const limit = text.match(/^COMPILE_LIMIT (commit|ram) ([12])$/)
    if (limit) {
      this.compileLimit = { reason: limit[1] === 'commit' ? 'commit' : 'ram', workers: Number(limit[2]) }
      return true
    }

    if (/^\s*prepared\s+0\/0 shaders \(no shader containers found\)\s*$/i.test(text)) return true
    const prepared = text.match(/^\s*prepared\s+(\d+)\/(\d+) shaders \((.*)\)\s*$/i)
    if (prepared) {
      const fields = new Map<string, number>()
      let valid = true
      const known = ['cached', 'newly translated', 'pipelines', 'auxiliary skipped', 'unsupported', 'failed', 'skipped']
      for (const part of prepared[3].split(',')) {
        const match = part.trim().match(/^(\d+)\s+(.+)$/)
        if (!match) {
          valid = false
          break
        }
        const raw = match[2].trim().toLowerCase()
        const label = raw === 'unexpected failures' ? 'failed' : raw
        if (fields.has(label) || !known.includes(label)) {
          valid = false
          break
        }
        fields.set(label, Number(match[1]))
      }
      const cached = fields.get('cached')
      const translated = fields.get('newly translated')
      const pipelines = fields.get('pipelines')
      const aux = fields.get('auxiliary skipped')
      const unsupported = fields.get('unsupported')
      const failed = fields.get('failed')
      const legacySkipped = fields.get('skipped')
      if (valid && cached != null && translated != null && pipelines != null) {
        const ok = Number(prepared[1])
        const total = Number(prepared[2])
        if (aux != null && failed != null && legacySkipped == null) {
          const unsupportedCount = unsupported ?? 0
          if (ok + aux + unsupportedCount + failed === total) {
            this.compileLimit = null
            this.compatibility = false
            this.warm = false
            this.endScan()
            this.paused = false
            this.cancelled = false
            this.prepared = ok
            this.total = total
            this.done = total
            this.cached = cached
            this.newlyTranslated = translated
            this.pipelines = pipelines
            this.auxiliary = aux
            this.unsupported = unsupportedCount
            this.expectedSkipped = aux + unsupportedCount
            this.failed = failed
            this.shaderFailures = failed
            this.unexpectedFailures = failed
            this.skipped = aux + unsupportedCount + failed
            if (this.activeStage === 1) {
              const stage = this.stage(1)
              stage.done = total
              stage.total = total
              stage.failed = failed
              stage.fields = { ...stage.fields, auxiliary: aux, unsupported: unsupportedCount }
            }
            return true
          }
        }
        if (aux == null && failed == null && legacySkipped != null && unsupported == null) {
          if (ok + legacySkipped === total) {
            this.compileLimit = null
            this.compatibility = false
            this.endScan()
            this.prepared = ok
            this.total = total
            this.done = total
            this.cached = cached
            this.newlyTranslated = translated
            this.pipelines = pipelines
            this.auxiliary = null
            this.unsupported = null
            this.expectedSkipped = null
            this.failed = null
            this.shaderFailures = null
            this.unexpectedFailures = null
            this.skipped = legacySkipped
            return true
          }
        }
      }
      this.invalidSummary = true
      return false
    }
    if (/^\s*(?:prepared|warm)\s+\d+\/\d+\s+(?:shaders|pipelines)\b/i.test(text)) {
      this.invalidSummary = true
      return false
    }

    const progress = text.match(/^\s*PROGRESS\s+(\d+)\/(\d+)/i)
    const counts = progress ?? text.match(/^\s*programs\s+(\d+)\s+translated\s+of\s+(\d+)/i)
    if (counts) {
      const done = Number(counts[1])
      const total = Number(counts[2])
      this.endScan()
      this.done = done
      this.total = total
      this.compatibility = !progress
      if (this.activeStage != null) this.updateStageProgress(this.activeStage, done, total)
      return true
    }

    // Legacy translate reports pipelines per stage. Duplicate input containers
    // say nothing about disk cache hits.
    const hits = text.match(/\b(?:cached|cache\s*hits?)[=:\s]+(\d+)/i)
    const pipes = text.match(/\bpipelines[=:\s]+(\d+)/i)
    const stage = text.match(/\bvalidated,\s+(\d+) pipelines\b/i)
    if (hits) this.cached = Number(hits[1])
    if (pipes) this.pipelines = Number(pipes[1])
    else if (stage) this.pipelines = (this.pipelines ?? 0) + Number(stage[1])
    return !!(hits || pipes || stage)
  }

  get label(): string {
    if (this.scanning) return 'Scanned'
    return this.compatibility ? 'Translated' : this.warm ? 'Pipelines' : 'Processed'
  }

  /** Shaders or pipelines with at least one usable cached item. */
  get usableCount(): number {
    if (this.prepared != null) return this.prepared
    if (this.done == null) return 0
    return Math.max(0, this.done - (this.skipped ?? 0))
  }

  /** Per-item failures across shaders, pipelines and textures. */
  get failureCount(): number {
    return this.shaderFailureCount + this.pipelineFailureCount + (this.stage(3).failed ?? 0)
  }

  /** Failures reported for shader translation in the current run. */
  get shaderFailureCount(): number {
    if (this.prewarmLevel != null) {
      if (this.shaderFailures != null) return this.shaderFailures
      const stageFailed = this.stages[0].failed ?? 0
      if (this.prewarmLevel === 'essential' && this.pipelineFailures != null) {
        return Math.max(0, stageFailed - this.pipelineFailures)
      }
      return stageFailed
    }
    if (this.warm) return 0
    return this.shaderFailures ?? this.failed ?? 0
  }

  /** Failed pipeline checks, separate from shader translation failures. */
  get pipelineFailureCount(): number {
    if (this.prewarmLevel === 'essential') {
      const stageFailed = this.stages[0].failed ?? 0
      const shaderFailed = this.shaderFailures ??
        (this.pipelineFailures != null ? Math.max(0, stageFailed - this.pipelineFailures) : stageFailed)
      return Math.max(this.pipelineFailures ?? 0, Math.max(0, stageFailed - shaderFailed))
    }
    if (this.prewarmLevel != null) {
      return Math.max(this.pipelineFailures ?? 0, this.stages[1].failed ?? 0)
    }
    return this.pipelineFailures ?? 0
  }

  /** True when usable cache output exists and most shaders succeeded. */
  get shadersUsable(): boolean {
    const legacySkipped = this.prewarmLevel == null && this.shaderFailures == null && this.failed == null
    const failures = legacySkipped ? (this.skipped ?? 0) : this.shaderFailureCount
    return this.usableCount > 0 && this.usableCount > failures
  }

  get preparedComplete(): boolean {
    if (this.invalidSummary || this.compatibility || this.newlyTranslated == null) return false
    return this.total != null && this.done != null && this.total > 0 &&
      this.done === this.total && this.shadersUsable
  }

  /** True when every prewarm phase finished with usable output. */
  get prewarmComplete(): boolean {
    if (this.invalidSummary || this.finalState !== 'finished' || this.cancelled) return false
    if (!this.stages.every(stage => stage.complete)) return false
    if (!this.shadersUsable) return false
    if (this.pipelines == null || this.pipelines <= 0) return false
    if (this.pipelines <= this.pipelineFailureCount) return false
    if (this.prewarmLevel === 'complete-core') {
      const textures = this.stage(3)
      const total = textures.total ?? 0
      if (textures.skipped || total <= 0) return false
      if (textures.categories.some(category => category.total > 0 && category.processed < category.total)) return false
      const failedTextures = textures.failed ?? 0
      const plannedTextures = textures.categories.reduce((sum, category) => sum + category.total, 0) || total
      if (plannedTextures <= failedTextures || plannedTextures - failedTextures <= failedTextures) return false
    }
    return true
  }

  /** Progress for a phase: done/total and percentage, or null when pending. */
  stagePercent(index: PrewarmStageId): number | null {
    const stage = this.stage(index)
    if (stage.complete || stage.skipped) return 100
    if (index === 1 && this.scanning) {
      if (this.scanFiles == null || this.scanTotalFiles == null || this.scanTotalFiles <= 0) return null
      const ratio = Math.min(1, Math.min(this.scanFiles, this.scanTotalFiles) / this.scanTotalFiles)
      return Math.round(ratio * 20)
    }
    if (stage.done == null || stage.total == null || stage.total <= 0) return null
    const ratio = Math.min(1, Math.min(stage.done, stage.total) / stage.total)
    return Math.min(100, Math.round((index === 1 ? 0.2 + ratio * 0.8 : ratio) * 100))
  }

  summary(interrupted: boolean, t: (text: string, ...args: (string | number)[]) => string = (text, ...args) =>
    text.replace(/\{(\d+)\}/g, (match, index) => args[Number(index)] == null ? match : String(args[Number(index)])), locale?: string): string {
    const failed = this.failureCount
    const incomplete = this.invalidSummary || interrupted || (this.prewarmLevel != null && !this.prewarmComplete) ||
      (!this.compatibility && this.done != null && this.total != null &&
        (this.done !== this.total || (this.total > 0 && !this.shadersUsable)))
    const parts = [incomplete ? t('Shader preparation incomplete') : t('Shader preparation finished')]
    if (this.done != null && this.total != null) {
      parts.push(t(this.label) + ' ' + this.done.toLocaleString(locale) + ' / ' + this.total.toLocaleString(locale))
    }
    if (this.cached != null) parts.push(t('Cached') + ' ' + this.cached.toLocaleString(locale))
    if (this.newlyTranslated != null) parts.push(t(this.warm ? 'Compiled' : 'Newly translated') + ' ' + this.newlyTranslated.toLocaleString(locale))
    if (this.pipelines != null && !this.warm) parts.push(t('Pipelines') + ' ' + this.pipelines.toLocaleString(locale))
    if (failed > 0) parts.push(t('Failed') + ' ' + failed.toLocaleString(locale))
    if (this.auxiliary != null) {
      if (this.auxiliary > 0) parts.push(t('Auxiliary / Non-stage containers skipped: {0}', this.auxiliary.toLocaleString(locale)))
      const unsupported = this.unsupported ?? 0
      if (unsupported > 0) parts.push(t('Skipped') + ' ' + unsupported.toLocaleString(locale))
    } else if (this.skipped != null) {
      parts.push(t('Skipped') + ' ' + this.skipped.toLocaleString(locale))
    }
    return parts.join(' · ')
  }
}
