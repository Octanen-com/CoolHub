import { useEffect, useState } from 'react'
import { Accessory, ChannelLight, rgb, RGB_MODES, RGB_SPEEDS } from '../api'
import { Card } from '../components/Widgets'

const CHANNELS = ['led1', 'led2', 'led3']
const DEFAULT_COLORS = ['8b5cf6', '67e8f9', 'f472b6', 'fbbf24', '4ade80', 'f87171', 'ffffff', '3b82f6']

function blank(channel: string): ChannelLight {
  return { channel, mode: 'fixed', colors: ['8b5cf6'], speed: 'normal', backward: false }
}

/** Resize the color list to fit a mode's min/max. */
function fitColors(colors: string[], min: number, max: number): string[] {
  const out = colors.slice(0, max)
  while (out.length < min) out.push(DEFAULT_COLORS[out.length % DEFAULT_COLORS.length])
  return out
}

/** A CSS preview of the effect on a fan ring. */
function ringStyle(c: ChannelLight): React.CSSProperties {
  if (c.mode === 'off') return { background: '#222' }
  if (['spectrum-wave', 'rainbow-flow', 'super-rainbow', 'rainbow-pulse'].includes(c.mode))
    return { background: 'conic-gradient(#f87171, #fbbf24, #4ade80, #67e8f9, #8b5cf6, #f472b6, #f87171)' }
  const cols = c.colors.map((h) => `#${h}`)
  if (cols.length === 1) return { background: cols[0], boxShadow: `0 0 26px ${cols[0]}` }
  return { background: `conic-gradient(${[...cols, cols[0]].join(', ')})` }
}

export function Lighting() {
  const [sync, setSync] = useState(false)
  const [lights, setLights] = useState<Record<string, ChannelLight>>(
    Object.fromEntries([...CHANNELS, 'sync'].map((c) => [c, blank(c)])),
  )
  const [accessories, setAccessories] = useState<Accessory[]>([])
  const [busy, setBusy] = useState(false)
  const [msg, setMsg] = useState<string | null>(null)

  useEffect(() => {
    rgb.get().then((cfg) => {
      if (cfg.channels.length === 0) return
      const next = { ...lights }
      for (const c of cfg.channels) next[c.channel] = c
      setLights(next)
      setSync(cfg.channels.some((c) => c.channel === 'sync'))
    })
    rgb.init().then(setAccessories).catch((e) => setMsg(String(e)))
  }, [])

  const update = (ch: string, patch: Partial<ChannelLight>) => {
    setLights((l) => {
      const merged = { ...l[ch], ...patch }
      const spec = RGB_MODES.find((m) => m[0] === merged.mode)!
      merged.colors = fitColors(merged.colors, spec[2], spec[3])
      return { ...l, [ch]: merged }
    })
  }

  const apply = async () => {
    setBusy(true)
    setMsg(null)
    try {
      const channels = sync ? [lights.sync] : CHANNELS.map((c) => lights[c])
      await rgb.apply({ channels })
      setMsg('Lighting applied and saved. Coolhub re-applies it after every boot.')
    } catch (e) {
      setMsg(String(e))
    } finally {
      setBusy(false)
    }
  }

  const shown = sync ? ['sync'] : CHANNELS

  return (
    <div className="stack">
      <div className="row between">
        <p className="muted">
          NZXT 2023 RGB Controller — {accessories.length ? accessories.map((a) => a.name).join(', ') : 'detecting…'}.
        </p>
        <label className="toggle">
          <input type="checkbox" checked={sync} onChange={(e) => setSync(e.target.checked)} />
          Same effect on all fans
        </label>
      </div>
      {msg && <div className="notice">{msg}</div>}
      {shown.map((ch, i) => {
        const c = lights[ch]
        const spec = RGB_MODES.find((m) => m[0] === c.mode)!
        const name = ch === 'sync' ? 'All fans' : `${accessories.find((a) => a.channel === ch)?.name ?? 'Channel'} ${i + 1}`
        return (
          <Card key={ch} title={name} icon="✦">
            <div className="light-row">
              <div className="ring" style={ringStyle(c)}>
                <div className="ring-hole" />
              </div>
              <div className="light-controls">
                <div className="chips">
                  {RGB_MODES.map(([id, label]) => (
                    <button key={id} className={`chip ${c.mode === id ? 'on' : ''}`} onClick={() => update(ch, { mode: id })}>
                      {label}
                    </button>
                  ))}
                </div>
                {spec[3] > 0 && (
                  <div className="row">
                    <span className="muted small">Colors</span>
                    {c.colors.map((h, j) => (
                      <input
                        key={j}
                        type="color"
                        className="swatch"
                        value={`#${h}`}
                        onChange={(e) => {
                          const colors = [...c.colors]
                          colors[j] = e.target.value.slice(1)
                          update(ch, { colors })
                        }}
                      />
                    ))}
                    {c.colors.length < spec[3] && (
                      <button className="ghost small" onClick={() => update(ch, { colors: [...c.colors, DEFAULT_COLORS[c.colors.length % 8]] })}>
                        + color
                      </button>
                    )}
                    {c.colors.length > spec[2] && (
                      <button className="ghost small" onClick={() => update(ch, { colors: c.colors.slice(0, -1) })}>
                        − color
                      </button>
                    )}
                  </div>
                )}
                {spec[4] && (
                  <div className="row">
                    <span className="muted small">Speed</span>
                    {RGB_SPEEDS.map((s) => (
                      <button key={s} className={`chip ${c.speed === s ? 'on' : ''}`} onClick={() => update(ch, { speed: s })}>
                        {s}
                      </button>
                    ))}
                    <label className="toggle small">
                      <input type="checkbox" checked={c.backward} onChange={(e) => update(ch, { backward: e.target.checked })} />
                      Reverse
                    </label>
                  </div>
                )}
              </div>
            </div>
          </Card>
        )
      })}
      <div className="row" style={{ justifyContent: 'flex-end' }}>
        <button className="primary" disabled={busy} onClick={apply}>
          {busy ? 'Applying…' : 'Apply lighting'}
        </button>
      </div>
    </div>
  )
}
