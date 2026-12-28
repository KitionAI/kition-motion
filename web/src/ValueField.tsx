import { useRef } from 'react'
import { useKitEditor } from '@kition/base/editor'
import { NumberField } from '@kition/tessera/ui'

/** A value as the field shows it: at most `decimals` decimals. */
const rounded = (value: number, decimals: number) => {
  const scale = 10 ** decimals
  return Math.round(value * scale) / scale
}

/** The decimals a typed value keeps: Motion stores what is typed; the box shows `decimals`. */
const TYPED_DECIMALS = 6

/**
 * What Up and Down move a number by: one unit, or for a property whose
 * scrub moves less than a unit a pixel (a slider's small range), the power of ten under that speed,
 * never finer than the decimals shown.
 */
const stepOf = (speed: number, decimals: number) => (speed >= 1 ? 1 : Math.max(10 ** -decimals, 10 ** Math.floor(Math.log10(speed))))

export type ValueFieldProps = {
  value: number
  label: string
  onCommit: (value: number) => void
  testId: string
  readOnly: boolean
  /**
   * Dragged sideways the number scrubs: called per move with `final: false` and once more with
   * `final: true` on release, all with the same `gesture` (so the edit is one undo step).
   * Without it, the field only takes typing.
   */
  onScrub?: (value: number, final: boolean, gesture: string) => void
  /** Value units per CSS pixel dragged (Shift ten times faster, Alt ten times finer). */
  speed?: number
  min?: number
  max?: number
  /** Decimals shown (2 by default). */
  decimals?: number
  unit?: string
  /** The selection's characters (or layers) differ here: the field is empty, shows a dash, and takes a typed value for all. */
  mixed?: boolean
  /**
   * A narrow field (the timeline's three numbers): while it is not being typed in it shows at most
   * this many characters, dropping decimals; typing, and its tooltip, show the whole value.
   */
  fit?: number
}

let gestures = 0

/**
 * One number of a property (the Properties panel's and the timeline's), Tessera's NumberField
 * without a lead: commits on Enter or blur (Enter and Escape then leave the field); Escape drops the
 * typed text and changes nothing. Cmd/Ctrl+Z while typing undoes this visit's typing a change at a
 * time, down to the value the field showed when it took the focus, and then is the editor's Undo
 * (Redo likewise). With `onScrub`, a press on the number dragged left or right scrubs it at `speed`
 * a pixel (Shift ×10, Alt ×0.1), also on a mixed selection (from the first value); a press without
 * a drag starts typing, the value selected. Up and Down step it. Escape during a scrub puts the
 * value back. A read-only document's number takes the focus and changes nothing.
 */
export function ValueField({ value, label, onCommit, testId, readOnly, onScrub, speed = 1, min, max, decimals = 2, unit, mixed = false, fit }: ValueFieldProps) {
  const { run, enabled } = useKitEditor()
  // The current scrub's name (one undo step per gesture), from its first move to its release, and
  // the value it began from (a mixed field's scrub moves the first value by its offset).
  const gesture = useRef<string | null>(null)
  const from = useRef(value)
  const scrubbing = !!onScrub && !readOnly
  const step = stepOf(speed, decimals)
  const scrubbed = (to: (start: number) => number, final: boolean) => {
    if (gesture.current === null) {
      gestures += 1
      gesture.current = `scrub-${Date.now()}-${gestures}`
      from.current = value
    }
    const name = gesture.current
    if (final) gesture.current = null
    onScrub?.(Math.min(max ?? Infinity, Math.max(min ?? -Infinity, rounded(to(from.current), decimals))), final, name)
  }
  return (
    <NumberField
      label={label}
      lead={false}
      value={value}
      mixed={mixed}
      mixedLabel="—"
      min={min}
      max={max}
      step={step}
      precision={Math.max(decimals, TYPED_DECIMALS)}
      format={(shown) => String(rounded(shown, decimals))}
      unit={unit}
      // A read-only document's numbers still take the focus (to read and copy them) and change nothing.
      readOnly={readOnly}
      // Typed `+10` is ten, as it always was; a mixed field's scrub moves every value by the same amount.
      relative={false}
      scrubBox={scrubbing}
      pixelsPerStep={step / speed}
      fit={fit}
      undoTyping="steps"
      onUndoFallthrough={() => {
        if (enabled('edit.undo')) void run('edit.undo')
      }}
      onRedoFallthrough={() => {
        if (enabled('edit.redo')) void run('edit.redo')
      }}
      onChange={(next, final) => {
        if (!final || gesture.current !== null) scrubbed(() => next, final)
        else onCommit(next)
      }}
      onRelative={
        mixed && scrubbing
          ? (edit, final) => {
              if (edit.source === 'scrub') scrubbed((start) => start + edit.operand, final)
            }
          : undefined
      }
      // A scrub put back (Escape, the system taking the pointer) or let go of where it began:
      // the document goes back to the value it began from, in the same gesture.
      onCancel={() => {
        if (gesture.current !== null) scrubbed((start) => start, true)
      }}
      // Enter and Escape leave the field; the editor (and Focus) does not hear an Escape, also one
      // that dropped nothing typed.
      blurOnDone
      onDone={(event) => {
        if (event?.key === 'Escape') event.preventDefault()
      }}
      inputTestId={testId}
      inputProps={{ 'data-mixed': mixed || undefined }}
      className="motion-number"
    />
  )
}
