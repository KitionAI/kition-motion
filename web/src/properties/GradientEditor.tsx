import { useEffect, useRef, useState } from 'react'
import { TrashIcon } from '@kition/tessera/icons/react'
import { GradientStops } from '@kition/tessera/ui'
import { IconButton, useKitEditor } from '@kition/base/editor'
import { ValueField } from '../ValueField'
import { ColorSwatch, hexOf } from './ColorSwatch'
import { kdmColor } from '../color'

/** One colour stop: where it is (0–1), its colour, and its opacity (0–1). */
type Stop = { at: number; hex: string; alpha: number }

/** A gradient as `layer.tree` gives it (`{kind: 'gradient', value: {colors, opacities}}`), as stops. */
export function gradientStops(value: unknown): Stop[] {
  const raw = (value && typeof value === 'object' && 'value' in value ? (value as { value: unknown }).value : value) as { colors?: unknown; opacities?: unknown } | null
  type ColorStop = { position: number; color: unknown }
  type OpacityStop = { position: number; opacity: number }
  const colors = (Array.isArray(raw?.colors) ? raw.colors : []).filter((one): one is ColorStop => !!one && typeof one === 'object' && typeof (one as ColorStop).position === 'number')
  const opacities = (Array.isArray(raw?.opacities) ? raw.opacities : []).filter(
    (one): one is OpacityStop => !!one && typeof one === 'object' && typeof (one as OpacityStop).position === 'number' && typeof (one as OpacityStop).opacity === 'number',
  )
  const alphaAt = (at: number) => {
    if (!opacities.length) return 1
    const sorted = [...opacities].sort((a, b) => a.position - b.position)
    if (at <= sorted[0].position) return sorted[0].opacity
    for (let i = 1; i < sorted.length; i += 1) {
      const { position: p0, opacity: a0 } = sorted[i - 1]
      const { position: p1, opacity: a1 } = sorted[i]
      if (at <= p1) return p1 > p0 ? a0 + ((a1 - a0) * (at - p0)) / (p1 - p0) : a1
    }
    return sorted[sorted.length - 1].opacity
  }
  const stops = colors
    .map(({ position: at, color }) => ({ at: Math.min(1, Math.max(0, at)), hex: hexOf(color), alpha: alphaAt(at) }))
    .sort((a, b) => a.at - b.at)
  return stops.length >= 2 ? stops : [{ at: 0, hex: '#ffffff', alpha: 1 }, { at: 1, hex: '#000000', alpha: 1 }]
}

/** Stops as `prop.set` takes a gradient: colours and opacities at their places. */
function gradientValue(stops: readonly Stop[]) {
  const sorted = [...stops].sort((a, b) => a.at - b.at)
  return { colors: sorted.map((stop) => ({ position: stop.at, color: kdmColor(stop.hex) })), opacities: sorted.map((stop) => ({ position: stop.at, opacity: stop.alpha })) }
}

/** The colour between stops at `at`, for a stop added there. */
function sample(stops: readonly Stop[], at: number): Stop {
  const sorted = [...stops].sort((a, b) => a.at - b.at)
  const after = sorted.findIndex((stop) => stop.at >= at)
  const b = sorted[after < 0 ? sorted.length - 1 : after]
  const a = sorted[Math.max(0, (after < 0 ? sorted.length : after) - 1)]
  const f = b.at > a.at ? (at - a.at) / (b.at - a.at) : 0
  const channel = (hex: string, i: number) => parseInt(hex.slice(1 + i * 2, 3 + i * 2), 16) || 0
  const mix = [0, 1, 2].map((i) => Math.round(channel(a.hex, i) + (channel(b.hex, i) - channel(a.hex, i)) * f))
  return { at, hex: `#${mix.map((v) => v.toString(16).padStart(2, '0')).join('')}`, alpha: a.alpha + (b.alpha - a.alpha) * f }
}

let gestures = 0

/**
 * A gradient's stops: Tessera's GradientStops (the gradient as a bar, its stops as markers under
 * it) and the picked stop's fields. A click on the bar adds a stop there; a marker is picked by a
 * press and dragged along (or moved with the arrow keys, Shift ten times as far; Home and End to
 * the ends), Escape during a drag puts it back, and Delete (or the bin, or a drag off the bar)
 * removes it while three or more remain. The picked stop's colour, place and opacity are edited
 * below it. Each change is one undo step (`set` with a gesture name for a drag). Motion's gradients
 * have no midpoints, so the bar draws none.
 */
export function GradientEditor({ value, name, testId, readOnly, set }: { value: unknown; name: string; testId: string; readOnly: boolean; set: (value: unknown, gesture?: string) => void }) {
  const { t } = useKitEditor()
  const stops = gradientStops(value)
  const [picked, setPicked] = useState(0)
  // While a marker is dragged, the stops as the drag has them, in the order the drag began with
  // (the markers' keys are their places in it; the engine's copy, sorted, catches up).
  const [moving, setMovingState] = useState<Stop[] | null>(null)
  const movingRef = useRef<Stop[] | null>(null)
  const setMoving = (next: Stop[] | null) => {
    movingRef.current = next
    setMovingState(next)
  }
  // The drag's gesture name and the stops it began from (Escape puts them back).
  const drag = useRef<{ gesture: string; from: Stop[] } | null>(null)
  const shown = moving ?? stops
  const shownRef = useRef(shown)
  shownRef.current = shown
  const box = useRef<HTMLDivElement>(null)
  // A stop just added on the bar takes the focus once the engine has it, so Delete and the
  // arrow keys act on it.
  const focusAt = useRef<number | null>(null)
  useEffect(() => {
    const at = focusAt.current
    if (at === null) return
    const index = shown.findIndex((one) => Math.abs(one.at - at) < 1e-6)
    if (index < 0) return
    focusAt.current = null
    setPicked(index)
    box.current?.querySelector<HTMLButtonElement>(`.kui-gradient-stop[data-key="${index}"]`)?.focus({ preventScroll: true })
  })
  // A drag let go of where it began ends with no final move: its previews (back at the start)
  // were the gesture, and the stops follow the engine again. This runs after GradientStops' own
  // release (its listener is the window's capture).
  useEffect(() => {
    const up = () => {
      if (!drag.current) return
      drag.current = null
      setMoving(null)
    }
    window.addEventListener('pointerup', up)
    return () => window.removeEventListener('pointerup', up)
  }, [])
  const current = Math.min(picked, shown.length - 1)
  const stop = shown[current]
  const change = (next: Stop[], gesture?: string) => set(gradientValue(next), gesture)
  const update = (index: number, patch: Partial<Stop>, gesture?: string) => change(shown.map((one, at) => (at === index ? { ...one, ...patch } : one)), gesture)
  const remove = (index: number) => {
    const now = shownRef.current
    if (now.length <= 2 || readOnly) return
    // A stop dragged off the bar goes in its drag's undo step.
    const gesture = drag.current?.gesture
    drag.current = null
    setMoving(null)
    change(
      now.filter((_, at) => at !== index),
      gesture,
    )
    setPicked(Math.max(0, index - 1))
  }
  const move = (key: string, at: number, final: boolean) => {
    const index = Number(key)
    const to = Math.round(at * 1000) / 1000
    if (!final && !drag.current) {
      gestures += 1
      drag.current = { gesture: `gradient-${Date.now()}-${gestures}`, from: shownRef.current }
    }
    const now = drag.current
    if (!now) {
      // The arrow keys, Home and End: one step each.
      update(index, { at: to })
      return
    }
    const next = (movingRef.current ?? shownRef.current).map((each, place) => (place === index ? { ...each, at: to } : each))
    if (final) drag.current = null
    setMoving(final ? null : next)
    change(next, now.gesture)
  }
  const cancel = () => {
    const now = drag.current
    if (!now) return
    drag.current = null
    setMoving(null)
    change(now.from, now.gesture)
  }
  return (
    <div
      ref={box}
      className="motion-gradient"
      onKeyDown={(event) => {
        // Delete and Backspace inside the gradient editor are its own: never the layer's.
        if (event.key !== 'Delete' && event.key !== 'Backspace') return
        event.stopPropagation()
        if (event.target instanceof Element && event.target.closest('input, textarea, select, [contenteditable="true"]')) return
        event.preventDefault()
        remove(current)
      }}
    >
      <GradientStops
        stops={shown.map((one, index) => ({ key: String(index), at: one.at, color: one.hex, alpha: one.alpha }))}
        selected={String(current)}
        onSelect={(key) => setPicked(Number(key))}
        onMove={move}
        onAdd={(fraction) => {
          const at = Math.round(fraction * 1000) / 1000
          const next = [...shown, sample(shown, at)].sort((a, b) => a.at - b.at)
          change(next)
          setPicked(next.findIndex((one) => one.at === at))
          focusAt.current = at
        }}
        onRemove={(key) => remove(Number(key))}
        onCancel={cancel}
        barTitle={readOnly ? undefined : t('gradient.addHint')}
        labels={{ stop: (one, index) => t('gradient.stop', { index: index + 1, at: Math.round(one.at * 100) }) }}
        disabled={readOnly}
        testId={testId}
      />
      {stop ? (
        <div className="motion-gradient-edit">
          <ColorSwatch value={stop.hex} label={t('gradient.color', { name })} readOnly={readOnly} onChange={(hex, final) => update(current, { hex }, final ? undefined : `gradient-color-${current}`)} testId={`${testId}-color`} />
          <ValueField value={Math.round(stop.at * 1000) / 10} label={t('gradient.location')} min={0} max={100} decimals={1} unit="%" readOnly={readOnly} onCommit={(next) => update(current, { at: next / 100 })} testId={`${testId}-location`} />
          <ValueField value={Math.round(stop.alpha * 1000) / 10} label={t('gradient.opacity')} min={0} max={100} decimals={1} unit="%" readOnly={readOnly} onCommit={(next) => update(current, { alpha: next / 100 })} testId={`${testId}-opacity`} />
          <IconButton icon={TrashIcon} label={t('gradient.remove')} disabled={readOnly || shown.length <= 2} onClick={() => remove(current)} data-testid={`${testId}-remove`} />
        </div>
      ) : null}
    </div>
  )
}
