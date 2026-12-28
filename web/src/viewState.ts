/**
 * The person's view of the project (Kit UI protocol section 7n, capability `view-state`), kept by
 * the host per person and device, never in the file: the composition shown (`page`,
 * `comp:<item id>`), the viewer's camera (`x`, `y`: the composition point at the view's top-left
 * corner; `zoom`) and Motion's own `time` (the current time, seconds). Read when the project
 * opens: the kept composition is opened when it is still there (else the first one stays), then
 * the camera and the time are put back. Written a second after the view stops changing, when
 * another composition is shown, when the page goes away and after each save (`useKitSession`'s
 * `viewState`). A read-only person's view is kept too; a write the host refuses changes nothing
 * else.
 */
import { useCallback, useEffect, useRef, useState } from 'react'
import { readViewState, writeViewState, type HostConnection, type KitViewState } from '@kition/base/editor'

export type Camera = { x: number; y: number; zoom: number }
export type MotionViewState = { v: 1; page?: string; camera?: Camera; time?: number }

/** How long the view rests before it is written, ms. */
export const VIEW_STATE_PAUSE_MS = 1000

/** How many frames the kept view waits for the kept composition to show. */
const SHOW_FRAMES = 240

const finite = (value: unknown): value is number => typeof value === 'number' && Number.isFinite(value)

/** The `page` of composition item `id`. */
export const compPage = (id: number) => `comp:${id}`

/** The composition item id of a kept `page`, or null. */
export function pageComp(page: string | undefined): number | null {
  const match = /^comp:(\d+)$/.exec(page ?? '')
  return match ? Number(match[1]) : null
}

/** A kept view state, or null for anything else (another version, a malformed one). */
export function parseViewState(state: unknown): MotionViewState | null {
  const value = state as { v?: unknown; page?: unknown; camera?: { x?: unknown; y?: unknown; zoom?: unknown }; time?: unknown } | null
  if (!value || typeof value !== 'object' || value.v !== 1) return null
  const out: MotionViewState = { v: 1 }
  if (typeof value.page === 'string' && pageComp(value.page) !== null) out.page = value.page
  const camera = value.camera
  if (camera && finite(camera.x) && finite(camera.y) && finite(camera.zoom) && camera.zoom > 0) out.camera = { x: camera.x, y: camera.y, zoom: camera.zoom }
  if (finite(value.time) && value.time >= 0) out.time = value.time
  return out
}

type Options = {
  host: HostConnection
  /** The open engine (a new one is a new project). */
  doc: unknown
  /** The composition shown, by item id (null before one is). */
  comp: number | null
  /** The current time, seconds. */
  time: number | null
  /** Opens composition item `id` (`comp.open`: the person's view, no edit); fails when it is gone. */
  open: (id: number) => Promise<unknown>
  /** Puts the viewer's camera back (zoom, then the top-left point) for composition `comp`, which
   * then opens with that camera instead of fitted. */
  place: (camera: Camera, comp: number | null) => void
  /** Moves the current time. */
  seek: (seconds: number) => void
  /** The viewer's camera now, or null before it is laid out. */
  camera: () => Camera | null
}

export type MotionViewStateKeeper = {
  /** The viewer's view moved: written once it rests. */
  moved: () => void
  /** The view as kept now, for `useKitSession`'s `viewState` (undefined until it was read). */
  current: () => KitViewState | undefined
}

/** Reads the kept view as a project opens and keeps the person's view as it changes. */
export function useMotionViewState({ host, doc, comp, time, open, place, seek, camera }: Options): MotionViewStateKeeper {
  const path = host.init.document.path
  // A host that keeps no view state (no capability `view-state`) has nothing to read or write.
  const keeps = host.files.viewState !== undefined
  const [restored, setRestored] = useState<unknown>(null)
  const reading = useRef<unknown>(null)
  const latest = useRef({ comp, time, open, place, seek, camera })
  latest.current = { comp, time, open, place, seek, camera }
  const ready = keeps && doc !== null && restored === doc
  const readyRef = useRef(ready)
  readyRef.current = ready

  // Read once per opened project, once a composition shows; open the kept one when it is there.
  const shown = comp !== null
  useEffect(() => {
    if (!keeps || !doc || !shown || reading.current === doc) return
    reading.current = doc
    let current = true
    void (async () => {
      const kept = parseViewState((await readViewState(host.files, path))?.state ?? null)
      const wanted = pageComp(kept?.page)
      let same = wanted === null || wanted === latest.current.comp
      if (!same && wanted !== null) {
        same = await latest.current.open(wanted).then(
          () => true,
          () => false,
        )
      }
      if (!current) return
      // A camera belongs to its composition: one that is gone keeps the viewer's own (fitted) view.
      const after = () => {
        if (!current) return
        if (same && kept?.camera) latest.current.place(kept.camera, wanted ?? latest.current.comp)
        if (same && kept?.time !== undefined) latest.current.seek(kept.time)
        setRestored(doc)
      }
      // Once the kept composition shows (its state can come a few frames after `comp.open`), after
      // the opened composition's own fit (two frames).
      let frames = 0
      const shows = () => {
        if (!current) return
        if (wanted !== null && same && latest.current.comp !== wanted && frames++ < SHOW_FRAMES) {
          requestAnimationFrame(shows)
          return
        }
        requestAnimationFrame(() => requestAnimationFrame(after))
      }
      shows()
    })()
    return () => {
      current = false
      if (reading.current === doc) reading.current = null
    }
  }, [doc, host, keeps, shown, path])

  const current = useCallback((): KitViewState | undefined => {
    if (!readyRef.current) return undefined
    const { comp: id, time: now, camera: view } = latest.current
    const seen = view()
    const state: MotionViewState = {
      v: 1,
      ...(id !== null ? { page: compPage(id) } : {}),
      ...(seen ? { camera: { x: seen.x, y: seen.y, zoom: seen.zoom } } : {}),
      ...(now !== null && finite(now) ? { time: now } : {}),
    }
    return { state }
  }, [])

  const written = useRef<string | null>(null)
  const write = useCallback(() => {
    const value = keeps ? current() : undefined
    if (!value) return
    const text = JSON.stringify(value.state)
    if (text === written.current) return
    written.current = text
    void writeViewState(host.files, path, value)
  }, [current, host, keeps, path])

  const timer = useRef<number | null>(null)
  const moved = useCallback(() => {
    if (!keeps || !readyRef.current) return
    if (timer.current !== null) window.clearTimeout(timer.current)
    timer.current = window.setTimeout(() => {
      timer.current = null
      write()
    }, VIEW_STATE_PAUSE_MS)
  }, [keeps, write])

  // Another composition shown: written at once.
  useEffect(() => {
    if (ready) write()
  }, [comp, ready, write])

  // The page going away (closed, reloaded, hidden): written at once.
  useEffect(() => {
    const away = () => {
      if (timer.current !== null) window.clearTimeout(timer.current)
      timer.current = null
      write()
    }
    const hidden = () => {
      if (document.visibilityState === 'hidden') away()
    }
    window.addEventListener('pagehide', away)
    document.addEventListener('visibilitychange', hidden)
    return () => {
      window.removeEventListener('pagehide', away)
      document.removeEventListener('visibilitychange', hidden)
      away()
    }
  }, [write])

  return { moved, current }
}
