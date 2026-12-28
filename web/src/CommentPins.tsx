import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type MutableRefObject, type PointerEvent as ReactPointerEvent, type ReactNode } from 'react'
import { CommentMarker, ContextMenu, MenuItem, useFrameComments, useKitEditor, type CommentAnchor, type CommentsController, type ContextMenuPoint, type KitEngine } from '@kition/base/editor'
import { useView } from './CanvasGuides'
import type { ViewStore } from './CanvasScrollbars'
import { sceneOf, type Box, type Scene } from './collaboration'
import { timecode } from './motion'
import { secondsOrNull, ticks } from './ticks'
import { compPage } from './viewState'

/*
 * Comments in the composition (KitCommon CM-C; comments-by-hand-1216). Every thread has a time
 * (`anchor.time`, the frame it is about):
 * - the time ruler marks it at that time, and a thread on layers is marked on their rows too;
 * - the viewer's pin (a layer's box's top-right corner, or the thread's point) shows only while the
 *   current time is near the thread's (`NEAR_SECONDS`), or while the thread is the selected one;
 * - a resolved thread has no mark unless it is the selected one;
 * - a press on a mark shows the thread beside the mark (`markers: 'kit'`), selects it, and goes to
 *   its time; the thread beside a pin opens to the pin's right, off the layer the pin is on.
 * While a new comment is written its place stays marked: the layers outlined in the viewer and on
 * their rows, the point as a dashed pin, the time on the ruler. With nothing selected, New Comment
 * opens the field without a place (its label says to press the picture, its Send is held) and asks
 * for a place in the picture (the draft's `ask`): a press there puts the comment on that point at
 * the time asked, choosing a layer puts it on that layer; Escape cancels the comment. A comment is
 * never put where the person did not point (no middle of the view; plan 5.2 D1, D5).
 */

/** A pin's size (Tessera's `CommentMarker`); pins on one spot step aside by this. */
const PIN = 24

/**
 * How near the current time must be to a thread's time for its pin to show in the viewer: within
 * half a second before or after it (at least the frame itself). A thread without a time shows at
 * every time.
 */
export const NEAR_SECONDS = 0.5

/** Whether a thread at `at` (seconds, or null for none) is near the current time `now`. */
export function nearTime(at: number | null, now: number | null, frame = 0): boolean {
  if (at === null || now === null) return true
  return Math.abs(now - at) <= Math.max(NEAR_SECONDS, frame / 2) + 1e-9
}

/** The composition, time in ticks and point in composition pixels returned by `comment.list`. */
export type CommentPlace = {
  readonly id: string
  readonly comp?: number
  readonly layer?: number
  readonly time?: number
  readonly at?: readonly [number, number]
  readonly orphaned?: boolean
  readonly anchor?: CommentAnchor
}

/** A place a press in the picture is asked for: the composition and the time (seconds) the comment is at. */
export type CommentAsk = { readonly comp: number; readonly time: number }

/**
 * What the editor's parts share about a comment being started: the place a press in the picture is
 * asked for (`ask`) and the anchor the next New Comment takes (`next`, set by a context menu or a
 * press in the picture).
 */
export type CommentDraft = {
  readonly ask: CommentAsk | null
  readonly setAsk: (ask: CommentAsk | null) => void
  readonly next: MutableRefObject<CommentAnchor | null>
}

const CommentDraftContext = createContext<CommentDraft | null>(null)

/** The editor's comment draft (App), given to the viewer, the timeline and the menus. */
export function useCommentDraftState(): CommentDraft {
  const [ask, setAsk] = useState<CommentAsk | null>(null)
  const next = useRef<CommentAnchor | null>(null)
  return useMemo(() => ({ ask, setAsk, next }), [ask])
}

export function CommentDraftProvider({ draft, children }: { draft: CommentDraft; children: ReactNode }) {
  return <CommentDraftContext.Provider value={draft}>{children}</CommentDraftContext.Provider>
}

export const useCommentDraft = () => useContext(CommentDraftContext)

/** A place in the composition `comp`, by its id: a bare number may be another composition's name too. */
export const compositionAnchor = (comp: number, place: Omit<CommentAnchor, 'page'>): CommentAnchor => ({ ...place, page: compPage(comp) })

/**
 * Starts a comment on `anchor` (a context menu's place); `ask` asks for a place in the picture as
 * well, which then replaces it. Null when the person may not comment.
 */
export function useStartComment(): ((anchor: CommentAnchor, ask?: CommentAsk) => void) | null {
  const comments = useFrameComments()
  const draft = useCommentDraft()
  const start = useCallback(
    (anchor: CommentAnchor, ask?: CommentAsk) => {
      if (!comments || !draft) return
      draft.next.current = anchor
      draft.setAsk(ask ?? null)
      comments.startNew()
    },
    [comments, draft],
  )
  return comments?.canComment && draft ? start : null
}

/** The field of the panel's new thread, which takes the keyboard back once its place is chosen. */
const focusComposer = () =>
  window.setTimeout(() => document.querySelector<HTMLTextAreaElement>('[data-testid$="-comments-panel-composer-input"]')?.focus({ preventScroll: true }), 0)

/**
 * Where each thread is now, from the engine's `comment.list` (the frame's threads keep only what
 * its panel needs): read again when the threads or the project change, and with `time` when the
 * time changes (a pin on a layer follows the layer's box at the current time).
 */
export function usePlaces(threads: unknown, time?: number | null): ReadonlyMap<string, CommentPlace> {
  const { query, session } = useKitEditor()
  const revision = session.change?.revision
  const [places, setPlaces] = useState<ReadonlyMap<string, CommentPlace>>(new Map())
  useEffect(() => {
    let current = true
    void query<{ threads?: CommentPlace[] }>('comment.list', {})
      .then((answer) => {
        if (current) setPlaces(new Map((answer?.threads ?? []).map((thread) => [String(thread.id), thread])))
      })
      .catch(() => undefined)
    return () => {
      current = false
    }
  }, [query, threads, revision, time])
  return places
}

/**
 * The layers of the composition shown and their boxes now (composition pixels), from the engine's
 * collaboration scene: to name an anchor's layers (object or engine ids) and outline them. Read
 * only while `wanted`, again when `key` changes.
 */
function useLayerScene(doc: KitEngine | null, wanted: boolean, key: unknown): Scene | null {
  const [scene, setScene] = useState<Scene | null>(null)
  useEffect(() => {
    if (!doc || !wanted) {
      setScene(null)
      return undefined
    }
    let active = true
    void sceneOf(doc, { geometry: true })
      .then((next) => {
        if (active) setScene(next)
      })
      .catch(() => undefined)
    return () => {
      active = false
    }
  }, [doc, wanted, key])
  return scene
}

/** The engine ids of an anchor's layers (named by object id or engine id) in `scene`'s composition. */
export function anchorLayers(anchor: CommentAnchor | null | undefined, scene: Scene | null): number[] {
  const ids = anchor?.ids ?? []
  return ids.flatMap((id) => {
    const row = scene?.layers.find((layer) => layer.comp === scene.comp && (layer.id === id || String(layer.local) === id))
    if (row) return [row.local]
    const engine = Number(id)
    return Number.isInteger(engine) ? [engine] : []
  })
}

/** A thread beside its mark closed: it is no longer the selected one, so the panel can go to it again. */
const closedBeside = (comments: CommentsController, thread: string) => (open: boolean) => {
  if (!open && comments.selected === thread) comments.select(null)
}

/**
 * Which threads have marks: an open thread always, a resolved one only while it is selected. The
 * thread selected when it is resolved is let go, so resolving takes its marks away at once and
 * selecting it again (in the panel) shows them.
 */
function useMarked(comments: CommentsController | null): (thread: { id: string; resolved: boolean }) => boolean {
  const selected = comments?.selected ?? null
  const selectedResolved = comments?.threads.find((thread) => thread.id === selected)?.resolved === true
  const before = useRef({ selected, resolved: selectedResolved })
  const select = comments?.select
  useEffect(() => {
    const was = before.current
    before.current = { selected, resolved: selectedResolved }
    if (selected !== null && was.selected === selected && !was.resolved && selectedResolved) select?.(null)
  }, [selected, selectedResolved, select])
  return (thread) => !thread.resolved || thread.id === selected
}

/** Whether a new thread's anchor names no place yet: no layers, no composition, no point, no time. */
export const unplaced = (anchor: CommentAnchor | null): boolean => {
  if (!anchor) return false
  const place = anchor as CommentAnchor & { time?: unknown }
  return !place.ids?.length && place.page === undefined && place.point === undefined && place.time === undefined
}

/** The new thread's field in the comments panel and its Send button. */
const NEW_THREAD = '[data-testid="motion-comments-panel-new-thread"]'
const NEW_SEND = `${NEW_THREAD} [data-testid$="-composer-send"]`

/**
 * While the new thread's field has no place, its Send is held: disabled (again whenever the panel
 * draws it enabled, as typing does), and Cmd/Ctrl+Enter in the field sends nothing. Once a place
 * is chosen, Send is as the field's text says. The panel has no prop for this, so the kit holds
 * the button itself.
 */
function useHoldSend(hold: boolean) {
  useEffect(() => {
    if (!hold) return undefined
    const disable = () => {
      const send = document.querySelector<HTMLButtonElement>(NEW_SEND)
      if (send && !send.disabled) send.disabled = true
    }
    disable()
    const watch = new MutationObserver(disable)
    watch.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ['disabled'] })
    const keys = (event: KeyboardEvent) => {
      if (event.key === 'Enter' && (event.metaKey || event.ctrlKey) && event.target instanceof Element && event.target.closest(NEW_THREAD)) event.preventDefault()
    }
    window.addEventListener('keydown', keys, true)
    return () => {
      watch.disconnect()
      window.removeEventListener('keydown', keys, true)
      const send = document.querySelector<HTMLButtonElement>(NEW_SEND)
      const field = document.querySelector<HTMLTextAreaElement>(`${NEW_THREAD} textarea`)
      if (send) send.disabled = !field?.value.trim()
    }
  }, [hold])
}

/** The anchor of the panel's new thread, while one is written. */
export function useWriting(): CommentAnchor | null {
  const comments = useFrameComments()
  return (comments?.panelProps.newThread ?? null) as CommentAnchor | null
}

/**
 * The comment pins of the composition shown (KitCommon CM-C8), the place of a comment being
 * written, and the press in the picture a new comment asks for. The pins are page elements over
 * the canvas: never in the rendered frames, so exports have none.
 */
export function CommentPins({
  views,
  comp,
  time,
  frame,
  onSeek,
  hint,
  label,
  selection,
}: {
  views: ViewStore
  comp: number | null
  time: number | null
  frame: number
  onSeek: (seconds: number) => void
  /** What the picture says while a place is asked for. */
  hint: string
  /** The label of a point's anchor at `time` (seconds): its composition and time. */
  label: (time: number) => string
  /** The selected layers (their ids, in one string): choosing one gives a field without a place its layers. */
  selection: string
}) {
  const comments = useFrameComments()
  const draft = useCommentDraft()
  const { session } = useKitEditor()
  const places = usePlaces(comments?.threads, time)
  const marked = useMarked(comments)
  const view = useView(views)
  const writing = useWriting()
  const ask = draft?.ask ?? null
  // The layers of the comment being written, outlined at their boxes now.
  const outlining = (writing?.ids?.length ?? 0) > 0
  const scene = useLayerScene(session.doc ?? null, outlining, `${session.change?.revision} ${time} ${comp} ${JSON.stringify(writing?.ids ?? [])}`)
  // The comment's field closed (sent or cancelled): no place is asked any more.
  const writingNow = writing !== null
  const wasWriting = useRef(writingNow)
  useEffect(() => {
    if (wasWriting.current && !writingNow && draft) draft.setAsk(null)
    wasWriting.current = writingNow
  }, [writingNow, draft])
  // A field without a place: Send is held until a press in the picture or a chosen layer gives one.
  const placeless = unplaced(writing)
  useHoldSend(placeless)
  const startNew = comments?.startNew
  const chosen = useRef(selection)
  useEffect(() => {
    const was = chosen.current
    chosen.current = selection
    if (placeless && selection && selection !== was) startNew?.()
  }, [selection, placeless, startNew])
  // Escape while a place is asked cancels the comment.
  const cancelNew = comments?.panelProps.onCancelNew
  useEffect(() => {
    if (!ask || !draft) return undefined
    const key = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return
      event.preventDefault()
      event.stopPropagation()
      draft.setAsk(null)
      cancelNew?.()
    }
    window.addEventListener('keydown', key, true)
    return () => window.removeEventListener('keydown', key, true)
  }, [ask, draft, cancelNew])
  if (!comments || comp === null || !view || !(view.zoom > 0)) return null
  const selected = comments.selected
  const toScreen = (x: number, y: number) => ({ x: (x - view.x) * view.zoom, y: (y - view.y) * view.zoom })
  const taken = new Map<string, number>()
  const pins = comments.threads.flatMap((thread) => {
    const shown = places.get(thread.id)
    if (!shown || !shown.at || shown.comp !== comp) return []
    if (!marked(thread)) return []
    if (thread.id !== selected && !nearTime(secondsOrNull(shown.time), time, frame)) return []
    const { x, y } = toScreen(shown.at[0], shown.at[1])
    if (x < -PIN || y < 0 || x > view.width + PIN || y > view.height + PIN) return []
    const key = `${Math.round(x)},${Math.round(y)}`
    const stack = taken.get(key) ?? 0
    taken.set(key, stack + 1)
    return [{ thread: thread.id, x: x + stack * (PIN + 2), y, time: secondsOrNull(shown.time) }]
  })
  // The place of the comment being written: its layers' boxes, or its point.
  const pendingBoxes: Box[] =
    outlining && scene
      ? anchorLayers(writing, scene).flatMap((local) => {
          const id = scene.layers.find((layer) => layer.local === local && layer.comp === scene.comp)?.id
          const box = id ? scene.locations[id] : undefined
          return box ? [box] : []
        })
      : []
  const pendingPoint = writing && !outlining && writing.point ? toScreen(writing.point.x, writing.point.y) : null
  const pressPlace = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (!ask || !draft || event.button !== 0) return
    event.preventDefault()
    event.stopPropagation()
    const box = event.currentTarget.getBoundingClientRect()
    const x = Math.round(view.x + (event.clientX - box.left) / view.zoom)
    const y = Math.round(view.y + (event.clientY - box.top) / view.zoom)
    draft.next.current = compositionAnchor(ask.comp, { point: { x, y }, time: ticks(ask.time), label: label(ask.time) })
    draft.setAsk(null)
    comments.startNew()
    focusComposer()
  }
  return (
    <>
      <div className="motion-comment-pins" data-testid="motion-comment-pins">
        {pins.map(({ thread, x, y, time: at }) => {
          const props = comments.markerProps(thread, { onThreadOpenChange: closedBeside(comments, thread) })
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
        {pendingBoxes.map(([x0, y0, x1, y1], index) => {
          const a = toScreen(x0, y0)
          const b = toScreen(x1, y1)
          return <span key={index} className="motion-comment-pending-layer" data-testid="motion-comment-pending-layer" style={{ left: a.x, top: a.y, width: Math.max(2, b.x - a.x), height: Math.max(2, b.y - a.y) }} />
        })}
        {pendingPoint ? <span className="motion-comment-pending-pin" data-testid="motion-comment-pending-pin" style={{ left: pendingPoint.x, top: pendingPoint.y }} /> : null}
      </div>
      {ask && writing !== null && ask.comp === comp ? (
        <div className="motion-comment-place" data-testid="motion-comment-place" onPointerDown={pressPlace}>
          <span className="motion-comment-place-hint">{hint}</span>
        </div>
      ) : null}
    </>
  )
}

/**
 * The threads' marks on the time ruler (the composition's threads at their times) and, with
 * `layer`, on that layer's row (the threads on it). `left` places a time along the track.
 */
export function CommentTimeMarks({ comp, layer, left, onSeek }: { comp: number | null; layer?: number; left: (seconds: number) => string; onSeek: (seconds: number) => void }) {
  const comments = useFrameComments()
  const marks = useCommentTimes(comp)
  const marked = useMarked(comments)
  if (!comments) return null
  const shown = marks.filter((mark) => (layer === undefined || mark.layers.includes(layer)) && marked({ id: mark.thread, resolved: mark.resolved }))
  const kind = layer === undefined ? 'time' : 'row'
  return (
    <>
      {shown.map(({ thread, time }) => {
        const props = comments.markerProps(thread, { testId: `motion-comment-${kind}-${thread}-mark`, onThreadOpenChange: closedBeside(comments, thread) })
        return props ? (
          <span
            key={thread}
            className="motion-comment-time"
            data-kind={kind}
            data-thread={thread}
            style={{ left: left(time) }}
            onPointerDown={(event) => {
              event.stopPropagation()
              onSeek(time)
            }}
            onDoubleClick={(event) => event.stopPropagation()}
            onContextMenu={(event) => event.stopPropagation()}
            data-testid={`motion-comment-${kind}-${thread}`}
          >
            <CommentMarker {...props} />
          </span>
        ) : null
      })}
    </>
  )
}

/** The time of a comment being written, on the ruler. */
export function PendingTimeMark({ left }: { left: (seconds: number) => string }) {
  const writing = useWriting()
  const at = secondsOrNull((writing as { time?: unknown } | null)?.time)
  return at === null ? null : <span className="motion-comment-pending-time" data-testid="motion-comment-pending-time" style={{ left: left(at) }} aria-hidden="true" />
}

/** The engine ids of the layers a comment being written is on (to mark their rows). */
export function usePendingLayers(): ReadonlySet<number> {
  const writing = useWriting()
  const { session } = useKitEditor()
  const wanted = (writing?.ids?.length ?? 0) > 0
  const scene = useLayerScene(session.doc ?? null, wanted, `${session.change?.revision} ${JSON.stringify(writing?.ids ?? [])}`)
  return useMemo(() => new Set(wanted ? anchorLayers(writing, scene) : []), [wanted, writing, scene])
}

type TimeMark = { thread: string; time: number; layers: number[]; resolved: boolean }

/** The threads of composition `comp` with their times (seconds) and the layers (engine ids) they are on. */
function useCommentTimes(comp: number | null): TimeMark[] {
  const comments = useFrameComments()
  const { session } = useKitEditor()
  const places = usePlaces(comments?.threads)
  const anyOnLayers = [...places.values()].some((place) => (place.anchor?.ids?.length ?? 0) > 1)
  const scene = useLayerScene(session.doc ?? null, anyOnLayers, session.change?.revision)
  return useMemo(() => {
    if (!comments || comp === null) return []
    return comments.threads.flatMap((thread) => {
      const place = places.get(thread.id)
      const time = secondsOrNull(place?.time)
      if (!place || place.orphaned || place.comp !== comp || time === null) return []
      const layers = new Set<number>(place.layer !== undefined ? [place.layer] : [])
      for (const local of anchorLayers(place.anchor, scene)) layers.add(local)
      return [{ thread: thread.id, time, layers: [...layers], resolved: thread.resolved }]
    })
  }, [comments, comp, places, scene])
}

/** Where the viewer's context menu opened: the layers it is on (the pressed one, or the selection it is part of), the point and the time. */
export type CanvasMenuTarget = { at: ContextMenuPoint; layers: readonly { id: number; name: string }[]; point: readonly [number, number]; time: number }

/**
 * The viewer's right-click menu for a person who may comment: New Comment on the layers pressed
 * (when a layer is under the pointer) and New Comment Here, at the point pressed; both at the
 * current time.
 */
export function CanvasCommentMenu({ target, comp, onClose }: { target: CanvasMenuTarget | null; comp: { id: number; name: string; fps: number } | null; onClose: () => void }) {
  const start = useStartComment()
  const { t } = useKitEditor()
  if (!start || !comp) return null
  const at = target ? timecode(target.time, comp.fps) : ''
  return (
    <ContextMenu at={target?.at ?? null} onClose={onClose} label={t('comment.new')} testId="motion-canvas-menu">
      {target?.layers.length ? (
        <MenuItem
          label={t('comment.new')}
          onSelect={() => start({ ids: target.layers.map((layer) => String(layer.id)), time: ticks(target.time), label: t('commentLayer', { name: target.layers[0]?.name ?? '', time: at }) } as CommentAnchor)}
          testId="motion-canvas-menu-comment"
        />
      ) : null}
      <MenuItem
        label={t('comment.newHere')}
        onSelect={() => target && start(compositionAnchor(comp.id, { point: { x: target.point[0], y: target.point[1] }, time: ticks(target.time), label: t('commentPoint', { comp: comp.name, time: at }) }))}
        testId="motion-canvas-menu-comment-here"
      />
    </ContextMenu>
  )
}
