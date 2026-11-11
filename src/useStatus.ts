import { useEffect, useRef, useState } from 'react'
import { api, Device, StatusSample } from './api'

const HISTORY = 120 // samples (~2 minutes at 1 s)

export interface Live {
  devices: Device[]
  status: Record<string, StatusSample>
  history: Record<string, number[]> // key -> recent values
  error: string | null
}

export function key(deviceUid: string, name: string) {
  return `${deviceUid}:${name}`
}

/** Polls CoolerControl once a second and keeps a short history for sparklines. */
export function useLive(): Live {
  const [live, setLive] = useState<Live>({ devices: [], status: {}, history: {}, error: null })
  const history = useRef<Record<string, number[]>>({})

  useEffect(() => {
    let stop = false
    let devices: Device[] = []

    const push = (k: string, v: number) => {
      const h = history.current[k] ?? (history.current[k] = [])
      h.push(v)
      if (h.length > HISTORY) h.shift()
    }

    const tick = async () => {
      try {
        if (devices.length === 0) devices = await api.devices()
        const status = await api.status()
        for (const [uid, s] of Object.entries(status)) {
          for (const t of s.temps ?? []) push(key(uid, t.name), t.temp)
          for (const c of s.channels ?? []) {
            if (c.duty !== undefined) push(key(uid, c.name + ':duty'), c.duty)
            if (c.rpm !== undefined) push(key(uid, c.name + ':rpm'), c.rpm)
          }
        }
        if (!stop) setLive({ devices, status, history: { ...history.current }, error: null })
      } catch (e) {
        devices = []
        const msg = e instanceof Error ? `Coolhub error: ${e.message}` : String(e)
        if (!stop) setLive((l) => ({ ...l, error: msg }))
      }
    }

    tick()
    const id = setInterval(tick, 1000)
    return () => {
      stop = true
      clearInterval(id)
    }
  }, [])

  return live
}

export function temp(live: Live, uid: string | undefined, name: string): number | undefined {
  if (!uid) return undefined
  return live.status[uid]?.temps?.find((t) => t.name === name)?.temp
}

export function channel(live: Live, uid: string | undefined, name: string) {
  if (!uid) return undefined
  return live.status[uid]?.channels?.find((c) => c.name === name)
}
