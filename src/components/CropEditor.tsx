import { useEffect, useRef, useState } from 'react'
import { Crop } from '../api'

interface Props {
  src: string // data URL of the source GIF/image (animates in the browser)
  crop: Crop | null
  onChange: (c: Crop | null) => void
}

const MAX_W = 520
const MAX_H = 360

function clamp(v: number, lo: number, hi: number) {
  return Math.max(lo, Math.min(hi, v))
}

/**
 * Shows the whole GIF with a circle on top. Drag the circle to move it, drag
 * the handle or scroll to resize. Only what's inside goes to the Kraken.
 */
export function CropEditor({ src, crop, onChange }: Props) {
  const [nat, setNat] = useState<{ w: number; h: number } | null>(null)
  const drag = useRef<{ mode: 'move' | 'resize'; px: number; py: number; start: Crop } | null>(null)

  useEffect(() => setNat(null), [src])

  if (!nat) {
    return (
      <div className="crop-wrap">
        <img src={src} alt="" style={{ maxWidth: MAX_W, maxHeight: MAX_H }} onLoad={(e) => setNat({ w: e.currentTarget.naturalWidth, h: e.currentTarget.naturalHeight })} />
      </div>
    )
  }

  const scale = Math.min(MAX_W / nat.w, MAX_H / nat.h, 3)
  const maxSide = Math.min(nat.w, nat.h)
  const minSide = Math.max(16, Math.round(maxSide * 0.15))
  const c: Crop = crop ?? { x: Math.round((nat.w - maxSide) / 2), y: Math.round((nat.h - maxSide) / 2), size: maxSide }

  const fit = (x: number, y: number, size: number): Crop => {
    const s = Math.round(clamp(size, minSide, maxSide))
    return { x: Math.round(clamp(x, 0, nat.w - s)), y: Math.round(clamp(y, 0, nat.h - s)), size: s }
  }

  const resizeAroundCenter = (factor: number) => {
    const s = clamp(c.size * factor, minSide, maxSide)
    onChange(fit(c.x + (c.size - s) / 2, c.y + (c.size - s) / 2, s))
  }

  const down = (mode: 'move' | 'resize') => (e: React.PointerEvent) => {
    e.stopPropagation()
    ;(e.target as Element).setPointerCapture(e.pointerId)
    drag.current = { mode, px: e.clientX, py: e.clientY, start: c }
  }

  const move = (e: React.PointerEvent) => {
    const d = drag.current
    if (!d) return
    const dx = (e.clientX - d.px) / scale
    const dy = (e.clientY - d.py) / scale
    if (d.mode === 'move') {
      onChange(fit(d.start.x + dx, d.start.y + dy, d.start.size))
    } else {
      // dragging the handle away from the center grows the circle, keeping the center put
      const grow = (dx + dy) / Math.SQRT2
      const s = clamp(d.start.size + grow * 2, minSide, maxSide)
      onChange(fit(d.start.x + (d.start.size - s) / 2, d.start.y + (d.start.size - s) / 2, s))
    }
  }

  const style = {
    left: c.x * scale,
    top: c.y * scale,
    width: c.size * scale,
    height: c.size * scale,
  }

  return (
    <div className="stack" style={{ gap: 10 }}>
      <div
        className="crop-wrap"
        style={{ width: nat.w * scale, height: nat.h * scale }}
        onPointerMove={move}
        onPointerUp={() => (drag.current = null)}
        onWheel={(e) => resizeAroundCenter(e.deltaY > 0 ? 1.06 : 1 / 1.06)}
      >
        <img src={src} alt="" draggable={false} style={{ width: '100%', height: '100%' }} />
        <div className="crop-circle" style={style} onPointerDown={down('move')}>
          <div className="crop-handle" onPointerDown={down('resize')} />
        </div>
      </div>
      <div className="row between">
        <span className="muted small">
          Drag the circle to move it · drag the dot or scroll to resize · {c.size}×{c.size} of {nat.w}×{nat.h}
        </span>
        <div className="row">
          <button className="ghost small" onClick={() => resizeAroundCenter(1 / 1.15)}>Zoom in</button>
          <button className="ghost small" onClick={() => resizeAroundCenter(1.15)}>Zoom out</button>
          <button className="ghost small" disabled={!crop} onClick={() => onChange(null)}>Reset</button>
        </div>
      </div>
    </div>
  )
}
