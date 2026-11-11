import { open } from '@tauri-apps/plugin-dialog'
import { useEffect, useState } from 'react'
import { Crop, findKraken, lcd, LcdConfig } from '../api'
import { CropEditor } from '../components/CropEditor'
import { Card } from '../components/Widgets'
import { Live } from '../useStatus'

const MODES: { id: LcdConfig['mode']; title: string; blurb: string }[] = [
  { id: 'overlay', title: 'GIF + temps', blurb: 'Your GIF with live CPU / GPU temps on top. Needs Coolhub running.' },
  { id: 'image', title: 'GIF / image', blurb: 'Just your GIF or picture.' },
  { id: 'temp', title: 'One temperature', blurb: 'A big number for one sensor, drawn by CoolerControl.' },
  { id: 'liquid', title: 'Liquid (default)', blurb: 'The Kraken’s own liquid temperature screen.' },
]

const DEFAULT: LcdConfig = {
  mode: 'liquid',
  brightness: 80,
  orientation: 0,
  mount_rotation: 0,
  temp_source: null,
  image: null,
  show_cpu: true,
  show_gpu: true,
  show_liquid: false,
  interval_secs: 5,
  accent: 'c4b5fd',
  position: 'center',
  layout: 'stacked',
  size: 'medium',
  dim: 'shadow',
  number_color: 'ffffff',
  show_labels: true,
  smooth: true,
  crop: null,
}

function Choice<T extends string>({ label, value, options, onChange }: {
  label: string
  value: T
  options: [T, string][]
  onChange: (v: T) => void
}) {
  return (
    <div className="row">
      <span className="muted small choice-label">{label}</span>
      {options.map(([v, text]) => (
        <button key={v} className={`chip ${value === v ? 'on' : ''}`} onClick={() => onChange(v)}>
          {text}
        </button>
      ))}
    </div>
  )
}

export function Lcd({ live }: { live: Live }) {
  const [cfg, setCfg] = useState<LcdConfig>(DEFAULT)
  const [saved, setSaved] = useState<LcdConfig | null>(null)
  const [preview, setPreview] = useState<string | null>(null)
  const [dialog, setDialog] = useState<CropDialogState | null>(null)
  const [rendering, setRendering] = useState(false)
  const [busy, setBusy] = useState(false)
  const [msg, setMsg] = useState<string | null>(null)

  useEffect(() => {
    lcd.get().then((c) => {
      const full = { ...DEFAULT, ...c }
      setCfg(full)
      setSaved(full)
    })
  }, [])

  // Re-render the preview when anything visual changes.
  useEffect(() => {
    if (!cfg.image || (cfg.mode !== 'image' && cfg.mode !== 'overlay')) {
      setPreview(null)
      return
    }
    const t = setTimeout(() => {
      setRendering(true)
      lcd
        .preview(cfg)
        .then(setPreview)
        .catch((e) => setMsg(String(e)))
        .finally(() => setRendering(false))
    }, 400)
    return () => clearTimeout(t)
  }, [cfg.image, cfg.mode, cfg.show_cpu, cfg.show_gpu, cfg.show_liquid, cfg.accent, cfg.position, cfg.layout, cfg.size, cfg.dim, cfg.number_color, cfg.show_labels, cfg.smooth, JSON.stringify(cfg.crop)])

  const set = (patch: Partial<LcdConfig>) => setCfg((c) => ({ ...c, ...patch }))

  const pick = async () => {
    const path = await open({
      multiple: false,
      filters: [{ name: 'GIF or image', extensions: ['gif', 'png', 'jpg', 'jpeg'] }],
    })
    if (typeof path !== 'string') return
    try {
      // The new file only replaces the current one when the crop dialog says Done.
      const stored = await lcd.storeImage(path)
      setDialog({ image: stored, crop: null, isNew: true })
    } catch (e) {
      setMsg(String(e))
    }
  }

  const closeDialog = (done: boolean) => {
    if (!dialog) return
    if (done) set({ image: dialog.image, crop: dialog.crop })
    else if (dialog.isNew) lcd.discardImage(dialog.image).catch(() => {})
    setDialog(null)
  }

  const apply = async () => {
    setBusy(true)
    setMsg(null)
    try {
      await lcd.apply(cfg)
      setSaved(cfg)
      setMsg(
        cfg.mode === 'overlay'
          ? `Live overlay running — temps refresh every ${cfg.interval_secs} s while they change.`
          : 'Sent to the Kraken.',
      )
    } catch (e) {
      setMsg(String(e))
    } finally {
      setBusy(false)
    }
  }

  // Temperature choices for the "One temperature" mode.
  const sources = live.devices
    .filter((d) => ['CPU', 'GPU', 'Liquidctl'].includes(d.type))
    .flatMap((d) =>
      Object.entries(d.info.temps).map(([name, info]) => ({
        key: `${d.uid}|${name}`,
        label: `${d.type === 'Liquidctl' ? 'Kraken' : d.type} · ${info.label || name}`,
        source: { device_uid: d.uid, temp_name: name },
      })),
    )
  const kraken = findKraken(live.devices)
  const dirty = JSON.stringify(cfg) !== JSON.stringify(saved)
  const needsImage = cfg.mode === 'image' || cfg.mode === 'overlay'

  return (
    <div className="lcd-layout">
      {dialog && (
        <CropDialog
          state={dialog}
          onCrop={(crop) => setDialog((d) => (d ? { ...d, crop } : d))}
          onClose={closeDialog}
        />
      )}
      <div className="stack">
        <div className="mode-grid">
          {MODES.map((m) => (
            <button key={m.id} className={`preset ${cfg.mode === m.id ? 'active' : ''}`} onClick={() => set({ mode: m.id })}>
              <span className="preset-name">{m.title}</span>
              <span className="preset-blurb">{m.blurb}</span>
            </button>
          ))}
        </div>

        {needsImage && (
          <Card title="Background" icon="▣">
            <div className="row between">
              <span className="muted">
                {cfg.image ? (cfg.image.toLowerCase().endsWith('.gif') ? 'Your GIF' : 'Your image') : 'No file picked yet.'}
                {cfg.image && (cfg.crop ? ' · custom crop' : ' · centered')}
              </span>
              <div className="row">
                {cfg.image && (
                  <button className="ghost" onClick={() => setDialog({ image: cfg.image!, crop: cfg.crop, isNew: false })}>
                    Adjust crop…
                  </button>
                )}
                <button className="ghost" onClick={pick}>{cfg.image ? 'Change…' : 'Pick GIF or image…'}</button>
              </div>
            </div>
            <p className="muted small">Long GIFs are trimmed to 40 frames.</p>
            {cfg.mode === 'overlay' && (
              <label className="toggle small">
                <input type="checkbox" checked={!cfg.smooth} onChange={(e) => set({ smooth: !e.target.checked })} />
                Fit in the Kraken’s fast memory (fewer frames — only if CoolerControl warns about LCD flicker)
              </label>
            )}
          </Card>
        )}

        {cfg.mode === 'overlay' && (
          <Card title="Temperatures" icon="◧">
            <div className="row">
              {(['show_cpu', 'show_gpu', 'show_liquid'] as const).map((k) => (
                <label key={k} className="toggle">
                  <input type="checkbox" checked={cfg[k]} onChange={(e) => set({ [k]: e.target.checked })} />
                  {k === 'show_cpu' ? 'CPU' : k === 'show_gpu' ? 'GPU' : 'Liquid'}
                </label>
              ))}
            </div>
            <Choice label="Position" value={cfg.position} onChange={(v) => set({ position: v })}
              options={[['top', 'Top'], ['center', 'Center'], ['bottom', 'Bottom']]} />
            <Choice label="Arrange" value={cfg.layout} onChange={(v) => set({ layout: v })}
              options={[['stacked', 'Stacked'], ['row', 'Side by side']]} />
            <Choice label="Size" value={cfg.size} onChange={(v) => set({ size: v })}
              options={[['small', 'Small'], ['medium', 'Medium'], ['large', 'Large']]} />
            <Choice label="Background" value={cfg.dim} onChange={(v) => set({ dim: v })}
              options={[['none', 'None'], ['shadow', 'Shadow only'], ['soft', 'Soft box'], ['strong', 'Dark box']]} />
            <div className="row">
              <span className="muted small choice-label">Colors</span>
              <label className="toggle small">
                Numbers
                <input type="color" className="swatch" value={`#${cfg.number_color}`} onChange={(e) => set({ number_color: e.target.value.slice(1) })} />
              </label>
              <label className="toggle small">
                Labels
                <input type="color" className="swatch" value={`#${cfg.accent}`} onChange={(e) => set({ accent: e.target.value.slice(1) })} />
              </label>
              <label className="toggle small">
                <input type="checkbox" checked={cfg.show_labels} onChange={(e) => set({ show_labels: e.target.checked })} />
                Show labels
              </label>
            </div>
            <label className="slider">
              <span>Refresh every {cfg.interval_secs} s</span>
              <input type="range" min={3} max={30} value={cfg.interval_secs} onChange={(e) => set({ interval_secs: +e.target.value })} />
            </label>
            <p className="muted small">Each refresh re-sends the GIF (about 1.5 s), and only when a shown number changes.</p>
          </Card>
        )}

        {cfg.mode === 'temp' && (
          <Card title="Sensor" icon="◧">
            <select
              className="select"
              value={cfg.temp_source ? `${cfg.temp_source.device_uid}|${cfg.temp_source.temp_name}` : ''}
              onChange={(e) => set({ temp_source: sources.find((s) => s.key === e.target.value)?.source ?? null })}
            >
              <option value="" disabled>Choose a temperature…</option>
              {sources.map((s) => (
                <option key={s.key} value={s.key}>{s.label}</option>
              ))}
            </select>
          </Card>
        )}

        <Card title="Display" icon="◎">
          <label className="slider">
            <span>Brightness {cfg.brightness}%</span>
            <input type="range" min={0} max={100} step={5} value={cfg.brightness} onChange={(e) => set({ brightness: +e.target.value })} />
          </label>
          <div className="row">
            <span className="muted small">Rotation</span>
            {([0, 90, 180, 270] as const).map((o) => (
              <button key={o} className={`chip ${cfg.orientation === o ? 'on' : ''}`} onClick={() => set({ orientation: o })}>
                {o === 0 ? 'Upright' : `${o}°`}
              </button>
            ))}
          </div>
          <details className="calibrate" open={cfg.mount_rotation === 0 && saved?.mount_rotation === 0}>
            <summary>Mount correction: {cfg.mount_rotation}°</summary>
            <p className="muted small">
              If the screen looks turned on your Kraken while Rotation is “Upright”, your pump head is mounted sideways.
              Pick the correction that makes it upright, then press Apply. You only need to do this once.
            </p>
            <div className="row">
              {([0, 90, 180, 270] as const).map((o) => (
                <button key={o} className={`chip ${cfg.mount_rotation === o ? 'on' : ''}`} onClick={() => set({ mount_rotation: o })}>
                  {o}°
                </button>
              ))}
            </div>
          </details>
        </Card>

        {msg && <div className="notice">{msg}</div>}
        <div className="row" style={{ justifyContent: 'flex-end' }}>
          <button className="primary" disabled={busy || !kraken || (needsImage && !cfg.image)} onClick={apply}>
            {busy ? 'Sending…' : dirty ? 'Apply to Kraken' : 'Re-send to Kraken'}
          </button>
        </div>
      </div>

      <div className="lcd-preview-col">
        <div className="lcd-bezel">
          <div className="lcd-screen" style={{ transform: `rotate(${cfg.orientation}deg)`, filter: `brightness(${0.35 + cfg.brightness / 154})` }}>
            {preview ? (
              <img src={preview} alt="LCD preview" />
            ) : (
              <div className="lcd-fallback">
                <span className="lcd-big">
                  {cfg.mode === 'temp' && cfg.temp_source
                    ? Math.round(live.status[cfg.temp_source.device_uid]?.temps?.find((t) => t.name === cfg.temp_source!.temp_name)?.temp ?? 0)
                    : Math.round(live.status[kraken?.uid ?? '']?.temps?.find((t) => t.name === 'liquid')?.temp ?? 0)}
                  °
                </span>
                <span className="lcd-small">{cfg.mode === 'temp' ? 'TEMP' : 'LIQUID'}</span>
              </div>
            )}
          </div>
        </div>
        <p className="muted small center">{rendering ? 'Rendering preview…' : 'Preview'}</p>
      </div>
    </div>
  )
}

interface CropDialogState {
  image: string
  crop: Crop | null
  isNew: boolean
}

function CropDialog({ state, onCrop, onClose }: {
  state: CropDialogState
  onCrop: (c: Crop) => void
  onClose: (done: boolean) => void
}) {
  const [src, setSrc] = useState<string | null>(null)
  const [err, setErr] = useState<string | null>(null)

  useEffect(() => {
    lcd.source(state.image).then(setSrc).catch((e) => setErr(String(e)))
  }, [state.image])

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose(false)
      if (e.key === 'Enter') onClose(true)
    }
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  }, [onClose])

  return (
    <div className="modal-backdrop" onPointerDown={(e) => e.target === e.currentTarget && onClose(false)}>
      <div className="modal" role="dialog" aria-label="Place the circle">
        <header className="modal-head">
          <h2>{state.isNew ? 'Place your new GIF' : 'Adjust crop'}</h2>
          <span className="muted small">Only what's inside the circle shows on the Kraken.</span>
        </header>
        {err ? <div className="notice bad">{err}</div> : src ? (
          <CropEditor src={src} crop={state.crop} onChange={onCrop} />
        ) : (
          <div className="crop-stage" style={{ width: 720, height: 500 }}><span className="muted">Loading…</span></div>
        )}
        <footer className="row" style={{ justifyContent: 'flex-end' }}>
          <button className="ghost" onClick={() => onClose(false)}>
            {state.isNew ? 'Cancel — keep my current GIF' : 'Cancel'}
          </button>
          <button className="primary" disabled={!src} onClick={() => onClose(true)}>Done</button>
        </footer>
      </div>
    </div>
  )
}
