import { invoke } from '@tauri-apps/api/core'

// ---------- CoolerControl data shapes (subset Coolhub uses) ----------

export type Point = [number, number] // [temp °C, duty %]

export interface TempInfo { label: string; number: number }
export interface SpeedOptions { min_duty: number; max_duty: number; fixed_enabled: boolean }
export interface ChannelInfo {
  label: string | null
  speed_options: SpeedOptions | null
  lcd_info: { screen_width: number; screen_height: number; gif_supported: boolean } | null
}
export interface Device {
  uid: string
  name: string
  type: string
  info: { channels: Record<string, ChannelInfo>; temps: Record<string, TempInfo> }
}
export interface StatusSample {
  timestamp: string
  temps?: { name: string; temp: number }[]
  channels?: { name: string; rpm?: number; duty?: number; freq?: number; watts?: number }[]
}
export interface TempSource { temp_name: string; device_uid: string }
export interface Profile {
  uid: string
  name: string
  p_type: 'Default' | 'Fixed' | 'Graph' | 'Mix' | 'Overlay'
  function_uid: string
  speed_fixed?: number
  speed_profile?: Point[]
  temp_source?: TempSource
  member_profile_uids?: string[]
  offset_profile?: Point[]
}
export interface FunctionDef { uid: string; name: string }
export interface ChannelSetting { channel_name: string; profile_uid?: string | null }
export interface Mode { uid: string; name: string }

// ---------- transport ----------

export function cc<T = unknown>(method: string, path: string, body?: unknown): Promise<T> {
  return invoke<T>('cc', { method, path, body: body ?? null })
}

export const api = {
  devices: () => cc<{ devices: Device[] }>('GET', '/devices').then((r) => r.devices),
  status: () =>
    cc<{ devices: { uid: string; status_history: StatusSample[] }[] }>('POST', '/status', {}).then((r) => {
      const out: Record<string, StatusSample> = {}
      for (const d of r.devices) {
        const last = d.status_history[d.status_history.length - 1]
        if (last) out[d.uid] = last
      }
      return out
    }),
  profiles: () => cc<{ profiles: Profile[] }>('GET', '/profiles').then((r) => r.profiles),
  createProfile: (p: Profile) => cc('POST', '/profiles', p),
  updateProfile: (p: Profile) => cc('PUT', '/profiles', p),
  functions: () => cc<{ functions: FunctionDef[] }>('GET', '/functions').then((r) => r.functions),
  createFunction: (f: unknown) => cc('POST', '/functions', f),
  deviceSettings: (uid: string) =>
    cc<{ settings: ChannelSetting[] }>('GET', `/devices/${uid}/settings`).then((r) => r.settings),
  assignProfile: (deviceUid: string, channel: string, profileUid: string) =>
    cc('PUT', `/devices/${deviceUid}/settings/${channel}/profile`, { profile_uid: profileUid }),
  modes: () => cc<{ modes: Mode[] }>('GET', '/modes').then((r) => r.modes),
  createMode: (name: string) => cc<Mode>('POST', '/modes', { name }),
  activeMode: () =>
    cc<{ current_mode_uid: string | null }>('GET', '/modes-active').then((r) => r.current_mode_uid),
  activateMode: (uid: string) => cc('POST', `/modes-active/${uid}`),
}

export async function syncTray(modes: Mode[], active: string | null) {
  await invoke('set_tray_presets', {
    presets: modes.map((m) => ({ uid: m.uid, name: m.name })),
    active,
  })
}

// ---------- safety rules for curves ----------

/** Liquid-cooled pumps must never run slow enough to starve the CPU block. */
export const PUMP_MIN_DUTY = 50
/** Every curve must reach 100% at or before this temperature. */
export const FULL_SPEED_BY = 50

export function curveProblems(points: Point[], channel: string): string[] {
  const issues: string[] = []
  if (points.length < 2) issues.push('A curve needs at least two points.')
  const last = points[points.length - 1]
  if (last && last[1] < 100) issues.push('The last point must be 100%.')
  if (last && last[0] > FULL_SPEED_BY) issues.push(`Reach 100% at or below ${FULL_SPEED_BY} °C.`)
  if (channel === 'pump' && points.some((p) => p[1] < PUMP_MIN_DUTY))
    issues.push(`The pump must stay at ${PUMP_MIN_DUTY}% or more.`)
  for (let i = 1; i < points.length; i++) {
    if (points[i][0] <= points[i - 1][0]) issues.push('Temperatures must increase from left to right.')
    if (points[i][1] < points[i - 1][1]) issues.push('Speeds must not drop as temperature rises.')
  }
  return [...new Set(issues)]
}

// ---------- presets ----------

export const PRESETS: { name: string; blurb: string; pump: Point[]; fan: Point[] }[] = [
  {
    name: 'Silent',
    blurb: 'Lowest noise. Lets the liquid run a few degrees warmer.',
    pump: [[20, 50], [30, 55], [36, 65], [42, 85], [46, 100]],
    fan: [[20, 20], [32, 25], [36, 40], [40, 60], [44, 85], [47, 100]],
  },
  {
    name: 'Balanced',
    blurb: 'Quiet at idle, ramps up smoothly under load.',
    pump: [[20, 50], [30, 60], [35, 70], [40, 85], [45, 100]],
    fan: [[20, 25], [30, 30], [34, 45], [38, 65], [42, 85], [46, 100]],
  },
  {
    name: 'Performance',
    blurb: 'Coolest temperatures for gaming and rendering. Louder.',
    pump: [[20, 70], [30, 80], [35, 90], [38, 100]],
    fan: [[20, 40], [30, 50], [34, 65], [38, 85], [41, 100]],
  },
]

export const SMOOTH_FUNCTION_NAME = 'Coolhub Smooth'

export function uuid(): string {
  return crypto.randomUUID()
}

/** Find (or create) the Coolhub smoothing function so curves don't jump on short spikes. */
export async function ensureSmoothFunction(): Promise<string> {
  const existing = (await api.functions()).find((f) => f.name === SMOOTH_FUNCTION_NAME)
  if (existing) return existing.uid
  const uid = uuid()
  await api.createFunction({
    uid,
    name: SMOOTH_FUNCTION_NAME,
    f_type: 'Standard',
    duty_minimum: 2,
    duty_maximum: 20,
    step_size_min_decreasing: 0,
    step_size_max_decreasing: 0,
    threshold_hopping: true,
    bypass_min_at_extremes: false,
    deviance: 1.0,
    only_downward: false,
    response_delay: 3,
  })
  return uid
}

export function findKraken(devices: Device[]): Device | undefined {
  return devices.find((d) => d.name.includes('Kraken'))
}

/**
 * Create Silent / Balanced / Performance as CoolerControl modes.
 * Each mode is a snapshot of the Kraken pump + fan curves. Ends on Balanced.
 */
export async function setUpPresets(onStep: (msg: string) => void): Promise<void> {
  const devices = await api.devices()
  const kraken = findKraken(devices)
  if (!kraken) throw new Error('Kraken not found in CoolerControl.')
  const liquid = Object.keys(kraken.info.temps).find((t) => t.toLowerCase().includes('liquid'))
  if (!liquid) throw new Error('The Kraken has no liquid temperature sensor.')
  const source = { temp_name: liquid, device_uid: kraken.uid }
  const fn = await ensureSmoothFunction()
  const existing = await api.modes()
  let balanced: string | undefined

  for (const preset of PRESETS) {
    const found = existing.find((m) => m.name === preset.name)
    if (found) {
      onStep(`${preset.name} already exists, skipping.`)
      if (preset.name === 'Balanced') balanced = found.uid
      continue
    }
    onStep(`Creating ${preset.name}…`)
    for (const [channel, curve] of [['pump', preset.pump], ['fan', preset.fan]] as const) {
      const profile: Profile = {
        uid: uuid(),
        name: `${preset.name} ${channel === 'pump' ? 'Pump' : 'Radiator Fans'}`,
        p_type: 'Graph',
        function_uid: fn,
        speed_profile: curve.map((p) => [...p] as Point),
        temp_source: source,
        member_profile_uids: [],
        offset_profile: [],
      }
      await api.createProfile(profile)
      await api.assignProfile(kraken.uid, channel, profile.uid)
    }
    const mode = await api.createMode(preset.name)
    if (preset.name === 'Balanced') balanced = mode.uid
  }
  if (balanced) {
    onStep('Switching to Balanced…')
    await api.activateMode(balanced)
  }
  onStep('Presets ready.')
}

// ---------- lighting (liquidctl) ----------

export interface ChannelLight {
  channel: string
  mode: string
  colors: string[] // rrggbb
  speed: string
  backward: boolean
}
export interface LightingConfig { channels: ChannelLight[] }
export interface Accessory { channel: string; name: string }

/** Mirrors rgb::MODES in the backend: [name, label, min colors, max colors, uses speed]. */
export const RGB_MODES: [string, string, number, number, boolean][] = [
  ['off', 'Off', 0, 0, false],
  ['fixed', 'Static', 1, 1, false],
  ['breathing', 'Breathing', 1, 8, true],
  ['fading', 'Fading', 2, 8, true],
  ['pulse', 'Pulse', 1, 1, true],
  ['alternating', 'Alternating', 2, 2, true],
  ['candle', 'Candle', 1, 1, false],
  ['starry-night', 'Starry night', 1, 1, true],
  ['spectrum-wave', 'Spectrum wave', 0, 0, true],
  ['rainbow-flow', 'Rainbow flow', 0, 0, true],
  ['super-rainbow', 'Super rainbow', 0, 0, true],
  ['rainbow-pulse', 'Rainbow pulse', 0, 0, true],
]
export const RGB_SPEEDS = ['slowest', 'slower', 'normal', 'faster', 'fastest']

export const rgb = {
  init: () => invoke<Accessory[]>('rgb_init'),
  get: () => invoke<LightingConfig>('rgb_get'),
  apply: (config: LightingConfig) => invoke('rgb_apply', { config }),
}

// ---------- Kraken LCD ----------

export interface Crop { x: number; y: number; size: number }

export interface LcdConfig {
  mode: 'liquid' | 'temp' | 'image' | 'overlay'
  brightness: number
  orientation: 0 | 90 | 180 | 270
  mount_rotation: 0 | 90 | 180 | 270
  temp_source: TempSource | null
  image: string | null
  show_cpu: boolean
  show_gpu: boolean
  show_liquid: boolean
  interval_secs: number
  accent: string
  position: 'top' | 'center' | 'bottom'
  layout: 'stacked' | 'row'
  size: 'small' | 'medium' | 'large'
  dim: 'none' | 'shadow' | 'soft' | 'strong'
  number_color: string
  show_labels: boolean
  smooth: boolean
  crop: Crop | null
}

export const lcd = {
  get: () => invoke<LcdConfig>('lcd_get'),
  storeImage: (path: string) => invoke<string>('lcd_store_image', { path }),
  source: (path: string) => invoke<string>('lcd_source', { path }),
  discardImage: (path: string) => invoke('lcd_discard_image', { path }),
  preview: (config: LcdConfig) => invoke<string>('lcd_preview', { config }),
  apply: (config: LcdConfig) => invoke('lcd_apply', { config }),
}
