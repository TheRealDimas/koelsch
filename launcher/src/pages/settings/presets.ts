import { icons, launchFields } from '../../controls'
import {
  activeConsoleProfile, graphicsPresets, matchesPreset, needsMoreVram,
  presetHistory, presetOverrides, upscalingPresetLabel,
} from '../../graphics-presets'
import { activeHandheldProfile, handheldProfileChoices } from '../../handheld'
import { renderSwitch } from '../../ui'
import { t } from '../../i18n'
import { getFieldDimState, isBusyProcess, isNvidiaGpu, renderSegmentedHtml, settingValue, tx } from '../../render'
import { state } from '../../state'
import { esc } from '../../ui'

export const consoleField = launchFields.find(field => field.key === 'console')!

export function renderConsoleProfileControl(): string {
  const current = activeConsoleProfile()
  const lowVram = needsMoreVram('ps5-pro')
  const options = consoleField.choices!.map(([value, label]) =>
    lowVram && value === 'ps5-pro' ? { value, label, title: 'Needs 12 GB VRAM' } : { value, label })
  const control = renderSegmentedHtml('option', 'console', current, options, state.hardwarePending || !state.settingsLoaded)
  const undo = state.tab === 'Settings' && presetHistory()?.undo?.launch.console
  return `<div class="console-choice">${control}
    ${lowVram && current === 'ps5-pro' ? `<div class="quick-hint reason">${tx('Needs 12 GB VRAM')}</div>` : ''}
    ${undo ? `<button type="button" class="link-btn" data-action="undo-preset">${tx('Undo')}</button>` : ''}
  </div>`
}

export function renderHandheldModeRow(): string {
  const launch = state.config.launch
  const pending = state.hardwarePending || !state.settingsLoaded
  const undo = !pending && presetHistory()?.undo
  const detected = state.hardware?.handheld
  return `<div class="setting-row" data-row-key="handheldMode">
    <div class="setting-info">
      <div class="setting-label-row">
        <span class="setting-label">${tx('Handheld Optimization Mode')}</span>
        <span class="mod-dot" title="${tx('Modified from default')}"></span>
      </div>
      <p class="setting-desc">${tx('Scales the launcher for small high-DPI screens, enables controller navigation, and applies a low-power game preset. Turn off to use your desktop setup.')}</p>
      ${detected ? `<p class="setting-desc handheld-detected-note">${tx('Detected handheld: {0}', state.hardware?.handheldName ?? 'Handheld APU')}</p>` : ''}
    </div>
    <div class="setting-control-cell">
      ${undo ? `<button type="button" class="link-btn" data-action="undo-preset">${tx('Undo')}</button>` : ''}
      ${renderSwitch('launcher', 'handheldMode', 'Handheld Optimization Mode', !!launch.handheldMode, pending)}
    </div>
  </div>`
}

export function renderHandheldProfileRow(): string {
  if (!state.config.launch.handheldMode) return ''
  const current = activeHandheldProfile()
  const control = renderSegmentedHtml('option', 'handheldProfile', current,
    handheldProfileChoices.map(([value, label]) => ({ value, label })),
    state.hardwarePending || !state.settingsLoaded)
  return `<div class="setting-row" data-row-key="handheldProfile">
    <div class="setting-info">
      <div class="setting-label-row"><span class="setting-label">${tx('Handheld profile')}</span></div>
      <p class="setting-desc">${tx('Balanced mixes sharpness and battery life. Battery Saver lowers resolution and caps at 40 FPS. Plugged-In Performance raises resolution and caps at 60 FPS.')}</p>
    </div>
    <div class="setting-control-cell">${control}</div>
  </div>`
}

export function renderConsoleProfileRow(): string {
  const desc = tx(consoleField.description)
  const impact = tx('PS5 Pro adds about 1 GB of VRAM use and lowers FPS. On NVIDIA RTX, Reflex lowers input lag.')
  return `<div class="setting-row" data-row-key="console">
    <div class="setting-info">
      <div class="setting-label-row">
        <span class="setting-label">${tx(consoleField.label)}</span>
        <span class="mod-dot" title="${tx('Modified from default')}"></span>
      </div>
      <p class="setting-desc">${desc}</p>
      <p class="setting-desc ps5-pro-impact" role="note">${impact}</p>
    </div>
    <div class="setting-control-cell">${renderConsoleProfileControl()}</div>
  </div>`
}

export function renderPresetRow(): string {
  const presets = graphicsPresets()
  const current = presets.find(matchesPreset)
  const history = presetHistory(current?.id)
  const reset = presets.find(item => item.id === history?.id) ?? presets.find(item => item.id === 'balanced')!
  const pending = state.hardwarePending || !state.settingsLoaded
  const buttons = presets.map(item => `<button type="button" class="seg-btn" role="radio" id="graphics-${item.id}"
    data-action="graphics-preset" data-profile="${item.id}" title="${tx(item.hint)}" aria-checked="${item === current}"
    tabindex="${item === (current ?? reset) ? 0 : -1}"${pending ? ' disabled' : ''}>${tx(item.label)}</button>`).join('')
  return `<div class="setting-row" data-row-key="preset">
    <div class="setting-info">
      <div class="setting-label-row"><span class="setting-label">${tx('Quality preset')}</span></div>
      <p class="setting-desc">${current ? tx(current.hint) : tx('Your own mix of the settings below.')}</p>
    </div>
    <div class="setting-control-cell">
      ${history?.undo && !history.undo.launch.console ? `<button type="button" class="link-btn" data-action="undo-preset">${tx('Undo')}</button>` : ''}
      <div class="segmented" role="radiogroup" aria-label="${tx('Quality preset')}">${buttons}</div>
    </div>
  </div>`
}

function renderUpscalingPreset(): string {
  if (state.hardwarePending) return ''
  const nvidia = isNvidiaGpu()
  const excluded = presetOverrides().length > 0
  return `<div class="upscaling-preset">
    <span class="setting-desc">${esc(upscalingPresetLabel(nvidia))}
      ${excluded ? `<button type="button" class="link-btn" data-jump-settings="game" data-show-overrides>${tx('Launch overrides')}</button>` : ''}</span>
    <button type="button" class="btn sm" data-action="apply-best-preset">
      ${nvidia ? tx('Apply RTX preset') : excluded ? tx('Apply FSR preset') : tx('Apply FSR 2× Setup')}
    </button>
  </div>`
}

function renderDlssRuntimeCallouts(): string {
  if (!state.runtimesChecked) return ''
  const dlssAvailable = !getFieldDimState('dlssInt8').disabled
  const fg = settingValue('frame_generation')
  const fgActive = fg !== 'default' && fg !== 'off'
  const wantsXess = settingValue('upscaler') === 'xess' || (fgActive && settingValue('frame_generator') === 'xess')
  const features = [
    { enabled: wantsXess, id: 'xess', label: 'Intel XeSS 3 SDK' },
    { enabled: isNvidiaGpu() && !state.config.linux && settingValue('neural_rendering') === 'on',
      id: state.hardware?.arch === 'blackwell' ? 'dlss-nr' : 'dlss-nr-compat', label: t('Neural Rendering') },
    { enabled: isNvidiaGpu() && settingValue('frame_warp') === 'on', id: 'dlss-latewarp', label: t('Reflex 2 Frame Warp') },
    { enabled: dlssAvailable && settingValue('ray_reconstruction') === 'on', id: 'dlss-rr', label: t('DLSS Ray Reconstruction') },
    { enabled: dlssAvailable && state.config.launch.dlssInt8 !== 'off', id: 'dlss-int8', label: t('DLSS INT8 Accelerator') },
  ]
  const unavailable = !state.config.paths.larpExe
  const disabled = unavailable || state.runtimeBusy || isBusyProcess() || state.updateInstalling
  return features
    .filter(({ enabled, id }) => enabled && state.packages.some(pkg => pkg.id === id && pkg.status === 'Missing'))
    .map(({ id, label }) => `
      <div class="callout" role="note">
        <div class="callout-body">
          <span class="callout-icon">${icons.info}</span>
          <p class="callout-text">${tx('Install {0} to use this option.', label)}</p>
        </div>
        <div class="callout-actions">
          <button type="button" class="btn sm primary" data-runtime="${esc(id)}" data-unavailable="${unavailable}"${disabled ? ' disabled' : ''}>
            ${icons.download}<span>${tx('Install {0}', label)}</span>
          </button>
        </div>
      </div>`)
    .join('')
}

// One preset implementation serves Play and Settings.
export { applyBestPreset } from '../../graphics-presets'
export { renderDlssRuntimeCallouts, renderUpscalingPreset }
