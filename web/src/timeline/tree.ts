import type { MotionLayer } from '../motion'
import { secondsOf } from '../ticks'

/** A group or a property of `layer.tree`: groups have `children`, properties a `kind` and a `value`. */
export type TreeNode = {
  name: string
  path: string
  uid?: number
  match?: string
  kind?: string
  value?: unknown
  keys?: Array<{ time: number }>
  children?: TreeNode[]
  /** An applied effect's id (`ec.blur.gaussian`), on its group. */
  effect?: string
  /** Whether a group (an effect, a mask, a shape group) is switched on. */
  enabled?: boolean
  /** A drop-down's options: what the property holds (`value`, an option's word, or a mask's number) and what it shows (`label`). */
  options?: Array<{ value: string | number; label: string }>
  /** A ratio (1 = 100 %, Opacity, Scale): its value and range are fractions, shown and typed in percent. */
  percent?: boolean
  /** A number's range, slider range and decimals, when the engine declares them. */
  range?: { min: number | null; max: number | null; sliderMin: number | null; sliderMax: number | null; decimals: number }
  /** A text property's character and paragraph settings at the asked time. */
  style?: TextStyle
  /** A mask group's mode and whether it is inverted. */
  mask?: { mode: string; inverted: boolean }
  /** The property's expression, when it has one, and whether it is on. */
  expression?: string
  expressionEnabled?: boolean
}

/** A text layer's character and paragraph settings, as `layer.tree` reports them on its Source Text. */
export type TextStyle = {
  fontFamily: string
  style: string
  fontSize: number
  fill: number[]
  stroke: number[]
  strokeWidth: number
  applyFill: boolean
  applyStroke: boolean
  tracking: number
  leading: number
  autoLeading: boolean
  justify: 'left' | 'center' | 'right' | 'other'
}

/** What a layer's twirl shows: its whole property tree, or only some properties (the U, P, S, R, T keys). */
export type Twirl = { kind: 'tree' } | { kind: 'only'; key: string; paths: readonly string[] | 'animated'; waveform?: boolean }

/** One row under a layer: a group that opens and closes, or a property. */
export type PropertyRow = { kind: 'group'; node: TreeNode; depth: number; open: boolean } | { kind: 'property'; node: TreeNode; depth: number } | { kind: 'waveform'; node: TreeNode; depth: number }

/** A layer's Audio group: its Waveform row shows under Audio Levels (LL, or the group twirled open). */
const AUDIO = 'audio'

/**
 * The properties the solo keys show (A, P, S, R, T); R on a 3D layer also shows Orientation and the
 * X and Y Rotation (a 2D layer hides those, see `shown`).
 */
export const SOLO_PATHS: Record<string, readonly string[]> = {
  KeyA: ['transform/origin'],
  KeyP: ['transform/position'],
  KeyS: ['transform/scale'],
  KeyR: ['transform/orientation', 'transform/rotationX', 'transform/rotationY', 'transform/rotation'],
  KeyT: ['transform/opacity'],
}

/** Groups and properties only a 3D layer has: hidden on a 2D layer. */
const THREE_D_ONLY = new Set(['materialOptions', 'geometryOptions', 'transform/orientation', 'transform/rotationX', 'transform/rotationY'])

/** The groups open until the person closes them. */
const OPEN_BY_DEFAULT = new Set(['transform'])

/** Whether the group at `path` is open: its default, flipped when the person toggled it. */
export function groupOpen(path: string, toggled: boolean) {
  return OPEN_BY_DEFAULT.has(path) !== toggled
}

/** Whether a layer is in 3D: its 3D switch is on, or it is a camera or a light (always 3D). */
export function isThreeD(layer: MotionLayer) {
  return layer.switches.threeD || layer.kind === 'camera' || layer.kind === 'light'
}

/** Whether a 2D layer shows the node (a 3D layer shows everything). */
export function shown(node: TreeNode, layer: MotionLayer) {
  return isThreeD(layer) || !THREE_D_ONLY.has(node.path)
}

/** Whether a group has anything to show (an empty Masks or Effects group is not drawn). */
function hasContent(node: TreeNode, layer: MotionLayer): boolean {
  return (node.children ?? []).some((child) => shown(child, layer) && (child.children ? hasContent(child, layer) : true))
}

// A moved draft may now live under a closed group. Reveal it for the duration
// of the edit without changing which groups the person explicitly opened.
function containsProperty(node: TreeNode, uid: number): boolean {
  return node.uid === uid || (node.children?.some((child) => containsProperty(child, uid)) ?? false)
}

/** The rows a twirled layer shows, top to bottom. `toggled` holds the group paths the person flipped. */
export function propertyRows(root: TreeNode, layer: MotionLayer, twirl: Twirl, toggled: ReadonlySet<string>, editing?: number): PropertyRow[] {
  const rows: PropertyRow[] = []
  if (twirl.kind === 'only') {
    const wanted = new Set(twirl.paths === 'animated' ? layer.animated.map((property) => property.path) : twirl.paths)
    const visit = (node: TreeNode) => {
      for (const child of node.children ?? []) {
        if (!shown(child, layer)) continue
        if (child.children) visit(child)
        else if (wanted.has(child.path)) rows.push({ kind: 'property', node: child, depth: 0 })
      }
    }
    visit(root)
    // LL: the Audio Levels and, under them, the layer's waveform.
    const audio = twirl.waveform ? root.children?.find((child) => child.path === AUDIO) : undefined
    if (audio) rows.push({ kind: 'waveform', node: audio, depth: 0 })
    return rows
  }
  const visit = (node: TreeNode, depth: number) => {
    for (const child of node.children ?? []) {
      if (!shown(child, layer)) continue
      if (!child.children) {
        rows.push({ kind: 'property', node: child, depth })
        continue
      }
      if (!hasContent(child, layer)) continue
      const open = groupOpen(child.path, toggled.has(child.path)) || (editing != null && containsProperty(child, editing))
      rows.push({ kind: 'group', node: child, depth, open })
      if (open) visit(child, depth + 1)
      if (open && child.path === AUDIO) rows.push({ kind: 'waveform', node: child, depth: depth + 1 })
    }
  }
  visit(root, 0)
  return rows
}

/** The numbers of a property the timeline edits: a 2D layer shows x and y of a 3D value; a time (ticks) in seconds. */
export function editableNumbers(node: TreeNode, layer: MotionLayer): number[] | null {
  const k = node.percent ? 100 : 1
  if (node.kind === 'scalar' && typeof node.value === 'number') return [node.value * k]
  if (node.kind === 'time' && typeof node.value === 'number') return [secondsOf(node.value)]
  if ((node.kind === 'vec2' || node.kind === 'vec3') && Array.isArray(node.value) && node.value.every((part) => typeof part === 'number')) {
    const parts = (node.value as number[]).map((part) => part * k)
    return isThreeD(layer) ? parts : parts.slice(0, 2)
  }
  return null
}

/** A number as the property stores it, from the number its field shows ([`editableNumbers`]): a ratio's percent as a fraction. */
export function storedNumber(node: TreeNode, shown: number): number {
  return node.percent ? shown / 100 : shown
}

/** Each node's parent group in `root`, by path. */
export function parentsOf(root: TreeNode): Map<string, TreeNode> {
  const parents = new Map<string, TreeNode>()
  const visit = (node: TreeNode, depth: number) => {
    if (depth > 32) return
    for (const child of node.children ?? []) {
      parents.set(child.path, node)
      visit(child, depth + 1)
    }
  }
  visit(root, 0)
  return parents
}

/** The effect a node belongs to: its nearest group with an effect id. */
export function effectOf(path: string, parents: ReadonlyMap<string, TreeNode>): string | undefined {
  let node = parents.get(path)
  for (let depth = 0; node && depth < 32; depth += 1) {
    if (node.effect) return node.effect
    node = parents.get(node.path)
  }
  return undefined
}
