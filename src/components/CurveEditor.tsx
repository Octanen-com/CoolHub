import { useRef, useState } from 'react'
import { Point, PUMP_MIN_DUTY } from '../api'

const T_MIN = 20
const T_MAX = 60
const W = 600
const H = 300
const PAD = { l: 44, r: 16, t: 14, b: 32 }

const x = (t: number) => PAD.l + ((t - T_MIN) / (T_MAX - T_MIN)) * (W - PAD.l - PAD.r)
const y = (d: number) => PAD.t + (1 - d / 100) * (H - PAD.t - PAD.b)
const tFromX = (px: number) => T_MIN + ((px - PAD.l) / (W - PAD.l - PAD.r)) * (T_MAX - T_MIN)
const dFromY = (py: number) => (1 - (py - PAD.t) / (H - PAD.t - PAD.b)) * 100

interface Props {
  points: Point[]
  onChange: (p: Point[]) => void
  channel: string
  currentTemp?: number
  currentDuty?: number
}

/**
 * Drag points to shape the curve. Double-click empty space to add a point,
 * right-click a point to remove it. Points stay in order and the pump never
 * goes below its safe minimum.
 */
export function CurveEditor({ points, onChange, channel, currentTemp, currentDuty }: Props) {
  const svg = useRef<SVGSVGElement>(null)
  const [drag, setDrag] = useState<number | null>(null)
  const minDuty = channel === 'pump' ? PUMP_MIN_DUTY : 0

  const toSvg = (e: React.PointerEvent | React.MouseEvent) => {
    const r = svg.current!.getBoundingClientRect()
    return { px: ((e.clientX - r.left) / r.width) * W, py: ((e.clientY - r.top) / r.height) * H }
  }

  const move = (e: React.PointerEvent) => {
    if (drag === null) return
    const { px, py } = toSvg(e)
    const prev = points[drag - 1]
    const next = points[drag + 1]
    const t = clamp(Math.round(tFromX(px)), prev ? prev[0] + 1 : T_MIN, next ? next[0] - 1 : T_MAX)
    const d = clamp(Math.round(dFromY(py)), Math.max(minDuty, prev ? prev[1] : 0), next ? next[1] : 100)
    const copy = points.map((p) => [...p] as Point)
    copy[drag] = [t, d]
    onChange(copy)
  }

  const add = (e: React.MouseEvent) => {
    const { px, py } = toSvg(e)
    const t = Math.round(tFromX(px))
    if (t <= T_MIN || t >= T_MAX || points.some((p) => p[0] === t)) return
    const d = clamp(Math.round(dFromY(py)), minDuty, 100)
    const copy = [...points, [t, d] as Point].sort((a, b) => a[0] - b[0])
    // keep speeds non-decreasing around the new point
    for (let i = 1; i < copy.length; i++) if (copy[i][1] < copy[i - 1][1]) copy[i] = [copy[i][0], copy[i - 1][1]]
    onChange(copy)
  }

  const remove = (i: number, e: React.MouseEvent) => {
    e.preventDefault()
    if (points.length <= 2) return
    onChange(points.filter((_, j) => j !== i))
  }

  const path = points.map((p, i) => `${i ? 'L' : 'M'}${x(p[0])},${y(p[1])}`).join(' ')
  const area = `${path} L${x(points[points.length - 1]?.[0] ?? T_MAX)},${y(0)} L${x(points[0]?.[0] ?? T_MIN)},${y(0)} Z`

  return (
    <svg
      ref={svg}
      className="curve"
      viewBox={`0 0 ${W} ${H}`}
      onPointerMove={move}
      onPointerUp={() => setDrag(null)}
      onPointerLeave={() => setDrag(null)}
      onDoubleClick={add}
    >
      {[0, 25, 50, 75, 100].map((d) => (
        <g key={d}>
          <line className="grid-line" x1={PAD.l} x2={W - PAD.r} y1={y(d)} y2={y(d)} />
          <text className="axis" x={PAD.l - 8} y={y(d) + 4} textAnchor="end">{d}%</text>
        </g>
      ))}
      {[20, 30, 40, 50, 60].map((t) => (
        <g key={t}>
          <line className="grid-line" x1={x(t)} x2={x(t)} y1={PAD.t} y2={H - PAD.b} />
          <text className="axis" x={x(t)} y={H - 10} textAnchor="middle">{t}°C</text>
        </g>
      ))}
      {minDuty > 0 && (
        <rect className="no-go" x={PAD.l} y={y(minDuty)} width={W - PAD.l - PAD.r} height={y(0) - y(minDuty)} />
      )}
      <path className="curve-area" d={area} />
      <path className="curve-line" d={path} />
      {currentTemp !== undefined && currentTemp >= T_MIN && currentTemp <= T_MAX && (
        <>
          <line className="now-line" x1={x(currentTemp)} x2={x(currentTemp)} y1={PAD.t} y2={H - PAD.b} />
          {currentDuty !== undefined && <circle className="now-dot" cx={x(currentTemp)} cy={y(currentDuty)} r={6} />}
        </>
      )}
      {points.map((p, i) => (
        <g key={i}>
          <circle
            className={`handle ${drag === i ? 'active' : ''}`}
            cx={x(p[0])}
            cy={y(p[1])}
            r={8}
            onPointerDown={(e) => {
              ;(e.target as Element).setPointerCapture(e.pointerId)
              setDrag(i)
            }}
            onContextMenu={(e) => remove(i, e)}
            onDoubleClick={(e) => e.stopPropagation()}
          />
          {drag === i && (
            <text className="handle-label" x={x(p[0])} y={y(p[1]) - 14} textAnchor="middle">
              {p[0]}°C · {p[1]}%
            </text>
          )}
        </g>
      ))}
    </svg>
  )
}

function clamp(v: number, lo: number, hi: number) {
  return Math.max(lo, Math.min(hi, v))
}
