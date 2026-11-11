import { useEffect, useRef, useState } from 'react'
import { channel, Live, temp } from './useStatus'

/** Only samples taken while the GPU is this busy count as "under load". */
export const LOAD_THRESHOLD = 80

export interface LoadStats {
  seconds: number
  avgGap: number
  avgCore: number
  avgHotspot: number
  avgPower: number
  maxHotspot: number
  maxGap: number
}

export interface Baseline extends LoadStats {
  savedAt: string // ISO date
}

export interface GpuHealth {
  core?: number
  hotspot?: number
  load?: number
  session: LoadStats | null
  baseline: Baseline | null
  saveBaseline: () => void
  clearBaseline: () => void
  resetSession: () => void
}

const KEY = 'coolhub.gpuBaseline'

function readBaseline(): Baseline | null {
  try {
    const raw = localStorage.getItem(KEY)
    return raw ? (JSON.parse(raw) as Baseline) : null
  } catch {
    return null
  }
}

interface Acc {
  n: number
  gap: number
  core: number
  hot: number
  power: number
  maxHot: number
  maxGap: number
}

const empty = (): Acc => ({ n: 0, gap: 0, core: 0, hot: 0, power: 0, maxHot: 0, maxGap: 0 })

/** Accumulates GPU core/hotspot under load for the whole time Coolhub runs. */
export function useGpuHealth(live: Live): GpuHealth {
  const acc = useRef<Acc>(empty())
  const [session, setSession] = useState<LoadStats | null>(null)
  const [baseline, setBaseline] = useState<Baseline | null>(readBaseline)

  const gpu = live.devices.find((d) => d.type === 'GPU')
  const core = temp(live, gpu?.uid, 'GPU Temp')
  const hotspot = temp(live, gpu?.uid, 'GPU Temp Hotspot')
  const load = channel(live, gpu?.uid, 'GPU Load')?.duty
  const power = channel(live, gpu?.uid, 'GPU Power')?.watts
  const stamp = gpu ? live.status[gpu.uid]?.timestamp : undefined

  useEffect(() => {
    if (core === undefined || hotspot === undefined || load === undefined || load < LOAD_THRESHOLD) return
    const a = acc.current
    const gap = hotspot - core
    a.n += 1
    a.gap += gap
    a.core += core
    a.hot += hotspot
    a.power += power ?? 0
    a.maxHot = Math.max(a.maxHot, hotspot)
    a.maxGap = Math.max(a.maxGap, gap)
    setSession({
      seconds: a.n, // one sample per second
      avgGap: a.gap / a.n,
      avgCore: a.core / a.n,
      avgHotspot: a.hot / a.n,
      avgPower: a.power / a.n,
      maxHotspot: a.maxHot,
      maxGap: a.maxGap,
    })
    // one sample per status update
  }, [stamp])

  return {
    core,
    hotspot,
    load,
    session,
    baseline,
    saveBaseline: () => {
      if (!session) return
      const b = { ...session, savedAt: new Date().toISOString() }
      try {
        localStorage.setItem(KEY, JSON.stringify(b))
      } catch {
        /* storage unavailable: keep it for this run only */
      }
      setBaseline(b)
    },
    clearBaseline: () => {
      try {
        localStorage.removeItem(KEY)
      } catch {
        /* ignore */
      }
      setBaseline(null)
    },
    resetSession: () => {
      acc.current = empty()
      setSession(null)
    },
  }
}
