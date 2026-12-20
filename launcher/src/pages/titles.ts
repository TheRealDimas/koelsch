import {
  compatibilityReport, openTitleFolder, registerTitle, removeTitle, removeTitleDlc,
  saveTitleDlc, titleCatalog, toggleOverridePack, toggleTitleDlc, type CompatibilityReport,
  type TitleCatalog, type TitleInfo,
} from '../api/titles'
import { icons } from '../controls'
import { setNotice } from '../feedback'
import { tx } from '../render'
import { state } from '../state'
import { esc } from '../ui'
import { views } from '../views'
import { open } from '@tauri-apps/plugin-dialog'

const PRIMARY = '7952987A'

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
  if (state.tab === 'Mods' || state.tab === 'Saves') views.renderPane()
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
    if (redraw && state.tab === 'Mods') views.renderPane()
  }
}

/** Compatibility Report card body. All backend text is escaped. */
export function renderCompatibilityBody(): string {
  const report = state.compatibilityReport
  const refresh = `<button type="button" class="btn sm" data-action="compat-refresh">${icons.refresh}${tx('Refresh')}</button>`
  const copy = `<button type="button" class="btn sm" data-action="compat-copy"${report ? '' : ' disabled'}>${icons.copy}<span>Copy report</span></button>`
  const head = `<div class="section-head">
      <div><h2 class="section-title" id="compat-heading">Compatibility Report</h2>
      <p class="setting-desc">Multi-game checks for registered titles, saves, mods, DLC, and the non-destructive override layer. Live process output and GPU diagnostics stay above.</p></div>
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
        <span class="compat-status">${esc(title.status.toUpperCase())}</span>
      </div>
      <ul class="compat-checks">${checks}</ul>
    </article>`
  }).join('')
  return `${head}${cards}`
}

export function renderCompatibilityReport(): string {
  return `<section class="quick-card compatibility-report" id="compatibility-report" aria-labelledby="compat-heading">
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
    lines.push(`== ${title.name} (${title.id})${title.primary ? ' [Primary]' : ''} — ${title.status.toUpperCase()} ==`)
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
  const open = (kind: string) =>
    `<button type="button" class="btn sm" data-action="title-open" data-title-id="${tid}" data-kind="${kind}">${icons.folder}<span>${esc(tx('Open folder'))}</span></button>`
  const dlcRows = title.dlc.map(dlc => `<article class="title-row">
      <div class="title-row-info">
        <strong>${esc(dlc.name)}</strong>
        <small><bdi dir="ltr">${esc(dlc.id)}</bdi>${dlc.exists ? '' : ' · content folder missing'}</small>
        ${dlc.contentDir ? `<bdi class="mod-path" dir="ltr">${esc(dlc.contentDir)}</bdi>` : ''}
      </div>
      <div class="title-actions">
        <button type="button" class="btn sm" data-action="titles-toggle-dlc" data-title-id="${tid}"
          data-dlc-id="${esc(dlc.id)}" data-enabled="${dlc.enabled}" aria-pressed="${dlc.enabled}">${esc(tx(dlc.enabled ? 'On' : 'Off'))}</button>
        <button type="button" class="btn sm" data-action="titles-remove-dlc" data-title-id="${tid}" data-dlc-id="${esc(dlc.id)}">${esc(tx('Remove'))}</button>
      </div>
    </article>`).join('')
  const dlcEmpty = title.dlc.length ? '' : '<p class="setting-desc">No DLC entries for this title yet.</p>'
  const dlcForm = `<div class="title-form">
      <input class="input" id="title-dlc-id-${tid}" placeholder="Store ID (for example 9PN4LLBR8RCH)" aria-label="DLC store ID" autocomplete="off" spellcheck="false">
      <input class="input" id="title-dlc-name-${tid}" placeholder="DLC name" aria-label="DLC name" autocomplete="off">
      <div class="title-path-row">
        <input class="input" id="title-dlc-dir-${tid}" placeholder="Content folder (optional)" aria-label="DLC content folder" autocomplete="off" spellcheck="false">
        <button type="button" class="btn sm" data-action="titles-pick-folder" data-target="title-dlc-dir-${tid}">${esc(tx('Open folder'))}</button>
      </div>
      <button type="button" class="btn sm primary" data-action="titles-add-dlc" data-title-id="${tid}">${esc(tx('Save'))} DLC</button>
    </div>`

  const packs = title.overrides.map(pack => `<article class="title-row">
      <div class="title-row-info">
        <strong>${esc(pack.name)}</strong>
        <small>${pack.files} file(s) · ${pack.enabled ? 'Enabled' : 'Disabled'}</small>
        <bdi class="mod-path" dir="ltr">${esc(pack.path)}</bdi>
      </div>
      <div class="title-actions">
        <button type="button" class="btn sm" data-action="titles-toggle-pack" data-title-id="${tid}"
          data-pack-name="${esc(pack.name)}" data-enabled="${pack.enabled}" aria-pressed="${pack.enabled}">${esc(tx(pack.enabled ? 'On' : 'Off'))}</button>
      </div>
    </article>`).join('')
  const packsEmpty = title.overrides.length ? '' : '<p class="setting-desc">No override packs yet. Create one folder per pack in the overrides folder; each enabled pack is tried before the game folder for matching G: files.</p>'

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
    <div class="title-actions">
      ${open('saves')}${open('mods')}${open('overrides')}${open('dlc')}
      <span class="runtime-detail">${title.modsCount} per-title mod file(s)${title.primary ? ' · existing native mods, extra folder, and VISE stay unchanged above' : ''}</span>
    </div>
    <div class="title-subsection">
      <h4>Per-title mods</h4>
      <p class="setting-desc">Optional native .dll / .asi files here load after the existing extra and default mod folders, so current primary mods load from their exact paths first.</p>
      <bdi class="mod-path" dir="ltr">${esc(title.modsDir)}</bdi>
    </div>
    <div class="title-subsection">
      <h4>DLC <small>${title.enabledDlc}/${title.dlc.length} enabled</small></h4>
      <p class="setting-desc">Enabled DLC store IDs join <code>LARP_OWNED</code>; enabled content folders join the read-only G: override layer.</p>
      ${dlcRows}${dlcEmpty}${dlcForm}
    </div>
    <div class="title-subsection">
      <h4>Override layer <small>${title.enabledOverrides}/${title.overrides.length} enabled</small></h4>
      <bdi class="mod-path" dir="ltr">${esc(title.overridesDir)}</bdi>
      ${packs}${packsEmpty}
    </div>
  </article>`
}

export function renderTitleExtensions(): string {
  const refresh = `<button type="button" class="btn sm" data-action="titles-refresh">${icons.refresh}${esc(tx('Refresh'))}</button>`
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
      <input class="input" id="title-add-exe" placeholder="game_scarlett_master.exe" aria-label="Title executable" autocomplete="off" spellcheck="false">
      <div class="title-path-row">
        <input class="input" id="title-add-dir" placeholder="Game folder" aria-label="New title game folder" autocomplete="off" spellcheck="false">
        <button type="button" class="btn sm" data-action="titles-pick-folder" data-target="title-add-dir">${esc(tx('Open folder'))}</button>
      </div>
      <button type="button" class="btn sm primary" data-action="titles-add-title">Add title</button>
    </div>
  </div>`
}

async function saveCatalog(work: () => Promise<TitleCatalog>): Promise<void> {
  try {
    applyCatalog(await work())
    redrawTitles()
  } catch (error) {
    setNotice(error, true)
  }
}

export async function runTitleAction(name: string, triggerBtn?: HTMLButtonElement): Promise<void> {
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
      await saveCatalog(() => saveTitleDlc(config, data.titleId!, id, titleName, contentDir || null, true))
      break
    }
    case 'titles-toggle-pack':
      if (!data.titleId || !data.packName) break
      await saveCatalog(() => toggleOverridePack(config, data.titleId!, data.packName!, data.enabled !== 'true'))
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
      await saveCatalog(() => registerTitle(config, id, nameValue, exe || null, dir || null))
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
