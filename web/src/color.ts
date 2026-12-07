/**
 * A colour as the engine stores, takes and answers it: kition-sdk's shared `kdm.Color`. A motion
 * colour is `{ rgb: '#RRGGBB' }` on the 8-bit grid and `{ rgbFloat: [r, g, b] }` otherwise (a channel
 * between the grid's steps, above 1 or below 0), with `alpha` (0 to 1) when it is not opaque.
 */
export type KdmColor = ({ readonly rgb: string } | { readonly rgbFloat: readonly [number, number, number] }) & { readonly alpha?: number }

/** `#rrggbb` (and an opacity below 1) as a `kdm.Color`. */
export const kdmColor = (hex: string, alpha = 1): KdmColor => (alpha < 1 ? { rgb: hex.toUpperCase(), alpha } : { rgb: hex.toUpperCase() })

/** A `kdm.Color` (or anything else) as [r, g, b, a], 1 being nominal white; `null` when it is not one. */
export const rgbaOrNull = (color: unknown): [number, number, number, number] | null => {
  if (!color || typeof color !== 'object') return null
  const c = color as { rgb?: unknown; rgbFloat?: unknown; gray?: unknown; alpha?: unknown }
  const alpha = typeof c.alpha === 'number' ? c.alpha : 1
  if (typeof c.rgb === 'string' && /^#[0-9a-fA-F]{6}$/.test(c.rgb)) {
    const channel = (at: number) => parseInt((c.rgb as string).slice(at, at + 2), 16) / 255
    return [channel(1), channel(3), channel(5), alpha]
  }
  if (Array.isArray(c.rgbFloat) && c.rgbFloat.length === 3) return [Number(c.rgbFloat[0]) || 0, Number(c.rgbFloat[1]) || 0, Number(c.rgbFloat[2]) || 0, alpha]
  if (typeof c.gray === 'number') return [c.gray, c.gray, c.gray, alpha]
  return null
}

/** A `kdm.Color` as [r, g, b, a], 1 being nominal white (opaque black for none). */
export const rgbaOf = (color: unknown): [number, number, number, number] => rgbaOrNull(color) ?? [0, 0, 0, 1]

/** The `#RRGGBB` of a `kdm.Color`, each channel clamped to 0 to 1 (`fallback` for none). */
export const hexOf = (color: unknown, fallback = '#000000') => {
  const c = rgbaOrNull(color)
  if (!c) return fallback
  const byte = (v: number) => Math.round(Math.min(1, Math.max(0, v)) * 255).toString(16).toUpperCase().padStart(2, '0')
  return `#${byte(c[0])}${byte(c[1])}${byte(c[2])}`
}

/** [r, g, b(, a)], 1 being nominal white, as a `kdm.Color`: `rgb` on the 8-bit grid, `rgbFloat` otherwise. */
export const kdmOfRgba = (c: readonly number[]): KdmColor => {
  const rgb: [number, number, number] = [c[0] ?? 0, c[1] ?? 0, c[2] ?? 0]
  const alpha = c[3] ?? 1
  const onGrid = rgb.every((v) => v >= 0 && v <= 1 && Math.abs(v - Math.round(v * 255) / 255) <= 1e-6)
  if (!onGrid) return alpha < 1 ? { rgbFloat: rgb, alpha } : { rgbFloat: rgb }
  const byte = (v: number) => Math.round(v * 255).toString(16).padStart(2, '0')
  return kdmColor(`#${byte(rgb[0])}${byte(rgb[1])}${byte(rgb[2])}`, alpha)
}
