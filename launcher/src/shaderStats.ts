// "PROGRESS" counts all containers. "prepared" counts successful containers
// in its numerator and lists skipped containers separately.
export class ShaderStats {
  done: number | null = null
  total: number | null = null
  prepared: number | null = null
  cached: number | null = null
  newlyTranslated: number | null = null
  pipelines: number | null = null
  skipped: number | null = null
  auxiliary: number | null = null
  expectedSkipped: number | null = null
  failed: number | null = null
  unexpectedFailures: number | null = null
  compatibility = false
  compileLimit: { reason: 'commit' | 'ram', workers: number } | null = null
  warm = false
  paused = false
  cancelled = false
  rate: number | null = null
  etaMs: number | null = null

  ingest(text: string): boolean {
    const warmState = text.match(/^\s*WARM_STATE\s+(paused|running|cancelled|finished)/i)
    if (warmState) {
      const value = warmState[1].toLowerCase()
      this.paused = value === 'paused'
      if (value === 'cancelled') this.cancelled = true
      if (value === 'running') this.cancelled = false
      return true
    }
    const warmProgress = text.match(/^\s*WARM_PROGRESS\s+(\d+)\/(\d+)(.*)$/i)
    if (warmProgress) {
      const fields = new Map<string, number>()
      for (const token of warmProgress[3].trim().split(/\s+/)) {
        const match = token.match(/^([a-z_]+)=([\d.]+)$/i)
        if (match) fields.set(match[1].toLowerCase(), Number(match[2]))
      }
      const done = Number(warmProgress[1])
      const total = Number(warmProgress[2])
      this.warm = true
      this.compatibility = false
      this.compileLimit = null
      this.done = done
      this.total = total
      const cached = fields.get('cached')
      const compiled = fields.get('compiled')
      const failed = fields.get('failed')
      const rate = fields.get('rate')
      const etaMs = fields.get('eta_ms')
      if (cached != null) this.cached = cached
      if (compiled != null) this.newlyTranslated = compiled
      if (failed != null) {
        this.failed = failed
        this.unexpectedFailures = failed
      }
      if (rate != null) this.rate = rate
      if (etaMs != null) this.etaMs = etaMs
      return true
    }
    const warmSummary = text.match(/^\s*warm\s+(\d+)\/(\d+)\s+pipelines\s+\((.*)\)(?:\s+rate=([\d.]+))?/i)
    if (warmSummary) {
      const fields = new Map<string, number>()
      for (const part of warmSummary[3].split(',')) {
        const match = part.trim().match(/^(\d+)\s+(.+)$/)
        if (match) fields.set(match[2].trim().toLowerCase(), Number(match[1]))
      }
      const done = Number(warmSummary[1])
      const total = Number(warmSummary[2])
      this.warm = true
      this.compatibility = false
      this.compileLimit = null
      this.paused = false
      this.warm = true
      this.done = done
      this.total = total
      this.cached = fields.get('cached') ?? 0
      this.newlyTranslated = fields.get('compiled') ?? 0
      this.pipelines = done - (fields.get('failed') ?? 0)
      this.failed = fields.get('failed') ?? 0
      this.unexpectedFailures = this.failed
      if (warmSummary[4] != null) this.rate = Number(warmSummary[4])
      this.etaMs = 0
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

    const prepared = text.match(/^\s*prepared\s+(\d+)\/(\d+) shaders \((.*)\)\s*$/i)
    if (prepared) {
      const fields = new Map<string, number>()
      let valid = true
      for (const part of prepared[3].split(',')) {
        const match = part.trim().match(/^(\d+)\s+(.+)$/)
        if (!match || fields.has(match[2].trim().toLowerCase())) {
          valid = false
          break
        }
        fields.set(match[2].trim().toLowerCase(), Number(match[1]))
      }
      const cached = fields.get('cached')
      const translated = fields.get('newly translated')
      const pipelines = fields.get('pipelines')
      const aux = fields.get('auxiliary skipped')
      const failed = fields.get('failed')
      const legacySkipped = fields.get('skipped')
      if (valid && cached != null && translated != null && pipelines != null) {
        const ok = Number(prepared[1])
        const total = Number(prepared[2])
        if (aux != null && failed != null && legacySkipped == null) {
          this.compileLimit = null
          this.compatibility = false
          this.warm = false
          this.paused = false
          this.cancelled = false
          this.prepared = ok
          this.total = total
          this.done = ok + aux + failed
          this.cached = cached
          this.newlyTranslated = translated
          this.pipelines = pipelines
          this.auxiliary = aux
          this.expectedSkipped = aux
          this.failed = failed
          this.unexpectedFailures = failed
          this.skipped = aux + failed
          return true
        }
        if (aux == null && failed == null && legacySkipped != null) {
          this.compileLimit = null
          this.compatibility = false
          this.prepared = ok
          this.total = total
          this.done = ok + legacySkipped
          this.cached = cached
          this.newlyTranslated = translated
          this.pipelines = pipelines
          this.auxiliary = null
          this.expectedSkipped = null
          this.failed = null
          this.unexpectedFailures = null
          this.skipped = legacySkipped
          return true
        }
      }
      return false
    }

    const progress = text.match(/^\s*PROGRESS\s+(\d+)\/(\d+)/i)
    const counts = progress ?? text.match(/^\s*programs\s+(\d+)\s+translated\s+of\s+(\d+)/i)
    if (counts) {
      this.done = Number(counts[1])
      this.total = Number(counts[2])
      this.compatibility = !progress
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
    return this.compatibility ? 'Translated' : this.warm ? 'Pipelines' : 'Processed'
  }

  get preparedComplete(): boolean {
    if (this.compatibility || this.newlyTranslated == null) return false
    return this.total != null && this.done != null && this.total > 0 &&
      this.done === this.total && (this.failed ?? 0) === 0
  }

  summary(interrupted: boolean, t: (text: string, ...args: (string | number)[]) => string = (text, ...args) =>
    text.replace(/\{(\d+)\}/g, (match, index) => args[Number(index)] == null ? match : String(args[Number(index)])), locale?: string): string {
    const failed = this.failed ?? 0
    const incomplete = interrupted || (!this.compatibility && this.done != null && this.total != null &&
      (this.done !== this.total || failed > 0))
    const parts = [incomplete ? t('Shader preparation incomplete') : t('Shader preparation finished')]
    if (this.done != null && this.total != null) {
      parts.push(t(this.label) + ' ' + this.done.toLocaleString(locale) + ' / ' + this.total.toLocaleString(locale))
    }
    if (this.cached != null) parts.push(t('Cached') + ' ' + this.cached.toLocaleString(locale))
    if (this.newlyTranslated != null) parts.push(t(this.warm ? 'Compiled' : 'Newly translated') + ' ' + this.newlyTranslated.toLocaleString(locale))
    if (this.pipelines != null && !this.warm) parts.push(t('Pipelines') + ' ' + this.pipelines.toLocaleString(locale))
    if (this.failed != null && this.failed > 0) parts.push(t('Failed') + ' ' + this.failed.toLocaleString(locale))
    if (this.auxiliary != null && this.auxiliary > 0) {
      parts.push(t('Auxiliary / Non-stage containers skipped: {0}', this.auxiliary.toLocaleString(locale)))
      if (failed > 0) parts.push(t('Skipped') + ' ' + failed.toLocaleString(locale))
    } else if (this.skipped != null) {
      parts.push(t('Skipped') + ' ' + this.skipped.toLocaleString(locale))
    }
    return parts.join(' · ')
  }
}
