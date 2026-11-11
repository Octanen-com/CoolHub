import { ReactNode } from 'react'

export function Sparkline({ values, min, max }: { values: number[] | undefined; min?: number; max?: number }) {
  if (!values || values.length < 2) return <svg className="spark" viewBox="0 0 100 30" />
  const lo = min ?? Math.min(...values) - 1
  const hi = max ?? Math.max(...values) + 1
  const span = hi - lo || 1
  const pts = values
    .map((v, i) => `${(i / (values.length - 1)) * 100},${30 - ((v - lo) / span) * 28 - 1}`)
    .join(' ')
  return (
    <svg className="spark" viewBox="0 0 100 30" preserveAspectRatio="none" aria-hidden>
      <polyline points={pts} fill="none" stroke="currentColor" strokeWidth="1.5" vectorEffect="non-scaling-stroke" />
    </svg>
  )
}

/** Temperature colour: cool → warm → hot. */
export function heat(t: number | undefined, warm = 60, hot = 80): string {
  if (t === undefined) return 'var(--muted)'
  if (t >= hot) return 'var(--hot)'
  if (t >= warm) return 'var(--warm)'
  return 'var(--cool)'
}

export function Card({ title, icon, children, className = '' }: { title: string; icon?: string; children: ReactNode; className?: string }) {
  return (
    <section className={`card ${className}`}>
      <header className="card-title">
        {icon && <span className="card-icon">{icon}</span>}
        {title}
      </header>
      {children}
    </section>
  )
}

export function Stat({ label, value, unit, color }: { label: string; value: number | undefined; unit: string; color?: string }) {
  return (
    <div className="stat">
      <div className="stat-value" style={{ color }}>
        {value === undefined ? '—' : Math.round(value)}
        <span className="stat-unit">{unit}</span>
      </div>
      <div className="stat-label">{label}</div>
    </div>
  )
}

export function Bar({ value, label }: { value: number | undefined; label: string }) {
  const v = Math.max(0, Math.min(100, value ?? 0))
  return (
    <div className="bar">
      <div className="bar-head">
        <span>{label}</span>
        <span>{value === undefined ? '—' : `${Math.round(v)}%`}</span>
      </div>
      <div className="bar-track">
        <div className="bar-fill" style={{ width: `${v}%` }} />
      </div>
    </div>
  )
}
