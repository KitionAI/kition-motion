import { useEffect, useState } from 'react'
import { CommentMarker, useFrameComments, useKitEditor } from '@kition/sdk/editor'
import { useView } from './CanvasGuides'
import type { ViewStore } from './CanvasScrollbars'
import { secondsOrNull } from './ticks'

/** A pin's size (Tessera's `CommentMarker`); pins on one spot step aside by this. */
const PIN = 24

/** Where `comment.list` says a thread shows: its composition, time (seconds here; the engine answers ticks) and point (composition pixels). */
type Shown = { readonly id: string; readonly comp?: number; readonly time?: number; readonly at?: readonly [number, number] }

/**
 * Where each thread shows now, from the engine's `comment.list` (the frame's threads keep only
 * what its panel needs): read again when the threads, the project or the time change.
 */
function usePlaces(threads: unknown, time: number | null): ReadonlyMap<string, Shown> {
  const { query, session } = useKitEditor()
  const revision = session.change?.revision
  const [places, setPlaces] = useState<ReadonlyMap<string, Shown>>(new Map())
  useEffect(() => {
    let current = true
    void query<{ threads?: Shown[] }>('comment.list', {}).then((answer) => {
      if (current) setPlaces(new Map((answer?.threads ?? []).map((thread) => [String(thread.id), { ...thread, time: secondsOrNull(thread.time) ?? undefined }])))
    }).catch(() => undefined)
    return () => { current = false }
  }, [query, threads, revision, time])
  return places
}

/**
 * The comment pins of the composition shown (KitCommon CM-C8): Tessera's `CommentMarker` for each
 * open thread (the editor frame's threads, `comment.list`) at the point the engine places it
 * (`at`: on its first layer's box at the current time, so it follows the layer, or a point of the
 * composition), its bottom-left corner on the spot. A press goes to the thread's time and opens
 * it in the comments panel. The pins are page elements over the canvas: never in the rendered
 * frames, so exports have none.
 */
export function CommentPins({ views, comp, time, onSeek }: { views: ViewStore; comp: number | null; time: number | null; onSeek: (seconds: number) => void }) {
  const comments = useFrameComments()
  const places = usePlaces(comments?.threads, time)
  const view = useView(views)
  if (!comments || comp === null || !view || !(view.zoom > 0) || !comments.threads.length) return null
  const taken = new Map<string, number>()
  const pins = comments.threads.flatMap((thread) => {
    const shown = places.get(thread.id)
    if (!shown || thread.resolved || !shown.at || shown.comp !== comp) return []
    const x = (shown.at[0] - view.x) * view.zoom
    const y = (shown.at[1] - view.y) * view.zoom
    if (x < -PIN || y < 0 || x > view.width + PIN || y > view.height + PIN) return []
    const key = `${Math.round(x)},${Math.round(y)}`
    const stack = taken.get(key) ?? 0
    taken.set(key, stack + 1)
    return [{ thread: thread.id, x: x + stack * (PIN + 2), y, time: shown.time }]
  })
  if (!pins.length) return null
  return (
    <div className="motion-comment-pins" data-testid="motion-comment-pins">
      {pins.map(({ thread, x, y, time: at }) => {
        const props = comments.markerProps(thread)
        return props ? (
          <span
            key={thread}
            className="motion-comment-pin"
            data-thread={thread}
            style={{ left: x, top: y }}
            onPointerDown={(event) => {
              event.stopPropagation()
              if (typeof at === 'number') onSeek(at)
            }}
            onDoubleClick={(event) => event.stopPropagation()}
            onContextMenu={(event) => event.stopPropagation()}
          >
            <CommentMarker {...props} />
          </span>
        ) : null
      })}
    </div>
  )
}
