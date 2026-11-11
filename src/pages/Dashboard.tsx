import { findKraken } from '../api'
import { GpuHealthCard } from '../components/GpuHealthCard'
import { GpuHealth } from '../useGpuHealth'
import { Bar, Card, heat, Sparkline, Stat } from '../components/Widgets'
import { channel, key, Live, temp } from '../useStatus'

export function Dashboard({ live, gpuHealth }: { live: Live; gpuHealth: GpuHealth }) {
  const cpu = live.devices.find((d) => d.type === 'CPU')
  const gpu = live.devices.find((d) => d.type === 'GPU')
  const kraken = findKraken(live.devices)
  const board = live.devices.find((d) => d.name.startsWith('nct6687'))
  const drives = live.devices.filter((d) => d.name.startsWith('nvme'))
  const ram = live.devices.filter((d) => d.name === 'spd5118')

  const cpuTempName = cpu ? Object.keys(cpu.info.temps)[0] : 'temp1'
  const cpuTemp = temp(live, cpu?.uid, cpuTempName)
  const gpuTemp = temp(live, gpu?.uid, 'GPU Temp')
  const liquid = temp(live, kraken?.uid, 'liquid')
  const pump = channel(live, kraken?.uid, 'pump')
  const fan = channel(live, kraken?.uid, 'fan')

  const boardFans = board
    ? (live.status[board.uid]?.channels ?? []).filter((c) => (c.rpm ?? 0) > 0)
    : []

  return (
    <div className="grid">
      <Card title="CPU" icon="◧">
        <div className="hero">
          <Stat label={cpu?.name.replace(/ \d+-Core Processor/, '') ?? 'CPU'} value={cpuTemp} unit="°C" color={heat(cpuTemp, 70, 85)} />
          <div className="hero-side">
            <Bar label="Load" value={channel(live, cpu?.uid, 'CPU Load')?.duty} />
            <div className="kv">
              <span>Power</span>
              <b>{fmt(channel(live, cpu?.uid, 'power0')?.watts, 'W')}</b>
              <span>Max clock</span>
              <b>{fmt((channel(live, cpu?.uid, 'CPU Freq Max')?.freq ?? NaN) / 1000, 'GHz', 2)}</b>
            </div>
          </div>
        </div>
        <div style={{ color: heat(cpuTemp, 70, 85) }}>
          <Sparkline values={cpu && live.history[key(cpu.uid, cpuTempName)]} />
        </div>
      </Card>

      <Card title="GPU" icon="▣">
        <div className="hero">
          <Stat label="RTX 3090 Ti" value={gpuTemp} unit="°C" color={heat(gpuTemp, 70, 83)} />
          <div className="hero-side">
            <Bar label="Load" value={channel(live, gpu?.uid, 'GPU Load')?.duty} />
            <div className="kv">
              <span>Hotspot</span>
              <b>{fmt(temp(live, gpu?.uid, 'GPU Temp Hotspot'), '°C')}</b>
              <span>Power</span>
              <b>{fmt(channel(live, gpu?.uid, 'GPU Power')?.watts, 'W')}</b>
              <span>Fans</span>
              <b>{fmt(channel(live, gpu?.uid, 'fan1')?.rpm, 'rpm')}</b>
            </div>
          </div>
        </div>
        <div style={{ color: heat(gpuTemp, 70, 83) }}>
          <Sparkline values={gpu && live.history[key(gpu.uid, 'GPU Temp')]} />
        </div>
      </Card>

      <Card title="Kraken 2023 Elite" icon="◎">
        <div className="hero">
          <Stat label="Liquid" value={liquid} unit="°C" color={heat(liquid, 38, 45)} />
          <div className="hero-side">
            <Bar label={`Pump · ${fmt(pump?.rpm, 'rpm')}`} value={pump?.duty} />
            <Bar label={`Radiator fans · ${fmt(fan?.rpm, 'rpm')}`} value={fan?.duty} />
          </div>
        </div>
        <div style={{ color: heat(liquid, 38, 45) }}>
          <Sparkline values={kraken && live.history[key(kraken.uid, 'liquid')]} min={25} max={50} />
        </div>
      </Card>

      <div className="span-wide">
        <GpuHealthCard health={gpuHealth} />
      </div>

      <Card title="Storage & memory" icon="▤">
        <ul className="list">
          {drives.map((d) => {
            const t = temp(live, d.uid, 'temp1')
            return (
              <li key={d.uid}>
                <span>{d.name.toUpperCase()}</span>
                <b style={{ color: heat(t, 55, 70) }}>{fmt(t, '°C')}</b>
              </li>
            )
          })}
          {ram.map((d, i) => {
            const t = temp(live, d.uid, 'temp1')
            return (
              <li key={d.uid}>
                <span>RAM stick {i + 1}</span>
                <b style={{ color: heat(t, 55, 70) }}>{fmt(t, '°C')}</b>
              </li>
            )
          })}
        </ul>
      </Card>

      <Card title="Motherboard fans" icon="✣">
        {boardFans.length === 0 ? (
          <p className="muted">No fans spinning on the motherboard headers.</p>
        ) : (
          <ul className="list">
            {boardFans.map((c) => (
              <li key={c.name}>
                <span>{board?.info.channels[c.name]?.label ?? c.name}</span>
                <b>{fmt(c.rpm, 'rpm')}</b>
              </li>
            ))}
          </ul>
        )}
      </Card>
    </div>
  )
}

function fmt(v: number | undefined, unit: string, digits = 0) {
  if (v === undefined || Number.isNaN(v)) return '—'
  return `${v.toFixed(digits)} ${unit}`
}
