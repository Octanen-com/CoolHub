import { useEffect, useState } from 'react'
import { api, Mode, PRESETS, setUpPresets, syncTray } from '../api'

export function Presets({ onChanged }: { onChanged: () => void }) {
  const [modes, setModes] = useState<Mode[]>([])
  const [active, setActive] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [log, setLog] = useState<string[]>([])

  const load = async () => {
    const [m, a] = await Promise.all([api.modes(), api.activeMode()])
    setModes(m)
    setActive(a)
    await syncTray(m, a)
  }

  useEffect(() => {
    load().catch((e) => setLog([String(e)]))
  }, [])

  const activate = async (uid: string) => {
    setBusy(true)
    try {
      await api.activateMode(uid)
      await load()
      onChanged()
    } catch (e) {
      setLog([String(e)])
    } finally {
      setBusy(false)
    }
  }

  const setup = async () => {
    setBusy(true)
    setLog([])
    try {
      await setUpPresets((m) => setLog((l) => [...l, m]))
      await load()
      onChanged()
    } catch (e) {
      setLog((l) => [...l, String(e)])
    } finally {
      setBusy(false)
    }
  }

  const missing = PRESETS.filter((p) => !modes.some((m) => m.name === p.name))

  return (
    <div className="stack">
      <p className="muted">
        Presets switch the pump and radiator fan curves together. You can also switch them from the tray icon.
        Editing a curve on the Cooling page changes the active preset.
      </p>
      <div className="preset-grid">
        {PRESETS.map((p) => {
          const mode = modes.find((m) => m.name === p.name)
          const isActive = mode && mode.uid === active
          return (
            <button
              key={p.name}
              className={`preset ${isActive ? 'active' : ''}`}
              disabled={!mode || busy}
              onClick={() => mode && activate(mode.uid)}
            >
              <span className="preset-name">{p.name}</span>
              <span className="preset-blurb">{p.blurb}</span>
              <span className="preset-meta">
                Pump {p.pump[0][1]}–100% · Fans {p.fan[0][1]}–100%
              </span>
              {isActive && <span className="pill on">Active</span>}
            </button>
          )
        })}
      </div>
      {missing.length > 0 && (
        <div className="notice">
          <div className="row between">
            <span>
              {missing.length === PRESETS.length ? 'Presets aren’t set up yet.' : `Missing: ${missing.map((m) => m.name).join(', ')}.`}{' '}
              This creates them in CoolerControl and switches to Balanced.
            </span>
            <button className="primary" disabled={busy} onClick={setup}>
              Set up presets
            </button>
          </div>
        </div>
      )}
      {log.length > 0 && (
        <ul className="log">
          {log.map((l, i) => (
            <li key={i}>{l}</li>
          ))}
        </ul>
      )}
    </div>
  )
}
