/**
 * The engine's time unit at its boundary. The engine takes and answers every time and duration as
 * ticks (kition-sdk's `kdm.Tick`: a whole number, 254,016,000,000 a second); the editor keeps its
 * own times in seconds for display and arithmetic, and converts here, where it calls the engine
 * and where it reads what the engine answers.
 */
export const TICKS_PER_SECOND = 254_016_000_000

/** Seconds as the nearest tick: exact for a frame's time at any frame rate, whose tick is whole. */
export function ticks(seconds: number): number {
  return Math.round(seconds * TICKS_PER_SECOND)
}

/** A tick count the engine answered, in seconds; anything that is not a number is `fallback`. */
export function secondsOf(value: unknown, fallback = 0): number {
  return typeof value === 'number' && Number.isFinite(value) ? value / TICKS_PER_SECOND : fallback
}

/** A tick count the engine answered, in seconds, or null when it gave none. */
export function secondsOrNull(value: unknown): number | null {
  return typeof value === 'number' && Number.isFinite(value) ? value / TICKS_PER_SECOND : null
}
