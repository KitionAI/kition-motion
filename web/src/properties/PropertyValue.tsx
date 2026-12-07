import { useEffect, useRef, useState } from 'react'
import { LinkIcon as Linked, UnlinkIcon as Unlinked } from '@kition/tessera/icons/react'
import { Button, Checkbox, GradientSlider, IconButton, Select, TextInput, toast, useKitEditor } from '@kition/sdk/editor'
import { FilesUnavailable, keepChosenFile } from '../assets'
import { engineAssets, hostAssetStore } from '../hostAssets'
import type { MotionLayer } from '../motion'
import { editableNumbers, type TreeNode } from '../timeline/tree'
import { ValueField } from '../ValueField'
import { GradientEditor } from './GradientEditor'
import { ColorSwatch, hexOf } from './ColorSwatch'
import { LAYER_SOURCE_OPTIONS, type PropMeta } from './meta'
import { useSetProp } from './useSetProp'

/** Whether Scale keeps its proportions, for the session (on by default). */
let scaleLinked = true

/** The characters a number shows in the timeline's three-number rows while it is not typed in. */
const FIT_CHARS = 6

/** Properties whose two numbers can be linked to keep proportions. */
const LINKABLE = new Set(['scale'])

/** How far a scrub moves a number per CSS pixel: a slider's range over 200 pixels, else one unit. */
function speedOf(meta: PropMeta | null) {
  if (meta?.slider) return Math.max(10 ** -(meta.decimals ?? 2), (meta.slider[1] - meta.slider[0]) / 200)
  return 1
}

/**
 * The value control of one property, by its type (the Properties panel's and the timeline's
 * twirl-down rows share it): numbers that type and scrub (a slider under a scalar with a range),
 * x and y (z on a 3D layer) with a link for Scale, a colour swatch with its picker in a popover,
 * a drop-down with the option labels, a check box, or a text field. Each edit is one undo step,
 * at the current time (a keyframe there when the property is animated).
 */
export function PropertyValue({ layer, node, meta, time, name, testId, readOnly, compact = false }: { layer: MotionLayer; node: TreeNode; meta: PropMeta | null; time: number; name: string; testId: string; readOnly: boolean; compact?: boolean }) {
  const { t, phrase } = useKitEditor()
  const set = useSetProp(layer.id, node.path, time)
  const [linked, setLinked] = useState(scaleLinked)
  const numbers = editableNumbers(node, layer)
  if (readOnly) return <ValueText node={node} meta={meta} numbers={numbers} name={name} testId={testId} compact={compact} />
  if (numbers) {
    const decimals = meta?.decimals ?? 2
    const parts = Array.isArray(node.value) ? (node.value as number[]) : null
    const linkable = !!parts && LINKABLE.has(node.match ?? '')
    const valueAt = (index: number, next: number) => {
      if (!parts) return next
      const old = parts[index] ?? 0
      if (linkable && linked && old !== 0) return parts.map((part, at) => (at === index ? next : (part * next) / old))
      return parts.map((part, at) => (at === index ? next : part))
    }
    const slider = !compact && node.kind === 'scalar' ? meta?.slider : undefined
    return (
      <span className="motion-prop-values" data-kind={slider ? 'slider' : undefined} data-count={numbers.length}>
        {numbers.map((value, index) => (
          <ValueField
            key={index}
            value={value}
            label={numbers.length > 1 ? `${name} ${'XYZ'[index]}` : name}
            onCommit={(next) => set(valueAt(index, next))}
            onScrub={(next, _final, gesture) => set(valueAt(index, next), gesture)}
            speed={speedOf(meta)}
            min={meta?.min}
            max={meta?.max}
            decimals={decimals}
            unit={compact || numbers.length > 1 ? undefined : meta?.unit}
            testId={`${testId}-${index}`}
            readOnly={readOnly}
            fit={compact && numbers.length > 2 ? FIT_CHARS : undefined}
          />
        ))}
        {linkable && !compact ? (
          <IconButton
            icon={linked ? Linked : Unlinked}
            label={t('prop.link')}
            pressed={linked}
            onClick={() => {
              scaleLinked = !linked
              setLinked(!linked)
            }}
            data-testid={`${testId}-link`}
          />
        ) : null}
        {slider && meta ? (
          <span className="motion-prop-slider">
            <GradientSlider
              value={numbers[0] ?? 0}
              min={meta.min ?? slider[0]}
              max={meta.max ?? slider[1]}
              softMin={slider[0]}
              softMax={slider[1]}
              decimals={decimals}
              default={typeof meta.fallback === 'number' ? meta.fallback : undefined}
              label={name}
              disabled={readOnly}
              onChange={(next, phase) => set(next, phase === 'end' ? undefined : `slider-${node.path}`)}
              testId={`${testId}-slider`}
            />
          </span>
        ) : null}
      </span>
    )
  }
  if (node.kind === 'gradient') {
    // The timeline's rows are too narrow for the stops: the Properties panel edits them.
    if (compact) return null
    return <GradientEditor value={node.value} name={name} testId={testId} readOnly={readOnly} set={set} />
  }
  if (node.kind === 'color') {
    return (
      <span className="motion-prop-values">
        <ColorSwatch value={hexOf(node.value)} label={name} onChange={(hex, final) => set(hex, final ? undefined : `color-${node.path}`)} testId={testId} readOnly={readOnly} />
      </span>
    )
  }
  if (node.kind === 'enum') {
    // A drop-down's value is its option's word; a choice without options (a layer source) its index.
    const stored: string | number = typeof node.value === 'number' || typeof node.value === 'string' ? node.value : 0
    const options: NonNullable<PropMeta['options']> =
      meta?.options ?? (typeof stored === 'number' ? Array.from({ length: Math.max(stored + 1, 10) }, (_, at) => ({ label: String(at), value: at })) : [{ label: stored, value: stored }])
    // A layer source's values from 2 up all mean Effects & Masks.
    const value = options === LAYER_SOURCE_OPTIONS && typeof stored === 'number' ? Math.min(stored, 2) : stored
    return (
      <span className="motion-prop-values">
        <Select
          value={String(value)}
          aria-label={name}
          disabled={readOnly}
          onChange={(event) => {
            const chosen = options.find((option) => String(option.value) === event.target.value)
            if (chosen) set(chosen.value)
          }}
          data-testid={testId}
        >
          {options.map((option) => (
            <option key={option.value} value={String(option.value)}>
              {option.key ? t(option.key) : phrase(option.label)}
            </option>
          ))}
        </Select>
      </span>
    )
  }
  if (node.kind === 'bool') {
    return (
      <span className="motion-prop-values">
        <Checkbox label={<span className="motion-hidden-label">{name}</span>} checked={node.value === true} disabled={readOnly} onChange={(checked) => set(checked)} testId={testId} />
      </span>
    )
  }
  if (node.kind === 'file') {
    // The timeline's rows are too narrow for the file's name and its buttons: the Properties panel chooses it.
    if (compact) return <ValueText node={node} meta={meta} numbers={null} name={name} testId={testId} compact={compact} />
    return (
      <span className="motion-prop-values">
        <FileField value={node.value} filters={meta?.filters ?? []} label={name} testId={testId} set={set} />
      </span>
    )
  }
  if (node.kind === 'text' || node.kind === 'string') {
    return (
      <span className="motion-prop-values">
        <TextField value={typeof node.value === 'string' ? node.value : ''} label={name} onCommit={(text) => set(text)} testId={testId} readOnly={readOnly} />
      </span>
    )
  }
  return null
}

/**
 * A read-only document's value, as text that selects and copies but takes no typing: the numbers
 * (at the decimals the field shows, with the unit), a colour's swatch and hex, a drop-down's
 * option, On or Off, or the text. A gradient shows nothing (its stops need the Properties panel).
 */
function ValueText({ node, meta, numbers, name, testId, compact }: { node: TreeNode; meta: PropMeta | null; numbers: number[] | null; name: string; testId: string; compact: boolean }) {
  const { t, phrase } = useKitEditor()
  let text: string
  let swatch: string | null = null
  if (numbers) {
    const scale = 10 ** (meta?.decimals ?? 2)
    const unit = compact || numbers.length > 1 ? '' : (meta?.unit ?? '')
    text = numbers.map((value) => String(Math.round(value * scale) / scale)).join(', ') + (unit === 'px' ? ` ${unit}` : unit)
  } else if (node.kind === 'color') {
    swatch = hexOf(node.value)
    text = swatch
  } else if (node.kind === 'enum') {
    const stored: string | number = typeof node.value === 'number' || typeof node.value === 'string' ? node.value : 0
    const options = meta?.options
    // A layer source's values from 2 up all mean Effects & Masks.
    const value = options === LAYER_SOURCE_OPTIONS && typeof stored === 'number' ? Math.min(stored, 2) : stored
    const option = options?.find((each) => each.value === value)
    text = option ? (option.key ? t(option.key) : phrase(option.label)) : String(value)
  } else if (node.kind === 'bool') {
    text = t(node.value === true ? 'value.on' : 'value.off')
  } else if (node.kind === 'text' || node.kind === 'string') {
    text = typeof node.value === 'string' ? node.value : ''
  } else if (node.kind === 'file') {
    text = fileName(node.value, t('prop.file.kept')) ?? t('prop.file.none')
  } else {
    return null
  }
  return (
    <span className="motion-prop-values motion-prop-text" title={`${name}: ${text}`} data-testid={testId}>
      {swatch ? <span className="motion-prop-text-swatch" style={{ background: swatch }} aria-hidden="true" /> : null}
      {text}
    </span>
  )
}

/** A one-line text value: commits on Enter or blur, Escape drops the typed text. */
function TextField({ value, label, onCommit, testId, readOnly }: { value: string; label: string; onCommit: (text: string) => void; testId: string; readOnly: boolean }) {
  const { run, enabled } = useKitEditor()
  const [text, setText] = useState(value)
  const typing = useRef(false)
  const dropped = useRef(false)
  useEffect(() => {
    if (!typing.current) setText(value)
  }, [value])
  // Cmd/Ctrl+Z here undoes only this visit's typing (the field may show another layer's value next);
  // with none left it is the editor's Undo, and the field follows the document again until typed in.
  const through = (command: 'edit.undo' | 'edit.redo') => {
    if (!enabled(command)) return
    typing.current = false
    setText(value)
    void run(command)
  }
  return (
    <TextInput
      value={text}
      aria-label={label}
      readOnly={readOnly}
      undoTyping="steps"
      onUndoFallthrough={() => through('edit.undo')}
      onRedoFallthrough={() => through('edit.redo')}
      onFocus={() => {
        typing.current = true
      }}
      onChange={(event) => {
        typing.current = true
        setText(event.target.value)
      }}
      onBlur={() => {
        typing.current = false
        if (!dropped.current && text !== value) onCommit(text)
        dropped.current = false
      }}
      onKeyDown={(event) => {
        if (event.key === 'Enter') event.currentTarget.blur()
        if (event.key === 'Escape') {
          event.preventDefault()
          dropped.current = true
          setText(value)
          event.currentTarget.blur()
        }
      }}
      data-testid={testId}
    />
  )
}

/**
 * The name a file parameter's value shows: a kept copy's name, a linked file's last path segment;
 * `undefined` when it names no file. A copy kept without a name reads as `unnamed`.
 */
export function fileName(value: unknown, unnamed: string): string | undefined {
  if (!value || typeof value !== 'object') return undefined
  const file = value as { asset?: unknown; name?: unknown; target?: { path?: unknown } }
  if (typeof file.name === 'string' && file.name) return file.name
  const path = file.target?.path
  if (typeof path === 'string' && path) return path.split(/[\\/]/).pop() || path
  return typeof file.asset === 'string' ? unnamed : undefined
}

/**
 * A file parameter (Apply Color LUT's LUT, an OCIO config): the file's name, Choose… to pick a
 * file from the computer, kept by the project (the host keeps its bytes, the engine draws with
 * them at once), and a button that takes the file off. Refused with the person's notice where the
 * host keeps no copies of files.
 */
function FileField({ value, filters, label, testId, set }: { value: unknown; filters: string[]; label: string; testId: string; set: (value: unknown) => void }) {
  const { t, host, session } = useKitEditor()
  const input = useRef<HTMLInputElement>(null)
  const named = fileName(value, t('prop.file.kept'))
  const shown = named ?? t('prop.file.none')
  const chosen = async (file: File | undefined) => {
    const doc = session.doc
    if (!file || !doc) return
    try {
      const bytes = new Uint8Array(await file.arrayBuffer())
      set(await keepChosenFile(hostAssetStore(host), engineAssets(doc), bytes, file.name, t('prop.file.unavailable')))
    } catch (error) {
      if (error instanceof FilesUnavailable) host.notify({ level: 'warning', title: error.message })
      else toast.error(t('prop.file.failed', { name: file.name }), { description: error instanceof Error ? error.message : String(error) })
    }
  }
  return (
    <>
      <span className="motion-prop-text" title={`${label}: ${shown}`} data-testid={`${testId}-name`}>
        {shown}
      </span>
      <input
        ref={input}
        type="file"
        hidden
        accept={filters.map((extension) => `.${extension}`).join(',')}
        onChange={(event) => {
          const file = event.currentTarget.files?.[0]
          event.currentTarget.value = ''
          void chosen(file)
        }}
        data-testid={`${testId}-input`}
      />
      <Button variant="ghost" aria-label={`${label}: ${t('prop.file.choose')}`} onClick={() => input.current?.click()} data-testid={`${testId}-choose`}>
        {t('prop.file.choose')}
      </Button>
      {named !== undefined ? (
        <Button variant="ghost" aria-label={`${label}: ${t('prop.file.clear')}`} onClick={() => set(null)} data-testid={`${testId}-clear`}>
          {t('prop.file.clear')}
        </Button>
      ) : null}
    </>
  )
}
