import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import {
  BoldIcon,
  CaseSensitiveIcon,
  CaseUpperIcon,
  ItalicIcon,
  SubscriptIcon,
  SuperscriptIcon,
  TextAlignCenterIcon,
  TextAlignEndIcon,
  TextAlignJustifyIcon,
  TextAlignStartIcon,
  TextJustifyCenterIcon,
  TextJustifyEndIcon,
  TextJustifyStartIcon,
} from '@kition/tessera/icons/react'
import { Combobox } from '@kition/tessera/ui'
import { Button, IconButton, Select, Textarea, useEngineQuery, useKitEditor } from '@kition/base/editor'
import { keyTimes } from '../timeline/keys'
import type { TreeNode } from '../timeline/tree'
import { ValueField } from '../ValueField'
import { ColorSwatch, hexOf } from './ColorSwatch'
import { kdmColor } from '../color'
import { KeyDiamond } from './KeyDiamond'
import { usePanel } from './PropertyTree'
import { useSender } from './useSetProp'

type Fonts = { families?: Array<{ fontFamily: string; styles: string[] }> }

/**
 * The families a font search shows: those whose name, or a word of it, starts with the query
 * (case aside), the names starting with it first; every family for an empty query.
 */
export function fontMatches<F extends { fontFamily: string }>(families: readonly F[], query: string): F[] {
  const wanted = query.trim().toLowerCase()
  if (!wanted) return [...families]
  const rank = (family: string) => {
    const name = family.toLowerCase()
    if (name.startsWith(wanted)) return 0
    return name.split(/[\s\-_]+/).some((word) => word.startsWith(wanted)) ? 1 : 2
  }
  return families.filter((each) => rank(each.fontFamily) < 2).sort((a, b) => rank(a.fontFamily) - rank(b.fontFamily))
}

/** One replacement, in Unicode scalar offsets used by the engine. */
function replacement(before: string, after: string) {
  const old = [...before], next = [...after]
  let start = 0, end = old.length, tail = next.length
  while (start < end && start < tail && old[start] === next[start]) start++
  while (end > start && tail > start && old[end - 1] === next[tail - 1]) { end--; tail-- }
  return {start, end, insert: next.slice(start, tail).join('')}
}

let sessions = 0

/**
 * The text box: the content, live while typing (one undo step per visit), committed on blur or
 * Cmd+Enter. Cmd/Ctrl+Z in it undoes only this visit's typing (the Textarea's `undoTyping`); the
 * box is made anew for each layer (its `key`), so nothing typed for one layer is ever undone into
 * another.
 */
function ContentBox({ node, focusNow, onFocused }: { node: TreeNode; focusNow: boolean; onFocused: () => void }) {
  const { t, phrase, run, enabled, host } = useKitEditor()
  const live = host.init.capabilities.includes('live-editing')
  const { layer, time, frame, readOnly } = usePanel()
  const value = typeof node.value === 'string' ? node.value : ''
  const [text, setText] = useState(value)
  const typing = useRef<{ gesture: string; from: string } | null>(null)
  const box = useRef<HTMLTextAreaElement>(null)
  const send = useSender('layer.setText')
  const pending = useRef(0)
  const composing = useRef(false)
  const displayed = useRef(value)
  const domSelection = useRef<[number, number, 'forward' | 'backward' | 'none'] | null>(null)
  const replace = (next: string, gesture: string) => {
    const delta = replacement(displayed.current, next)
    displayed.current = next
    setText(next)
    if (!live) { send({layer:layer.id, text:next}, gesture); return }
    if (delta.start === delta.end && !delta.insert) return
    pending.current++
    void run('layer.setText', { layer:layer.id, text:delta.insert, range:[delta.start,delta.end], merge:gesture })
      .finally(() => { pending.current-- })
  }
  useLayoutEffect(() => {
    const restore = domSelection.current
    if (restore && box.current) box.current.setSelectionRange(...restore)
    domSelection.current = null
  }, [text])
  const through = (command: 'edit.undo' | 'edit.redo') => {
    if (!enabled(command)) return
    typing.current = null
    setText(value)
    void run(command)
  }
  useEffect(() => {
    if (typing.current && (!live || pending.current || composing.current)) return
    const field = box.current, before = displayed.current
    if (live && before !== value && field && document.activeElement === field) {
      const delta = replacement(before, value)
      const beforeChars = [...before]
      const start = beforeChars.slice(0, delta.start).join('').length
      const end = beforeChars.slice(0, delta.end).join('').length
      const follow = (offset: number) => offset < start ? offset : start + delta.insert.length + Math.max(0, offset - end)
      domSelection.current = [follow(field.selectionStart), follow(field.selectionEnd), field.selectionDirection]
      // Escape may restore this visit's original text. Keep peer edits to that baseline.
      if (typing.current) {
        const own = replacement(typing.current.from, before)
        const toBase = (offset: number) => offset < own.start ? offset : own.end + Math.max(0, offset - own.start - [...own.insert].length)
        const original = [...typing.current.from]
        original.splice(toBase(delta.start), toBase(delta.end) - toBase(delta.start), ...delta.insert)
        typing.current.from = original.join('')
      }
    }
    displayed.current = value
    setText(value)
  }, [live, value])
  useEffect(() => {
    if (!focusNow || !box.current) return
    box.current.focus()
    box.current.select()
    onFocused()
  }, [focusNow, onFocused])
  const name = phrase(node.name)
  return (
    <div className="motion-text-content">
      <div className="motion-prop">
        <KeyDiamond layer={layer.id} path={node.path} name={name} times={keyTimes(layer, node.path)} time={time} frame={frame} testId="motion-add-key-text.sourceText" readOnly={readOnly} />
        <span className="motion-prop-name kui-muted">{name}</span>
      </div>
      <Textarea
        ref={box}
        value={text}
        autoSize={{ minRows: 2, maxRows: 8 }}
        aria-label={t('text.content')}
        placeholder={t('text.content')}
        readOnly={readOnly}
        undoTyping="steps"
        // Cmd/Ctrl+Z and Redo are the editor's only while nothing was typed in this visit: the box
        // then follows the document, and typing after it is a visit of its own. Once typed, they
        // stay within this visit (the typing is a step of the document already, sent as it was
        // typed): with the typing all undone, they do nothing.
        fallthroughWhen="untouched"
        onUndoFallthrough={() => through('edit.undo')}
        onRedoFallthrough={() => through('edit.redo')}
        onFocus={() => {
          sessions += 1
          typing.current = { gesture: `text-${layer.id}-${sessions}`, from: value }
        }}
        onChange={(event) => {
          if (!typing.current) {
            sessions += 1
            typing.current = { gesture: `text-${layer.id}-${sessions}`, from: value }
          }
          if (live && composing.current) setText(event.target.value)
          else replace(event.target.value, typing.current.gesture)
        }}
        onCompositionStart={() => { composing.current = true }}
        onCompositionEnd={event => {
          composing.current = false
          if (live && typing.current) replace(event.currentTarget.value, typing.current.gesture)
        }}
        data-text-layer={layer.id}
        onKeyDown={(event) => {
          if (event.key === 'Enter' && (event.metaKey || event.ctrlKey)) {
            event.preventDefault()
            event.currentTarget.blur()
          }
          if (event.key === 'Escape') {
            // Back to the text the box had when it took the focus, in the same undo step.
            event.preventDefault()
            if (typing.current) {
              replace(typing.current.from, typing.current.gesture)
            }
            event.currentTarget.blur()
          }
        }}
        onBlur={() => {
          typing.current = null
        }}
        data-testid="motion-text-content"
      />
    </div>
  )
}

/**
 * What `layer.tree` answers in `text` for a text layer: the character and paragraph settings of
 * the characters being edited (else the whole text), as `layer.setText` takes them; a setting that
 * differs across them is null and listed in `mixed`. `range` is the edited selection to give
 * `layer.setText`, null for the whole text.
 */
export type TextSelection = {
  character: Record<string, unknown>
  paragraph: Record<string, unknown>
  mixed: string[]
  range: [number, number] | null
  editing: boolean
  length: number
}

/** A labelled control in the Character and Paragraph grids. */
function Item({ label, children, wide }: { label: string; children: ReactNode; wide?: boolean }) {
  return (
    <div className="motion-text-item" data-wide={wide || undefined}>
      <span className="kui-muted">{label}</span>
      {children}
    </div>
  )
}

type Icon = typeof BoldIcon

/** The Character panel's switches: the `layer.setText` key each sets, its icon and its label key. */
const TOGGLES: ReadonlyArray<readonly [key: string, icon: Icon, label: string]> = [
  ['fauxBold', BoldIcon, 'text.fauxBold'],
  ['fauxItalic', ItalicIcon, 'text.fauxItalic'],
  ['allCaps', CaseUpperIcon, 'text.allCaps'],
  ['smallCaps', CaseSensitiveIcon, 'text.smallCaps'],
  ['superscript', SuperscriptIcon, 'text.superscript'],
  ['subscript', SubscriptIcon, 'text.subscript'],
]

/** The Paragraph panel's seven alignments (`justify`). */
const JUSTIFY: ReadonlyArray<readonly [value: string, icon: Icon, label: string]> = [
  ['left', TextAlignStartIcon, 'text.left'],
  ['center', TextAlignCenterIcon, 'text.center'],
  ['right', TextAlignEndIcon, 'text.right'],
  ['justifyLeft', TextJustifyStartIcon, 'text.justifyLeft'],
  ['justifyCenter', TextJustifyCenterIcon, 'text.justifyCenter'],
  ['justifyRight', TextJustifyEndIcon, 'text.justifyRight'],
  ['justifyAll', TextAlignJustifyIcon, 'text.justifyAll'],
]

/** A row of icon buttons, each pressed, not pressed or mixed (`aria-pressed`). */
function ToggleRow({ items, label, testId, readOnly }: { items: ReadonlyArray<{ id: string; icon: Icon; label: string; pressed: boolean | 'mixed'; onPress: () => void }>; label: string; testId: string; readOnly: boolean }) {
  return (
    <div className="motion-text-toggles" role="group" aria-label={label} data-testid={testId}>
      {items.map((item) => {
        const Shown = item.icon
        return (
          <IconButton
            key={item.id}
            icon={Shown}
            iconSize={14}
            size="2xs"
            className="motion-text-toggle"
            // `mixed` for a selection whose characters differ (IconButton's `pressed` is on or off).
            aria-pressed={item.pressed}
            label={item.label}
            disabled={readOnly}
            onClick={item.onPress}
            data-testid={`${testId}-${item.id}`}
          />
        )
      })}
    </div>
  )
}

/**
 * A text layer's Text section: the content box, then the Character settings (font family,
 * searchable, and style; size and leading, auto or set; tracking and kerning; fill and stroke with
 * its width; baseline shift and horizontal and vertical scale; faux bold and italic, all caps and
 * small caps, superscript and subscript) and the Paragraph settings (seven alignments, the left,
 * right and first-line indents, the space before and after). They show the characters being edited
 * on the canvas (the selected ones, or at a caret what the next typed text gets), else the whole
 * text; a setting that differs across them shows as mixed (an empty field with a dash, a striped
 * swatch, a half-pressed button). A change applies to the same characters, each one undo step
 * (`layer.setText` with their range).
 */
export function TextControls({ node, focusNow, onFocused, selection }: { node: TreeNode; focusNow: boolean; onFocused: () => void; selection: TextSelection | null }) {
  const { t } = useKitEditor()
  const { layer, readOnly } = usePanel()
  const source = (node.children ?? []).find((child) => child.match === 'sourceText')
  const fonts = useEngineQuery<Fonts>('text.fonts', {})
  const families = fonts?.families ?? []
  // The font search: words of a family's name that start with what is typed, whole-name prefixes first.
  const [fontQuery, setFontQuery] = useState('')
  const send = useSender('layer.setText')
  const sendScrub = useSender('layer.setText')
  if (!selection) return <div className="motion-text" data-testid="motion-text-controls">{source ? <ContentBox key={layer.id} node={source} focusNow={focusNow} onFocused={onFocused} /> : null}</div>
  const c = selection.character
  const p = selection.paragraph
  const mixed = new Set(selection.mixed)
  const num = (value: unknown, fallback = 0) => (typeof value === 'number' && Number.isFinite(value) ? value : fallback)
  const range = selection.range ? { range: selection.range } : {}
  const set = (params: Record<string, unknown>, gesture?: string) => (gesture ? sendScrub : send)({ layer: layer.id, ...range, ...params }, gesture)
  const family = typeof c.fontFamily === 'string' ? c.fontFamily : ''
  const style = typeof c.style === 'string' ? c.style : ''
  const styles = families.find((each) => each.fontFamily === family)?.styles ?? (style ? [style] : [])
  const size = num(c.fontSize, 72)
  const autoLeading = c.leading === 'auto'
  const leading = autoLeading ? size * 1.2 : num(c.leading, size * 1.2)
  const kerning = c.kerning === 'optical' ? 'optical' : c.kerning === 'metrics' ? 'metrics' : mixed.has('kerning') ? '' : 'manual'
  const flag = (key: string): boolean | 'mixed' => (mixed.has(key) ? 'mixed' : c[key] === true)
  const position = typeof c.verticalPosition === 'string' ? c.verticalPosition : 'baseline'
  // `percent`: the value is a ratio (1 = 100 %), shown and typed in percent.
  const field = (key: string, label: string, value: number, options: { min?: number; max?: number; decimals?: number; unit?: string; speed?: number; testId?: string; percent?: boolean } = {}) => (
    <Item label={label}>
      <ValueField
        value={options.percent ? value * 100 : value}
        mixed={mixed.has(key)}
        label={label}
        min={options.min}
        max={options.max}
        decimals={options.decimals ?? 1}
        unit={options.unit}
        speed={options.speed}
        readOnly={readOnly}
        onCommit={(next) => set({ [key]: options.percent ? next / 100 : next })}
        onScrub={(next, _final, gesture) => set({ [key]: options.percent ? next / 100 : next }, gesture)}
        testId={options.testId ?? `motion-text-${key}`}
      />
    </Item>
  )
  return (
    <div className="motion-text" data-testid="motion-text-controls" data-editing={selection.editing || undefined}>
      {source ? <ContentBox key={layer.id} node={source} focusNow={focusNow} onFocused={onFocused} /> : null}
      {selection.editing ? (
        <p className="kui-muted motion-text-scope" data-testid="motion-text-scope">
          {selection.range && selection.range[0] !== selection.range[1] ? t('text.scope.selection', { count: selection.range[1] - selection.range[0] }) : t('text.scope.caret')}
        </p>
      ) : null}
      <h4 className="motion-text-heading kui-muted">{t('text.character')}</h4>
      <div className="motion-text-grid">
        <Item label={t('text.font')} wide>
          <Combobox
            value={mixed.has('fontFamily') ? '' : family}
            label={t('text.font')}
            options={fontMatches(families, fontQuery).map((each) => ({ value: each.fontFamily, label: each.fontFamily, text: each.fontFamily }))}
            onSearch={setFontQuery}
            disabled={readOnly}
            onChange={(next) => {
              if (!next) return
              const nextStyles = families.find((entry) => entry.fontFamily === next)?.styles ?? []
              set({ fontFamily: next, style: nextStyles.includes(style) ? style : (nextStyles[0] ?? 'Regular') })
            }}
            className="motion-text-font"
            testId="motion-text-font"
          />
        </Item>
        <Item label={t('text.style')}>
          <Select value={mixed.has('style') ? '' : style} disabled={readOnly} onChange={(event) => set({ fontFamily: family, style: event.target.value })} data-testid="motion-text-style">
            {mixed.has('style') ? <option value="">{t('text.mixed')}</option> : null}
            {styles.map((name) => (
              <option key={name} value={name}>
                {name}
              </option>
            ))}
          </Select>
        </Item>
        {field('fontSize', t('text.size'), size, { min: 1, max: 5000, unit: 'px', testId: 'motion-text-size' })}
        <Item label={t('text.leading')}>
          <span className="motion-text-pair">
            <ValueField
              value={leading}
              mixed={mixed.has('leading')}
              label={t('text.leading')}
              min={0}
              max={5000}
              decimals={1}
              unit="px"
              readOnly={readOnly}
              onCommit={(next) => set({ leading: next })}
              onScrub={(next, _final, gesture) => set({ leading: next }, gesture)}
              testId="motion-text-leading"
            />
            <Button
              variant="ghost"
              size="2xs"
              className="motion-text-toggle motion-text-auto"
              aria-pressed={mixed.has('leading') ? 'mixed' : autoLeading}
              title={t('text.autoLeading')}
              disabled={readOnly}
              onClick={() => set({ leading: autoLeading ? Math.round(leading * 10) / 10 : 'auto' })}
              data-testid="motion-text-leading-auto"
            >
              {t('text.auto')}
            </Button>
          </span>
        </Item>
        {field('tracking', t('text.tracking'), num(c.tracking), { min: -1000, max: 10000, decimals: 0 })}
        <Item label={t('text.kerning')}>
          <Select value={kerning} disabled={readOnly} onChange={(event) => set({ kerning: event.target.value === 'manual' ? 0 : event.target.value })} data-testid="motion-text-kerning">
            {kerning === '' ? <option value="">{t('text.mixed')}</option> : null}
            <option value="metrics">{t('text.kerning.metrics')}</option>
            <option value="optical">{t('text.kerning.optical')}</option>
            <option value="manual">{t('text.kerning.none')}</option>
          </Select>
        </Item>
        <Item label={t('text.fill')}>
          <span className="motion-text-stroke">
            <ColorSwatch value={hexOf(c.fill)} mixed={mixed.has('fill')} label={t('text.fill')} readOnly={readOnly} onChange={(hex, final) => set({ fill: kdmColor(hex), applyFill: true }, final ? undefined : `fill-${layer.id}`)} testId="motion-text-fill" />
            <Button
              variant="ghost"
              size="2xs"
              className="motion-text-toggle motion-text-auto"
              aria-pressed={mixed.has('applyFill') ? 'mixed' : c.applyFill !== false}
              title={t('text.applyFill')}
              disabled={readOnly}
              onClick={() => set({ applyFill: c.applyFill === false })}
              data-testid="motion-text-apply-fill"
            >
              {mixed.has('applyFill') ? '—' : c.applyFill === false ? t('text.off') : t('text.on')}
            </Button>
          </span>
        </Item>
        <Item label={t('text.stroke')}>
          <span className="motion-text-stroke">
            <ColorSwatch value={hexOf(c.stroke)} mixed={mixed.has('stroke')} label={t('text.stroke')} readOnly={readOnly} onChange={(hex, final) => set({ stroke: kdmColor(hex), applyStroke: true }, final ? undefined : `stroke-${layer.id}`)} testId="motion-text-stroke" />
            <ValueField
              value={c.applyStroke === true ? num(c.strokeWidth) : 0}
              mixed={mixed.has('strokeWidth') || mixed.has('applyStroke')}
              label={t('text.strokeWidth')}
              min={0}
              max={1000}
              decimals={1}
              unit="px"
              readOnly={readOnly}
              onCommit={(next) => set({ strokeWidth: next, applyStroke: next > 0 })}
              onScrub={(next, _final, gesture) => set({ strokeWidth: next, applyStroke: next > 0 }, gesture)}
              testId="motion-text-stroke-width"
            />
          </span>
        </Item>
        {field('baselineShift', t('text.baselineShift'), num(c.baselineShift), { min: -5000, max: 5000, unit: 'px' })}
        {field('horizontalScale', t('text.horizontalScale'), num(c.horizontalScale, 1), { min: 1, max: 1000, unit: '%', percent: true })}
        {field('verticalScale', t('text.verticalScale'), num(c.verticalScale, 1), { min: 1, max: 1000, unit: '%', percent: true })}
        <Item label={t('text.styles')} wide>
          <ToggleRow
            label={t('text.styles')}
            testId="motion-text-toggles"
            readOnly={readOnly}
            items={TOGGLES.map(([key, icon, label]) => {
              const script = key === 'superscript' || key === 'subscript'
              const pressed = script ? (mixed.has('verticalPosition') ? 'mixed' : position === key) : flag(key)
              return { id: key, icon, label: t(label), pressed, onPress: () => set(script ? { verticalPosition: pressed === true ? 'baseline' : key } : { [key]: pressed !== true }) }
            })}
          />
        </Item>
      </div>
      <h4 className="motion-text-heading kui-muted">{t('text.paragraph')}</h4>
      <div className="motion-text-grid">
        <Item label={t('text.align')} wide>
          <ToggleRow
            label={t('text.align')}
            testId="motion-text-align"
            readOnly={readOnly}
            items={JUSTIFY.map(([value, icon, label]) => ({
              id: value,
              icon,
              label: t(label),
              pressed: mixed.has('justify') ? false : p.justify === value,
              onPress: () => set({ justify: value }),
            }))}
          />
        </Item>
        {paraField('indentLeft', t('text.indentLeft'))}
        {paraField('indentRight', t('text.indentRight'))}
        {paraField('indentFirstLine', t('text.indentFirst'))}
        {paraField('spaceBefore', t('text.spaceBefore'))}
        {paraField('spaceAfter', t('text.spaceAfter'))}
      </div>
    </div>
  )

  function paraField(key: string, label: string) {
    return (
      <Item label={label} key={key}>
        <ValueField
          value={num(p[key])}
          mixed={mixed.has(key)}
          label={label}
          min={-5000}
          max={5000}
          decimals={1}
          unit="px"
          readOnly={readOnly}
          onCommit={(next) => set({ [key]: next })}
          onScrub={(next, _final, gesture) => set({ [key]: next }, gesture)}
          testId={`motion-text-${key}`}
        />
      </Item>
    )
  }
}
