import type { ComponentType } from 'react'
import { MenuItem, SubMenu, useKitEditor } from '@kition/base/editor'

/**
 * The colour labels a layer, a project item or a keyframe carries (their words, as the project
 * stores them and `edit.label` and `project.setLabel` take them) and their colours (the engine's own).
 */
export const LABELS: ReadonlyArray<readonly [word: string, hex: string]> = [
  ['none', '#505050'],
  ['red', '#b53838'],
  ['yellow', '#e4d84c'],
  ['aqua', '#a9cbc7'],
  ['pink', '#e5bcc9'],
  ['lavender', '#a9a9ca'],
  ['peach', '#e7c19e'],
  ['seaFoam', '#b3c7b3'],
  ['blue', '#677de0'],
  ['green', '#4aa44c'],
  ['purple', '#8e2c9a'],
  ['orange', '#e8920d'],
  ['brown', '#7f452a'],
  ['fuchsia', '#f46dd6'],
  ['cyan', '#3da2a5'],
  ['sandstone', '#a89677'],
  ['darkGreen', '#1e401e'],
]

/**
 * The label the editor gives a new layer it makes, by kind (`setLayerNames`' `labels`): a calm
 * colour each, so the timeline groups the kinds at a glance; footage keeps its project item's
 * label and a precomposition the engine's. Layers already in a document keep theirs.
 */
export const NEW_LAYER_LABELS: Readonly<Record<string, string>> = {
  text: 'peach',
  shape: 'blue',
  solid: 'seaFoam',
  adjustment: 'green',
  null: 'brown',
  camera: 'cyan',
  light: 'orange',
}

/** A label's key in ids and strings: its word with a capital (`seaFoam` is `SeaFoam`). */
export const labelKey = (word: string) => word.charAt(0).toUpperCase() + word.slice(1)

/** A label's English name (`seaFoam` is `Sea Foam`). */
export const labelName = (word: string) => labelKey(word).replace(/([a-z])([A-Z])/g, '$1 $2')

/** The Layer menu's Label rows: `kit:label-<Word>`. */
export const labelRow = (word: string) => `kit:label-${labelKey(word)}`

/** A label's colour, or null for none (or a word the editor does not know). */
export function labelHex(word: string | undefined): string | null {
  if (!word || word === 'none') return null
  return LABELS.find(([each]) => each === word)?.[1] ?? null
}

/**
 * A label's row icon: a tick where it is the current label (a blank of the same width elsewhere,
 * so the names line up), then the colour's square; the tick never takes the square's place.
 */
const swatches = new Map<string, ComponentType<{ size?: number }>>()
function swatch(hex: string, current: boolean) {
  const key = `${hex} ${current}`
  let found = swatches.get(key)
  if (!found) {
    found = ({ size = 14 }: { size?: number }) => (
      <span className="motion-label-icon" data-current={current || undefined} aria-hidden="true">
        <span className="motion-label-tick">{current ? '✓' : ''}</span>
        <span className="motion-label-swatch" style={{ width: size - 2, height: size - 2, background: hex }} />
      </span>
    )
    swatches.set(key, found)
  }
  return found
}

/**
 * The menu bar's Layer ▸ Label rows (`kit:label-<name>`, drawn by the SDK without an icon): each
 * colour's square before its name, from a style sheet keyed by the rows' Kit UI ids; the current
 * one is ticked by the menu's own check mark (`checked`).
 */
export const LABEL_ROW_STYLES = LABELS.map(([word, hex]) => `.kui-menu-item[data-kit-ui-id="control:label-${labelKey(word)}"] > span:last-of-type::before { background: ${hex}; }`).join('\n')

/** The label every selected layer has, or null (none selected, or several labels). */
export function currentLabel(layers: ReadonlyArray<{ selected: boolean; label: string }>): string | null {
  const chosen = layers.filter((layer) => layer.selected)
  return chosen.length && chosen.every((layer) => layer.label === chosen[0].label) ? chosen[0].label : null
}

/**
 * A Label submenu: each colour with its square (a tick beside the square where `current` is it),
 * then Select Label Group when `onSelectGroup` is given. `onLabel` sets the label (one undo step).
 */
export function LabelMenu({ current, onLabel, onSelectGroup, testId }: { current?: string; onLabel: (word: string) => void; onSelectGroup?: () => void; testId: string }) {
  const { t } = useKitEditor()
  return (
    <SubMenu label={t('label.menu')} path={`${testId}/label`} testId={`${testId}-label`}>
      {LABELS.map(([word, hex]) => (
        <MenuItem key={word} icon={swatch(hex, current === word) as never} label={t(`label.${labelKey(word)}`)} onSelect={() => onLabel(word)} testId={`${testId}-label-${labelKey(word)}`} />
      ))}
      {onSelectGroup ? <MenuItem label={t('label.selectGroup')} onSelect={onSelectGroup} testId={`${testId}-label-group`} /> : null}
    </SubMenu>
  )
}
