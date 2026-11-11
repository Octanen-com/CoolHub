import { GpuHealth, LOAD_THRESHOLD, LoadStats } from '../useGpuHealth'
import { Card } from './Widgets'

/** Core → hotspot gap: healthy cards are usually 10–20 °C apart under load. */
function gapColor(gap: number | undefined) {
  if (gap === undefined) return 'var(--muted)'
  if (gap > 25) return 'var(--hot)'
  if (gap >= 20) return 'var(--warm)'
  return 'var(--good)'
}

function gapWord(gap: number) {
  if (gap > 25) return 'High — worn paste or hot case air'
  if (gap >= 20) return 'Worth watching'
  return 'Healthy'
}

function minutes(s: number) {
  return s < 60 ? `${s} s` : `${Math.floor(s / 60)} min`
}

function Delta({ now, before, unit, lowerIsBetter = true }: { now: number; before: number; unit: string; lowerIsBetter?: boolean }) {
  const d = now - before
  if (Math.abs(d) < 0.5) return <span className="muted">±0</span>
  const better = lowerIsBetter ? d < 0 : d > 0
  return (
    <span style={{ color: better ? 'var(--good)' : 'var(--hot)' }}>
      {d > 0 ? '+' : '−'}
      {Math.abs(d).toFixed(0)} {unit}
    </span>
  )
}

function Row({ label, now, before, unit }: { label: string; now?: number; before?: number; unit: string }) {
  return (
    <>
      <span>{label}</span>
      <b>{now === undefined ? '—' : `${now.toFixed(0)} ${unit}`}</b>
      <b className="muted">{before === undefined ? '' : `${before.toFixed(0)} ${unit}`}</b>
      <b>{now !== undefined && before !== undefined ? <Delta now={now} before={before} unit={unit} lowerIsBetter={unit !== 'W'} /> : ''}</b>
    </>
  )
}

export function GpuHealthCard({ health }: { health: GpuHealth }) {
  const { core, hotspot, load, session, baseline } = health
  const gap = core !== undefined && hotspot !== undefined ? hotspot - core : undefined
  const enough = session !== null && session.seconds >= 300 // 5 min under load
  const s: Partial<LoadStats> = session ?? {}
  const b: Partial<LoadStats> = baseline ?? {}

  return (
    <Card title="GPU health" icon="♥">
      <div className="hero">
        <div className="stat">
          <div className="stat-value" style={{ color: gapColor(gap) }}>
            {gap === undefined ? '—' : Math.round(gap)}
            <span className="stat-unit">°C</span>
          </div>
          <div className="stat-label">Hotspot − core now</div>
        </div>
        <p className="muted small" style={{ flex: 1 }}>
          {(load ?? 0) >= LOAD_THRESHOLD
            ? `Under load — recording (${minutes(session?.seconds ?? 0)} so far).`
            : `Recording starts when GPU load is above ${LOAD_THRESHOLD}%. At idle the gap says little.`}
          {session && session.seconds >= 30 && (
            <>
              {' '}
              Average under load: <b style={{ color: gapColor(session.avgGap) }}>{session.avgGap.toFixed(0)} °C — {gapWord(session.avgGap)}</b>.
            </>
          )}
        </p>
      </div>

      <div className="health-grid">
        <span />
        <span className="muted small">This session</span>
        <span className="muted small">{baseline ? `Before (${new Date(baseline.savedAt).toLocaleDateString()})` : ''}</span>
        <span className="muted small">{baseline ? 'Change' : ''}</span>
        <Row label="Avg gap" now={s.avgGap} before={b.avgGap} unit="°C" />
        <Row label="Avg core" now={s.avgCore} before={b.avgCore} unit="°C" />
        <Row label="Avg hotspot" now={s.avgHotspot} before={b.avgHotspot} unit="°C" />
        <Row label="Max hotspot" now={s.maxHotspot} before={b.maxHotspot} unit="°C" />
        <Row label="Avg power" now={s.avgPower} before={b.avgPower} unit="W" />
      </div>

      <div className="row between">
        <span className="muted small">
          {baseline
            ? 'Compare after the same game for a similar time, at similar power.'
            : enough
              ? 'Save this as your "before" numbers, then compare after the repaste.'
              : 'Play for 5+ minutes to get reliable "before" numbers.'}
        </span>
        <div className="row">
          {session && <button className="ghost small" onClick={health.resetSession}>Reset session</button>}
          {baseline && <button className="ghost small" onClick={health.clearBaseline}>Clear "before"</button>}
          <button className="ghost small" disabled={!enough} onClick={health.saveBaseline}>
            {baseline ? 'Replace "before"' : 'Save as "before"'}
          </button>
        </div>
      </div>
    </Card>
  )
}
