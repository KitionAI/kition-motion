import type { MotionLayer } from '../motion'
import type { Side } from './interp'

export type Ease = { speed: number; influence: number } | null
export type GraphKey = { compTime: number; layerTime: number; value: number[]; in: Side; out: Side; inEase: Ease[]; outEase: Ease[] }

/** A change to any of these values needs fresh graph targets, even with the same selection. */
export function graphTargetsKey(layers: readonly MotionLayer[]) {
  return JSON.stringify(layers.filter((layer) => layer.selected).map((layer) => [
    layer.id, layer.name, layer.kind, layer.switches.threeD, layer.stretch,
    layer.animated.map((property) => [property.path, property.name, property.percent]),
  ]))
}

/** The graph shows change per composition second. Speed along a path has no direction. */
export function graphKeys(keys: GraphKey[], stretch: number, spatial: boolean) {
  if (stretch === 1) return keys
  const scale = spatial ? Math.abs(stretch) : stretch
  const convert = (ease: Ease) => ease && { ...ease, speed: ease.speed / scale }
  const result = keys.map((key) => {
    const inEase = key.inEase.map(convert)
    const outEase = key.outEase.map(convert)
    return stretch < 0
      ? { ...key, in: key.out, out: key.in, inEase: outEase, outEase: inEase }
      : { ...key, inEase, outEase }
  })
  return stretch < 0 ? result.reverse() : result
}

/** Write the dragged side and speed in layer time. Influence is a fraction of the segment. */
export function layerEase(side: 'in' | 'out', ease: NonNullable<Ease>, stretch: number, spatial: boolean) {
  return {
    side: stretch < 0 ? (side === 'out' ? 'in' : 'out') : side,
    speed: ease.speed * (spatial ? Math.abs(stretch) : stretch),
    influence: ease.influence,
  }
}
