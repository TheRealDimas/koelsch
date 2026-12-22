import {
  advancedEngineFields, advancedOverrideFields, amdFields, dualsenseFields, gameTabLaunchFields, intelFields,
  gameTabPathKeys, graphicsTabFields, keybindGroups, nvidiaFields, postfxFields, settingsTabs, stickFields, upscalingTabFields, worldFields,
} from '../../controls'
import type { Definition, SettingsTab } from '../../types'
import { bindingDefaults } from './bindings'

export type Section = { id: SettingsTab; label: string; keys: string[] }

export function settingsSections(definitions: Iterable<Definition>, overrides: readonly string[] = []): Section[] {
  const sections: Record<SettingsTab, string[]> = {
    graphics: graphicsTabFields,
    upscaling: upscalingTabFields,
    nvidia: nvidiaFields,
    amd: amdFields,
    intel: intelFields,
    quality: worldFields,
    effects: postfxFields,
    keybinds: [...Object.keys(bindingDefaults), ...keybindGroups.flatMap(group => group.actions.map(action => action.key))],
    controller: [...dualsenseFields, ...stickFields],
    game: ['language', 'uiScale', 'theme', 'palette', 'version', 'rememberWindowState', 'desktopShortcut', ...overrides.map(id => 'runner-' + id), ...gameTabLaunchFields],
    folders: [...gameTabPathKeys, 'importSaves', 'driverProfile'],
    advanced: [...advancedEngineFields, ...advancedOverrideFields, 'shaderReplace'],
    experimental: [...definitions].filter(def => def.advanced).map(def => def.key),
  }
  return settingsTabs.map(tab => ({ ...tab, keys: sections[tab.id] }))
}

// Only When::Start settings must wait for another launch. When::Reset
// settings can also take effect when the game recreates its renderer.
export const startOnly = new Set([
  'resolution', 'hdr', 'depth_of_field', 'vignette', 'aim_vignette', 'dark_edges',
  'heat_haze', 'mapped_placement', 'reflection_quality', 'prompts',
])
