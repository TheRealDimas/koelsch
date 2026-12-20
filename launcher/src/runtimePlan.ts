import type { Hardware, Package } from './types'

const BATTLEMAGE_DEVICES = new Set([0xE202, 0xE209, 0xE20B, 0xE20C, 0xE20D, 0xE210, 0xE211, 0xE212, 0xE216, 0xE220, 0xE221, 0xE222, 0xE223])

/** Matches the runtime g_isIntelArcGpu rule; Intel UHD/Iris iGPUs are not Arc. */
export function isIntelArc(gpu?: Hardware): boolean {
  if (gpu?.arch === 'arc') return true
  const id = gpu?.deviceId
  if (id != null && ((id >= 0x5690 && id <= 0x56c2) || BATTLEMAGE_DEVICES.has(id))) return true
  const name = (gpu?.gpu ?? '').trim().toLowerCase()
  return name.includes('battlemage') || name.includes('alchemist') ||
    (name.includes('intel') && name.includes('arc')) ||
    name.includes('arc a') || name.includes('arc b') || name.includes('arc pro')
}

export function vendor(gpu?: Hardware): 'nvidia' | 'amd' | 'intel' | 'unknown' {
  switch (gpu?.vendorId) {
    case 0x10de: return 'nvidia'
    case 0x1002: return 'amd'
    case 0x8086: return isIntelArc(gpu) ? 'intel' : 'unknown'
  }
  const name = gpu?.gpu ?? ''
  if (/nvidia|geforce|rtx|gtx/i.test(name)) return 'nvidia'
  if (/amd|radeon/i.test(name)) return 'amd'
  if (isIntelArc(gpu)) return 'intel'
  return 'unknown'
}

interface Selection {
  upscaler: string
  generator: string
  generation: string
  rr: string
  int8: boolean
  unlocker: boolean
  frameWarp?: string
}

export function runtimePlan(packages: Package[], gpu: Hardware | undefined, selected: Selection, agility = true) {
  if (!agility) packages = packages.filter(pkg => pkg.id !== 'agility')
  const target = vendor(gpu)
  const rtx = target === 'nvidia'
  const intel = target === 'intel'
  const automatic = rtx ? 'dlss' : intel ? 'xess' : 'fsr'
  const provider = (value: string) =>
    value === 'default' || (!rtx && value === 'dlss') ? automatic : value
  const up = provider(selected.upscaler)
  const fg = provider(selected.generator)
  const wanted = new Set(agility ? ['agility', 'sdl'] : ['sdl'])
  if (up !== 'off') wanted.add(up)
  if (up === 'dlss') {
    if (selected.rr === 'on') wanted.add('dlss-rr')
    if (selected.int8) wanted.add('dlss-int8')
  }
  if (rtx && selected.frameWarp === 'on') wanted.add('dlss-latewarp')
  if (target === 'amd') {
    wanted.add('amd-fidelityfx')
    wanted.add('amd-antilag2')
    wanted.add('amd-ags-rgd')
  }
  if (intel) {
    wanted.add('xess')
    wanted.add('intel-igcl')
  }
  if (!['default', 'off'].includes(selected.generation)) {
    wanted.add(fg)
    if (fg === 'dlss') {
      wanted.add('streamline')
      if (selected.unlocker) wanted.add('mfg')
    }
  }
  const recommended = packages.filter(pkg => wanted.has(pkg.id))
  const optional = packages.filter(pkg => !wanted.has(pkg.id))
  const pending = recommended.filter(pkg => pkg.status !== 'Verified')
  return { recommended, optional, pending, verified: recommended.length - pending.length }
}
