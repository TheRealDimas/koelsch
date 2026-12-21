import {
  compatibilityReport, moveOverridePack, openTitleFolder, registerTitle, removeTitle,
  removeTitleDlc, saveTitleDlc, titleCatalog, toggleOverridePack, toggleTitleDlc,
  type CompatibilityReport, type TitleCatalog, type TitleInfo,
} from '../api/titles'
import { icons } from '../controls'
import { setNotice } from '../feedback'
import { t } from '../i18n'
import { tx } from '../render'
import { state } from '../state'
import { esc } from '../ui'
import { views } from '../views'
import { open } from '@tauri-apps/plugin-dialog'

const PRIMARY = '7952987A'
const ADD_TITLE_FIELDS = ['title-add-id', 'title-add-name', 'title-add-exe', 'title-add-dir'] as const
const TITLE_FIELD_SELECTOR = 'input[id], select[id], textarea[id]'

type TitleField = HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement
type TitleFieldSnapshot = { id: string; value: string }

function collectTitleFields(root: ParentNode): Map<string, TitleField> {
  const fields = new Map<string, TitleField>()
  for (const field of root.querySelectorAll<TitleField>(TITLE_FIELD_SELECTOR)) fields.set(field.id, field)
  return fields
}

function snapshotTitleFields(root: ParentNode): TitleFieldSnapshot[] {
  const snapshots: TitleFieldSnapshot[] = []
  for (const field of collectTitleFields(root).values()) {
    const type = (field as HTMLInputElement).type
    // Checkboxes and files are not draft text fields. Their state comes from
    // the refreshed title catalog, and a file input cannot take a raw value.
    if (type === 'checkbox' || type === 'radio' || type === 'file') continue
    snapshots.push({ id: field.id, value: field.value })
  }
  return snapshots
}

function restoreTitleFields(root: ParentNode, snapshots: TitleFieldSnapshot[]): Map<string, TitleField> {
  const fields = collectTitleFields(root)
  for (const snapshot of snapshots) {
    const field = fields.get(snapshot.id)
    if (field) field.value = snapshot.value
  }
  return fields
}

function titleElementById(root: ParentNode, id: string): HTMLElement | null {
  if (!id) return null
  for (const element of root.querySelectorAll<HTMLElement>('[id]')) {
    if (element.id === id) return element
  }
  return null
}

function clearFields(ids: readonly string[]): void {
  for (const id of ids) {
    const input = document.getElementById(id) as HTMLInputElement | null
    if (input) input.value = ''
  }
}

function clearAddTitleFields(): void {
  clearFields(ADD_TITLE_FIELDS)
}

function dlcFieldIds(titleId: string): [string, string, string] {
  return [`title-dlc-id-${titleId}`, `title-dlc-name-${titleId}`, `title-dlc-dir-${titleId}`]
}

function clearDlcFields(titleId: string): void {
  clearFields(dlcFieldIds(titleId))
}

function applyCatalog(catalog: TitleCatalog): void {
  state.titlesCatalog = catalog
  state.titlesError = undefined
  if (state.saveTitleId && state.saveTitleId !== PRIMARY
    && !catalog.titles.some(title => title.id === state.saveTitleId)) {
    state.saveTitleId = PRIMARY
    state.saveOverview = undefined
    state.saveUndo = undefined
    state.saveSources = null
  }
}

function redrawTitles(): void {
  if (state.tab === 'Mods') {
    const current = document.getElementById('title-extensions')
    if (!current) return
    // Refresh only the title section. A full pane redraw would run
    // modsPage.mounted again, reload the catalog, and remove focus while typing.
    const fields = snapshotTitleFields(current)
    const active = document.activeElement as HTMLInputElement | null
    const activeId = active && active.id && current.contains(active) ? active.id : ''
    const selected = activeId && typeof active?.selectionStart === 'number' && typeof active?.selectionEnd === 'number'
      ? [active.selectionStart, active.selectionEnd] as const
      : null
    current.outerHTML = renderTitleExtensions()
    const nextSection = document.getElementById('title-extensions')
    if (!nextSection) return
    const nextFields = restoreTitleFields(nextSection, fields)
    if (activeId) {
      const next = (nextFields.get(activeId) ?? titleElementById(nextSection, activeId)) as HTMLElement | null
      if (next) {
        next.focus({ preventScroll: true })
        if (selected && typeof (next as HTMLInputElement).setSelectionRange === 'function') {
          (next as HTMLInputElement).setSelectionRange(selected[0], selected[1])
        }
      }
    }
    return
  }
  if (state.tab === 'Saves') views.renderPane()
}

export async function refreshTitles(redraw = true): Promise<void> {
  const request = ++state.titlesRequest
  try {
    const catalog = await titleCatalog(state.config)
    if (request !== state.titlesRequest) return
    applyCatalog(catalog)
    if (redraw) redrawTitles()
  } catch (error) {
    if (request !== state.titlesRequest) return
    state.titlesError = String(error)
    if (redraw) redrawTitles()
  }
}

/** Compatibility Report card body. All backend text is escaped. */
export function renderCompatibilityBody(): string {
  const report = state.compatibilityReport
  const refresh = `<button type="button" class="btn sm" data-action="compat-refresh">${icons.refresh}${tx('Refresh')}</button>`
  const copy = `<button type="button" class="btn sm" data-action="compat-copy"${report ? '' : ' disabled'}>${icons.copy}<span>Copy report</span></button>`
  const head = `<div class="section-head">
      <div><h2 class="section-title" id="compat-heading">Compatibility Report</h2>
      <p class="setting-desc">Automated multi-game checks for registered titles, saves, mods, DLC, overrides, missing GDK/Win32 imports, unsupported shader opcodes, and D3D12 validation errors from this session. Personal folder paths are stripped from the report. Live process output and GPU diagnostics stay above.</p></div>
      <div class="title-actions">${refresh}${copy}</div>
    </div>`
  if (state.compatibilityError) {
    return `${head}<p class="setting-desc" role="alert">${esc(state.compatibilityError)}</p>`
  }
  if (!report) {
    return `${head}<p class="setting-desc">Loading compatibility report…</p>`
  }
  const cards = report.titles.map(title => {
    const dot = title.status === 'ok' ? 'ok' : title.status === 'warn' ? 'warn'
      : title.status === 'error' ? 'bad' : 'hollow'
    const checks = title.checks.map(check => {
      const checkDot = check.status === 'ok' ? 'ok' : check.status === 'warn' ? 'warn'
        : check.status === 'error' ? 'bad' : 'hollow'
      return `<li class="compat-check"><span class="dot ${checkDot}"></span>
        <div><strong>${esc(check.label)}</strong><p class="setting-desc">${esc(check.detail)}</p></div></li>`
    }).join('')
    return `<article class="compat-title" data-title-id="${esc(title.id)}">
      <div class="compat-title-head">
        <span class="dot ${dot}"></span>
        <h3 class="runtime-title">${esc(title.name)} <bdi class="mod-path" dir="ltr">${esc(title.id)}</bdi></h3>
        <span class="runtime-tag">${title.primary ? 'Primary' : 'Isolated'}</span>
        <span class="compat-badge" data-badge="${esc(title.badge)}">${esc(title.badge)}</span>
        <span class="compat-status">${esc(title.status.toUpperCase())}</span>
      </div>
      <ul class="compat-checks">${checks}</ul>
    </article>`
  }).join('')
  return `${head}${cards}`
}

export function renderCompatibilityReport(): string {
  return `<section class="quick-card compatibility-report" id="compatibility-report" aria-labelledby="compat-heading" tabindex="0">
    <div id="compat-report-body">${renderCompatibilityBody()}</div>
  </section>`
}

export function compatibilityReportText(report: CompatibilityReport): string {
  const lines = [
    'KOELSCH Compatibility Report',
    `Generated: ${new Date(report.generated * 1000).toISOString()}`,
    '',
  ]
  for (const title of report.titles) {
    lines.push(`== ${title.name} (${title.id})${title.primary ? ' [Primary]' : ''} - ${title.badge} - ${title.status.toUpperCase()} ==`)
    for (const check of title.checks) {
      lines.push(`[${check.status.toUpperCase()}] ${check.label}: ${check.detail}`)
    }
    lines.push('')
  }
  return lines.join('\n')
}

export async function refreshCompatibilityReport(): Promise<void> {
  const request = ++state.compatibilityRequest
  try {
    const report = await compatibilityReport(state.config)
    if (request !== state.compatibilityRequest) return
    state.compatibilityReport = report
    state.libraryBadges = Object.fromEntries(report.titles.map(title => [title.id.toUpperCase(), title.badge]))
    state.compatibilityError = undefined
  } catch (error) {
    if (request !== state.compatibilityRequest) return
    state.compatibilityError = String(error)
  }
  const host = document.getElementById('compat-report-body')
  if (host) host.innerHTML = renderCompatibilityBody()
}

function inputValue(id: string): string {
  const input = document.getElementById(id) as HTMLInputElement | HTMLSelectElement | null
  return input?.value.trim() ?? ''
}

function titleCard(title: TitleInfo): string {
  const tid = esc(title.id)
  const open = (kind: string, source: string) => {
    const label = t(source)
    const action = tx('Open {0}', label)
    return `<button type="button" class="btn sm" data-action="title-open" data-title-id="${tid}" data-kind="${kind}" title="${action}" aria-label="${action}">${icons.folder}<span>${esc(label)}</span></button>`
  }
  const dlcRows = title.dlc.map(dlc => `<article class="title-row">
      <div class="title-row-info">
        <strong>${esc(dlc.name)}${dlc.detected ? ' <span class="runtime-tag">Detected</span>' : ''}</strong>
        <small><bdi dir="ltr">${esc(dlc.id)}</bdi>${dlc.exists ? '' : ' · content folder missing'}${dlc.persisted === false ? ' · auto-detected add-on' : ''}</small>
        ${dlc.contentDir ? `<bdi class="mod-path" dir="ltr">${esc(dlc.contentDir)}</bdi>` : ''}
      </div>
      <div class="title-actions">
        <label class="title-dlc-toggle"><input type="checkbox" id="title-dlc-toggle-${tid}-${esc(dlc.id)}" data-action="titles-toggle-dlc" data-title-id="${tid}"
          data-dlc-id="${esc(dlc.id)}" data-enabled="${dlc.enabled}" ${dlc.enabled ? 'checked' : ''}><span>${esc(tx('Enable'))}</span></label>
        ${dlc.persisted === false ? '' : `<button type="button" class="btn sm" id="title-dlc-remove-${tid}-${esc(dlc.id)}" data-action="titles-remove-dlc" data-title-id="${tid}" data-dlc-id="${esc(dlc.id)}">${esc(tx('Remove'))}</button>`}
      </div>
    </article>`).join('')
  const dlcEmpty = title.dlc.length ? '' : '<p class="setting-desc">No DLC or add-on packages detected for this title yet. Add-ons are discovered automatically from MicrosoftGame.Config AllowedProducts / RelatedProducts, DLC/content subfolders, and the DLC folders below.</p>'
  const [dlcIdField, dlcNameField, dlcDirField] = dlcFieldIds(tid)
  const dlcForm = `<div class="title-form">
      <input class="input" id="${dlcIdField}" placeholder="Store ID (for example 9PN4LLBR8RCH)" aria-label="DLC store ID" autocomplete="off" spellcheck="false">
      <input class="input" id="${dlcNameField}" placeholder="DLC name" aria-label="DLC name" autocomplete="off">
      <div class="title-path-row">
        <input class="input" id="${dlcDirField}" placeholder="Content folder (optional)" aria-label="DLC content folder" autocomplete="off" spellcheck="false">
        <button type="button" class="btn sm" data-action="titles-pick-folder" data-target="${dlcDirField}">${esc(tx('Open folder'))}</button>
      </div>
      <button type="button" class="btn sm primary" id="title-dlc-save-${tid}" data-action="titles-add-dlc" data-title-id="${tid}">${esc(tx('Save'))} DLC</button>
    </div>`

  const packs = title.overrides.map((pack, index) => {
    const conflicts = pack.conflicts ?? []
    const conflictCount = pack.conflictCount ?? conflicts.length
    const conflictLine = conflictCount > 0
      ? `<small class="title-conflict">Conflict: ${conflictCount} file(s) also exist in another enabled pack; the earlier pack in load order wins.${conflicts.length ? ` (${esc(conflicts.join(', '))})` : ''}</small>`
      : ''
    return `<article class="title-row">
      <div class="title-row-info">
        <strong>#${index + 1} ${esc(pack.name)}${pack.direct ? ' <span class="runtime-tag">override/</span>' : ''}</strong>
        <small>${pack.files} file(s) · ${pack.enabled ? 'Enabled' : 'Disabled'}</small>
        ${conflictLine}
        <bdi class="mod-path" dir="ltr">${esc(pack.path)}</bdi>
      </div>
      <div class="title-actions">
        <button type="button" class="btn sm" data-action="titles-move-pack" data-title-id="${tid}"
          data-pack-name="${esc(pack.name)}" data-up="true" aria-label="Move ${esc(pack.name)} up"${index === 0 ? ' disabled' : ''}>↑</button>
        <button type="button" class="btn sm" data-action="titles-move-pack" data-title-id="${tid}"
          data-pack-name="${esc(pack.name)}" data-up="false" aria-label="Move ${esc(pack.name)} down"${index + 1 === title.overrides.length ? ' disabled' : ''}>↓</button>
        <button type="button" class="btn sm" data-action="titles-toggle-pack" data-title-id="${tid}"
          data-pack-name="${esc(pack.name)}" data-enabled="${pack.enabled}" aria-pressed="${pack.enabled}">${esc(tx(pack.enabled ? 'On' : 'Off'))}</button>
      </div>
    </article>`
  }).join('')
  const packsEmpty = title.overrides.length ? '' : '<p class="setting-desc">No override packs yet. Create one folder per pack in the overrides folder, or drop replacement files into mods/&lt;TitleId&gt;/override/; each enabled pack is tried in load order before the game folder for matching G: files.</p>'

  return `<article class="card title-card" data-title-id="${tid}">
    <div class="section-head">
      <div>
        <h3 class="runtime-title">${esc(title.name)} <bdi class="mod-path" dir="ltr">${esc(title.id)}</bdi>
          <span class="runtime-tag">${title.primary ? 'Primary' : 'Isolated'}</span></h3>
        <p class="runtime-detail"><bdi dir="ltr">${esc(title.gameDir || 'No game folder selected')}</bdi> · ${esc(title.executable)} · ${title.gameExists ? 'found' : 'missing'}</p>
      </div>
      <div class="title-actions">
        ${title.primary ? '' : `<button type="button" class="btn sm" data-action="titles-remove-title" data-title-id="${tid}">${esc(tx('Remove'))}</button>`}
      </div>
    </div>
    <p class="runtime-detail">Saves: <bdi dir="ltr">${esc(title.saveDir || 'Choose the data folder in Settings → Folders')}</bdi> · ${title.saveSlots} story slot(s)${title.primary ? ' · existing save folder and slots unchanged' : ' · isolated from the primary title'}</p>
    <div class="title-folder-row" role="group" aria-label="${tx('Folders')}">
      <span class="runtime-detail">${tx('Folders')}:</span>
      ${open('saves', 'Saves')}${open('mods', 'Mods')}${open('overrides', 'Overrides')}${open('direct-overrides', 'Direct overrides')}${open('dlc', 'DLC')}${open('vise', 'VISE')}${open('shaders', 'Shaders')}
    </div>
    <p class="runtime-detail">${title.modsCount} per-title mod file(s)${title.primary ? ' · existing native mods, extra folder, global VISE and shader folders stay unchanged above' : ' · isolated: only this title folder, its VISE folder, and its own shader folder load'}</p>
    <div class="title-subsection">
      <h4>Per-title mods, VISE &amp; shaders</h4>
      <p class="setting-desc">${title.primary ? 'Optional native .dll / .asi files here load after the existing extra and default mod folders, so current primary mods load from their exact paths first. Existing mod files are kept in place.' : 'Native .dll / .asi files, VISE plugins / Luau scripts and shader replacements here are isolated to this TitleId and never load into another game.'}</p>
      <bdi class="mod-path" dir="ltr">${esc(title.modsDir)}</bdi>
      ${title.viseDir ? `<p class="setting-desc">VISE: <bdi class="mod-path" dir="ltr">${esc(title.viseDir)}</bdi></p>` : ''}
      ${title.shadersDir ? `<p class="setting-desc">Shaders: <bdi class="mod-path" dir="ltr">${esc(title.shadersDir)}</bdi></p>` : ''}
    </div>
    <div class="title-subsection">
      <h4>DLC &amp; Add-Ons <small>${title.enabledDlc}/${title.dlc.length} enabled</small></h4>
      <p class="setting-desc">Detected automatically from manifests, content subfolders and DLC folders. Each checkbox toggles XPackage discovery/mounting and ownership for this game; enabled content folders also join the read-only G: override layer. For the reference title, its two pack toggles continue to work.</p>
      ${dlcRows}${dlcEmpty}${dlcForm}
    </div>
    <div class="title-subsection">
      <h4>Override layer <small>${title.enabledOverrides}/${title.overrides.length} enabled · load order first wins</small></h4>
      <p class="setting-desc">Drop replacement textures, configs, audio or scripts into <code>mods/&lt;TitleId&gt;/override/</code> or a pack folder below. Files are read before the corresponding G: game file; clean game files are never changed. Use ↑ / ↓ to change which enabled pack wins conflicts.</p>
      ${title.directOverrideDir ? `<p class="setting-desc">Direct override root: <bdi class="mod-path" dir="ltr">${esc(title.directOverrideDir)}</bdi></p>` : ''}
      <bdi class="mod-path" dir="ltr">${esc(title.overridesDir)}</bdi>
      ${packs}${packsEmpty}
    </div>
  </article>`
}

export function renderTitleExtensions(): string {
  const refresh = `<button type="button" class="btn sm" id="titles-refresh" data-action="titles-refresh">${icons.refresh}${esc(tx('Refresh'))}</button>`
  const catalog = state.titlesCatalog
  const head = `<div class="section-head">
      <div><h2 class="section-title">Titles, DLC &amp; Overrides</h2>
      <p class="setting-desc">Additive multi-game profiles. Each new title keeps isolated saves under <code>titles/&lt;TitleId&gt;/saves</code>, per-title mods, DLC, and a non-destructive override layer. The primary title keeps its existing paths and controls.</p></div>
      ${refresh}
    </div>`
  if (!catalog) {
    return `<section class="quick-card title-extensions" id="title-extensions" aria-labelledby="title-extensions-heading">
      <div class="section-head">
        <h2 class="section-title" id="title-extensions-heading">Titles, DLC &amp; Overrides</h2>
        ${refresh}
      </div>
      ${state.titlesError ? `<p class="setting-desc" role="alert">${esc(state.titlesError)}</p>` : '<p class="setting-desc">Loading titles…</p>'}
      ${renderAddTitleForm()}
    </section>`
  }
  const cards = catalog.titles.map(titleCard).join('')
  return `<section class="quick-card title-extensions" id="title-extensions" aria-labelledby="title-extensions-heading">
    <div id="title-extensions-content">${head}${state.titlesError ? `<p class="setting-desc" role="alert">${esc(state.titlesError)}</p>` : ''}${cards}<p class="setting-desc">Registry: <bdi dir="ltr">${esc(catalog.registryPath)}</bdi></p>${renderAddTitleForm()}</div>
  </section>`
}

function renderAddTitleForm(): string {
  return `<div class="title-subsection title-add">
    <h3>Add a title profile</h3>
    <p class="setting-desc">Use the eight-character TitleId from the title's <code>MicrosoftGame.config</code>. The primary title <code>7952987A</code> is built in.</p>
    <div class="title-form">
      <input class="input" id="title-add-id" placeholder="TitleId (8 hex characters)" aria-label="New title ID" autocomplete="off" spellcheck="false" maxlength="8">
      <input class="input" id="title-add-name" placeholder="Title name" aria-label="New title name" autocomplete="off" maxlength="80">
      <input class="input" id="title-add-exe" placeholder="Executable (optional)" aria-label="Title executable" autocomplete="off" spellcheck="false">
      <div class="title-path-row">
        <input class="input" id="title-add-dir" placeholder="Game folder" aria-label="New title game folder" autocomplete="off" spellcheck="false">
        <button type="button" class="btn sm" data-action="titles-pick-folder" data-target="title-add-dir">${esc(tx('Open folder'))}</button>
      </div>
      <button type="button" class="btn sm primary" data-action="titles-add-title">Add title</button>
    </div>
  </div>`
}

async function saveCatalog(work: () => Promise<TitleCatalog>): Promise<boolean> {
  try {
    applyCatalog(await work())
    redrawTitles()
    return true
  } catch (error) {
    setNotice(error, true)
    return false
  }
}

export async function runTitleAction(name: string, triggerBtn?: HTMLElement): Promise<void> {
  const config = state.config
  const data = triggerBtn?.dataset ?? {}
  switch (name) {
    case 'titles-refresh':
      await refreshTitles(true)
      break
    case 'title-open':
      try {
        await openTitleFolder(config, data.titleId ?? PRIMARY, data.kind ?? 'saves')
      } catch (error) {
        setNotice(error, true)
      }
      break
    case 'titles-toggle-dlc':
      if (!data.titleId || !data.dlcId) break
      await saveCatalog(() => toggleTitleDlc(config, data.titleId!, data.dlcId!, data.enabled !== 'true'))
      break
    case 'titles-remove-dlc':
      if (!data.titleId || !data.dlcId) break
      if (!window.confirm('Remove this DLC entry? Files in its content folder are not deleted.')) break
      await saveCatalog(() => removeTitleDlc(config, data.titleId!, data.dlcId!))
      break
    case 'titles-add-dlc': {
      if (!data.titleId) break
      const id = inputValue(`title-dlc-id-${data.titleId}`)
      const titleName = inputValue(`title-dlc-name-${data.titleId}`)
      const contentDir = inputValue(`title-dlc-dir-${data.titleId}`)
      if (await saveCatalog(() => saveTitleDlc(config, data.titleId!, id, titleName, contentDir || null, true))) {
        clearDlcFields(data.titleId)
      }
      break
    }
    case 'titles-toggle-pack':
      if (!data.titleId || !data.packName) break
      await saveCatalog(() => toggleOverridePack(config, data.titleId!, data.packName!, data.enabled !== 'true'))
      break
    case 'titles-move-pack':
      if (!data.titleId || !data.packName) break
      await saveCatalog(() => moveOverridePack(config, data.titleId!, data.packName!, data.up === 'true'))
      break
    case 'titles-remove-title':
      if (!data.titleId) break
      if (!window.confirm('Remove this title profile? Its files and saves stay on disk.')) break
      await saveCatalog(() => removeTitle(config, data.titleId!))
      break
    case 'titles-add-title': {
      const id = inputValue('title-add-id')
      const nameValue = inputValue('title-add-name')
      const exe = inputValue('title-add-exe')
      const dir = inputValue('title-add-dir')
      if (await saveCatalog(() => registerTitle(config, id, nameValue, exe || null, dir || null))) {
        clearAddTitleFields()
      }
      break
    }
    case 'titles-pick-folder': {
      if (!data.target) break
      const input = document.getElementById(data.target) as HTMLInputElement | null
      const selected = await open({
        directory: true,
        multiple: false,
        defaultPath: input?.value || state.config.paths.gameDir || undefined,
      })
      if (typeof selected === 'string' && input) input.value = selected
      break
    }
    case 'compat-refresh':
      await refreshCompatibilityReport()
      break
    case 'compat-copy': {
      const report = state.compatibilityReport
      if (!report) break
      try {
        await navigator.clipboard.writeText(compatibilityReportText(report))
        setNotice('Compatibility Report copied.')
      } catch (error) {
        setNotice(error, true)
      }
      break
    }
  }
}
