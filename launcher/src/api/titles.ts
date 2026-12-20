import { invoke } from '@tauri-apps/api/core'
import type { Config } from '../types'

export interface TitleDlc {
  id: string
  name: string
  contentDir: string
  enabled: boolean
  exists: boolean
}

export interface OverridePack {
  name: string
  path: string
  enabled: boolean
  files: number
}

export interface TitleInfo {
  id: string
  name: string
  primary: boolean
  executable: string
  gameDir: string
  gameExists: boolean
  saveDir: string
  saveSlots: number
  saveNewest: number
  modsDir: string
  modsCount: number
  overridesDir: string
  overrides: OverridePack[]
  enabledOverrides: number
  dlcDir: string
  dlc: TitleDlc[]
  enabledDlc: number
}

export interface TitleCatalog {
  registryPath: string
  titles: TitleInfo[]
}

export interface CompatCheck {
  id: string
  label: string
  status: 'ok' | 'warn' | 'error' | 'info' | string
  detail: string
}

export interface TitleCompatibility {
  id: string
  name: string
  primary: boolean
  status: 'ok' | 'warn' | 'error' | 'info' | string
  checks: CompatCheck[]
}

export interface CompatibilityReport {
  generated: number
  titles: TitleCompatibility[]
}

export const titleCatalog = (config: Config) =>
  invoke<TitleCatalog>('title_catalog', { config })

export const registerTitle = (
  config: Config,
  id: string,
  name: string,
  executable: string | null,
  gameDir: string | null,
) => invoke<TitleCatalog>('register_title', { config, id, name, executable, gameDir })

export const removeTitle = (config: Config, id: string) =>
  invoke<TitleCatalog>('remove_title', { config, id })

export const saveTitleDlc = (
  config: Config,
  titleId: string,
  id: string,
  name: string,
  contentDir: string | null,
  enabled: boolean | null = null,
) => invoke<TitleCatalog>('save_title_dlc', { config, titleId, id, name, contentDir, enabled })

export const toggleTitleDlc = (
  config: Config,
  titleId: string,
  id: string,
  enabled: boolean,
) => invoke<TitleCatalog>('toggle_title_dlc', { config, titleId, id, enabled })

export const removeTitleDlc = (config: Config, titleId: string, id: string) =>
  invoke<TitleCatalog>('remove_title_dlc', { config, titleId, id })

export const toggleOverridePack = (
  config: Config,
  titleId: string,
  name: string,
  enabled: boolean,
) => invoke<TitleCatalog>('toggle_override_pack', { config, titleId, name, enabled })

export const openTitleFolder = (config: Config, titleId: string, kind: string) =>
  invoke<void>('open_title_folder', { config, titleId, kind })

export const compatibilityReport = (config: Config) =>
  invoke<CompatibilityReport>('compatibility_report', { config })
