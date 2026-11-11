import { useCallback, useEffect, useState } from 'react'
import { api, curveProblems, findKraken, Point, Profile, PRESETS } from '../api'
import { CurveEditor } from '../components/CurveEditor'
import { Card } from '../components/Widgets'
import { channel as liveChannel, Live, temp } from '../useStatus'

const CHANNELS = [
  { id: 'pump', title: 'Pump', hint: 'Keeps liquid moving through the CPU block. Never below 50%.' },
  { id: 'fan', title: 'Radiator fans', hint: 'Pull heat out of the radiator. Can go very quiet at idle.' },
] as const

export function Cooling({ live }: { live: Live }) {
  const kraken = findKraken(live.devices)
  const [profiles, setProfiles] = useState<Record<string, Profile | null>>({})
  const [drafts, setDrafts] = useState<Record<string, Point[]>>({})
  const [msg, setMsg] = useState<string | null>(null)

  const load = useCallback(async () => {
    if (!kraken) return
    const [settings, all] = await Promise.all([api.deviceSettings(kraken.uid), api.profiles()])
    const next: Record<string, Profile | null> = {}
    const nextDrafts: Record<string, Point[]> = {}
    for (const c of CHANNELS) {
      const uid = settings.find((s) => s.channel_name === c.id)?.profile_uid
      const p = all.find((x) => x.uid === uid) ?? null
      next[c.id] = p
      if (p?.p_type === 'Graph' && p.speed_profile) nextDrafts[c.id] = p.speed_profile.map((x) => [...x] as Point)
    }
    setProfiles(next)
    setDrafts(nextDrafts)
  }, [kraken?.uid])

  useEffect(() => {
    load().catch((e) => setMsg(String(e)))
  }, [load])

  if (!kraken) return <p className="muted">Waiting for CoolerControl…</p>
  const liquid = temp(live, kraken.uid, 'liquid')

  const save = async (id: string) => {
    const p = profiles[id]
    if (!p) return
    try {
      await api.updateProfile({ ...p, speed_profile: drafts[id] })
      setMsg(`Saved ${p.name}.`)
      await load()
    } catch (e) {
      setMsg(String(e))
    }
  }

  return (
    <div className="stack">
      <p className="muted">
        Both curves follow the <b>liquid temperature</b> ({liquid?.toFixed(1) ?? '—'} °C now). It changes slowly, so
        fans don't rev up on short CPU spikes. Drag points to adjust, double-click to add one, right-click to remove.
      </p>
      {msg && <div className="notice">{msg}</div>}
      {CHANNELS.map((c) => {
        const p = profiles[c.id]
        const draft = drafts[c.id]
        const now = liveChannel(live, kraken.uid, c.id)
        const problems = draft ? curveProblems(draft, c.id) : []
        const dirty = draft && p?.speed_profile && JSON.stringify(draft) !== JSON.stringify(p.speed_profile)
        return (
          <Card key={c.id} title={c.title} icon={c.id === 'pump' ? '◎' : '✣'}>
            <div className="row between">
              <span className="muted">
                {c.hint} {p && <>Curve: <b>{p.name}</b>.</>}
              </span>
              <span className="pill">{now ? `${Math.round(now.duty ?? 0)}% · ${now.rpm ?? '—'} rpm` : '—'}</span>
            </div>
            {draft ? (
              <>
                <CurveEditor
                  points={draft}
                  channel={c.id}
                  onChange={(pts) => setDrafts((d) => ({ ...d, [c.id]: pts }))}
                  currentTemp={liquid}
                  currentDuty={now?.duty}
                />
                <div className="row between">
                  <div className="presets-inline">
                    Start from:
                    {PRESETS.map((pr) => (
                      <button
                        key={pr.name}
                        className="ghost"
                        onClick={() => setDrafts((d) => ({ ...d, [c.id]: (c.id === 'pump' ? pr.pump : pr.fan).map((x) => [...x] as Point) }))}
                      >
                        {pr.name}
                      </button>
                    ))}
                  </div>
                  <div className="row">
                    {problems.length > 0 && <span className="warn">{problems[0]}</span>}
                    <button className="ghost" disabled={!dirty} onClick={() => load()}>Undo</button>
                    <button className="primary" disabled={!dirty || problems.length > 0} onClick={() => save(c.id)}>
                      Save curve
                    </button>
                  </div>
                </div>
              </>
            ) : (
              <p className="muted">
                This channel isn't using a curve right now ({p ? p.name : 'unmanaged'}). Set up presets to give it one.
              </p>
            )}
          </Card>
        )
      })}
    </div>
  )
}
