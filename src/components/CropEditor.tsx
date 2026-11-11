import { useEffect, useRef, useState } from 'react'
import { Crop } from '../api'

interface Props {
  src: string // data URL of the source GIF/image (animates in the browser)
  crop: Crop | null
  onChange: (c: Crop) => void
  width?: number
  height?: number
}

function clamp(v: number, lo: number, hi: number) {
  return Math.max(lo, Math.min(hi, v))
}

/** Same default as the backend: centered, filling the short side. */
export function defaultCrop(w: number, h: number): Crop {
  const s = Math.min(w, h)
  return { x: Math.round((w - s) / 2), y: Math.round((h - s) / 2), size: s }
}

/**
 * The whole GIF on a black stage with a circle on top. Drag the circle to move it,
 * drag the dot or scroll to resize. The circle can be as big as the image's long
 * side and hang over the edges (that part shows black on the LCD, as here).
 */
export function CropEditor({ src, crop, onChange, width = 720, height = 500 }: Props) {
  const [nat, setNat] = useState<{ w: number; h: number } | null>(null)
  const drag = useRef<{ mode: 'move' | 'resize'; px: number; py: number; start: Crop } | null>(null)

  useEffect(() => setNat(null), [src])

  if (!nat) {
    return (
      <div className="crop-stage" style={{ width, height }}>
        <img
          src={src}
          alt=""
          style={{ position: 'absolute', opacity: 0 }}
          onLoad={(e) => setNat({ w: e.currentTarget.naturalWidth, h: e.currentTarget.naturalHeight })}
        />
        <span className="muted">Loading…</span>
      </div>
    )
  }

  const { w, h } = nat
  // Leave room around the image so the circle can hang over its edges.
  const scale = Math.min((width * 0.78) / w, (height * 0.78) / h, 4)
  const ox = (width - w * scale) / 2
  const oy = (height - h * scale) / 2
  const longSide = Math.max(w, h)
  const minSide = Math.max(16, Math.round(Math.min(w, h) * 0.1))
  const c = crop ?? defaultCrop(w, h)

  /** Keep size in range and the circle's center on the image. */
  const fit = (x: number, y: number, size: number): Crop => {
    const s = Math.round(clamp(size, minSide, longSide))
    const cx = clamp(x + s / 2, 0, w)
    const cy = clamp(y + s / 2, 0, h)
    return { x: Math.round(cx - s / 2), y: Math.round(cy - s / 2), size: s }
  }

  const resizeAroundCenter = (factor: number) => {
    const s = clamp(c.size * factor, minSide, longSide)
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
      // dragging the dot outward grows the circle around its center
      const grow = (dx + dy) / Math.SQRT2
      const s = clamp(d.start.size + grow * 2, minSide, longSide)
      onChange(fit(d.start.x + (d.start.size - s) / 2, d.start.y + (d.start.size - s) / 2, s))
    }
  }

  return (
    <div className="stack" style={{ gap: 10, maxWidth: 'none' }}>
      <div
        className="crop-stage"
        style={{ width, height }}
        onPointerMove={move}
        onPointerUp={() => (drag.current = null)}
        onWheel={(e) => resizeAroundCenter(e.deltaY > 0 ? 1.06 : 1 / 1.06)}
      >
        <img src={src} alt="" draggable={false} style={{ left: ox, top: oy, width: w * scale, height: h * scale }} />
        <div
          className="crop-circle"
          style={{ left: ox + c.x * scale, top: oy + c.y * scale, width: c.size * scale, height: c.size * scale }}
          onPointerDown={down('move')}
        >
          <div className="crop-handle" onPointerDown={down('resize')} />
        </div>
      </div>
      <div className="row between">
        <span className="muted small">
          Drag to move · drag the dot or scroll to resize · image {w}×{h}
        </span>
        <div className="row">
          <button className="ghost small" onClick={() => resizeAroundCenter(1 / 1.15)}>Zoom in</button>
          <button className="ghost small" onClick={() => resizeAroundCenter(1.15)}>Zoom out</button>
          <button className="ghost small" onClick={() => onChange(fit(w / 2 - longSide / 2, h / 2 - longSide / 2, longSide))}>Fit whole image</button>
          <button className="ghost small" onClick={() => onChange(defaultCrop(w, h))}>Reset</button>
        </div>
      </div>
    </div>
  )
}
