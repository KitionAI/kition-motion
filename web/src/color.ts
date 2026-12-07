/**
 * A colour as the engine stores, takes and answers it: kition-sdk's shared `kdm.Color`. A motion
 * colour is an sRGB colour, `{ rgb: '#RRGGBB' }`, with `alpha` (0 to 1) when it is not opaque.
 */
export type KdmColor = { readonly rgb: string; readonly alpha?: number }

/** `#rrggbb` (and an opacity below 1) as a `kdm.Color`. */
export const kdmColor = (hex: string, alpha = 1): KdmColor => (alpha < 1 ? { rgb: hex.toUpperCase(), alpha } : { rgb: hex.toUpperCase() })

/** The `#RRGGBB` of a `kdm.Color` (`fallback` for none). */
export const hexOf = (color: KdmColor | null | undefined, fallback = '#000000') => (color && typeof color.rgb === 'string' ? color.rgb : fallback)

/** A `kdm.Color` as [r, g, b, a], each 0 to 1. */
export const rgbaOf = (color: KdmColor | null | undefined): [number, number, number, number] => {
  const hex = hexOf(color).replace('#', '')
  const channel = (at: number) => parseInt(hex.slice(at, at + 2), 16) / 255
  return [channel(0), channel(2), channel(4), color?.alpha ?? 1]
}

/** [r, g, b(, a)], each 0 to 1, as a `kdm.Color`, 8 bits a channel. */
export const kdmOfRgba = (c: readonly number[]): KdmColor => {
  const byte = (v: number) => Math.round(Math.min(1, Math.max(0, v)) * 255).toString(16).padStart(2, '0')
  return kdmColor(`#${byte(c[0] ?? 0)}${byte(c[1] ?? 0)}${byte(c[2] ?? 0)}`, c[3] ?? 1)
}
