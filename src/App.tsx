import { listen } from '@tauri-apps/api/event'
import { useEffect, useState } from 'react'
import { api, syncTray } from './api'
import { Cooling } from './pages/Cooling'
import { Dashboard } from './pages/Dashboard'
import { Lcd } from './pages/Lcd'
import { Lighting } from './pages/Lighting'
import { Presets } from './pages/Presets'
import { useGpuHealth } from './useGpuHealth'
import { useLive } from './useStatus'

type Page = 'dashboard' | 'cooling' | 'presets' | 'lighting' | 'lcd'

const NAV: { id: Page; label: string; icon: string; soon?: boolean }[] = [
  { id: 'dashboard', label: 'Dashboard', icon: '◫' },
  { id: 'cooling', label: 'Cooling', icon: '✣' },
  { id: 'presets', label: 'Presets', icon: '☰' },
  { id: 'lighting', label: 'Lighting', icon: '✦' },
  { id: 'lcd', label: 'LCD', icon: '◎' },
]

export default function App() {
  const live = useLive()
  const gpuHealth = useGpuHealth(live)
  const [page, setPage] = useState<Page>('dashboard')
  const [modeName, setModeName] = useState<string | null>(null)
  const [refresh, setRefresh] = useState(0)

  // Keep the header and tray in sync with the active preset.
  useEffect(() => {
    ;(async () => {
      try {
        const [modes, active] = await Promise.all([api.modes(), api.activeMode()])
        setModeName(modes.find((m) => m.uid === active)?.name ?? null)
        await syncTray(modes, active)
      } catch {
        /* shown by the connection banner */
      }
    })()
  }, [refresh])

  useEffect(() => {
    const un = listen<string | null>('preset-changed', () => setRefresh((r) => r + 1))
    return () => {
      un.then((f) => f())
    }
  }, [])

  return (
    <div className="app">
      <nav className="sidebar">
        <div className="brand">
          <span className="brand-mark">✣</span> Coolhub
        </div>
        {NAV.map((n) => (
          <button
            key={n.id}
            className={`nav ${page === n.id ? 'active' : ''}`}
            disabled={n.soon}
            onClick={() => setPage(n.id)}
          >
            <span className="nav-icon">{n.icon}</span>
            {n.label}
            {n.soon && <span className="soon">soon</span>}
          </button>
        ))}
        <div className="sidebar-foot">
          <span className={`dot ${live.error ? 'bad' : 'good'}`} />
          {live.error ? 'Not connected' : 'CoolerControl connected'}
        </div>
      </nav>
      <main className="content">
        <header className="topbar">
          <h1>{NAV.find((n) => n.id === page)?.label}</h1>
          {modeName && <span className="pill on">Preset: {modeName}</span>}
        </header>
        {live.error && (
          <div className="notice bad">
            {live.error.includes('not reachable')
              ? `Can't reach CoolerControl. Is the coolercontrold service running? (${live.error})`
              : live.error}
          </div>
        )}
        {page === 'dashboard' && <Dashboard live={live} gpuHealth={gpuHealth} />}
        {page === 'cooling' && <Cooling key={refresh} live={live} />}
        {page === 'presets' && <Presets onChanged={() => setRefresh((r) => r + 1)} />}
        {page === 'lighting' && <Lighting />}
        {page === 'lcd' && <Lcd live={live} />}
      </main>
    </div>
  )
}
