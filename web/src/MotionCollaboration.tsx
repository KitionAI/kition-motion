import { useEffect, useState } from 'react'
import { createPortal } from 'react-dom'
import { CollaborationOverlay, useKitEditor, usePresence, type CollaborationLocate, type KitEngine } from '@kition/base/editor'
import { useView } from './CanvasGuides'
import type { ViewStore } from './CanvasScrollbars'
import { parseScope, sceneOf, type Scene, type Box } from './collaboration'

function objectId(target: string) {
  const scope = parseScope(target)
  return scope?.type === 'object' ? scope.id : scope?.page ?? target
}

// Layer and item rows also identify footage, hidden layers and cameras with no painted bounds.
function rowOverlay(panel: HTMLElement | null, locateRow: (object: string) => Element | null) {
  if (!panel) return null
  const locate: CollaborationLocate = target => {
    if (typeof target !== 'string') return null
    const row = locateRow(objectId(target))
    if (!row) return null
    const rect = row.getBoundingClientRect(), outer = panel.getBoundingClientRect()
    const top = Math.max(rect.top, outer.top), bottom = Math.min(rect.bottom, outer.bottom)
    if (bottom <= top || rect.width <= 0) return null
    return { x: rect.left - outer.left, y: top - outer.top, width: rect.width, height: bottom - top }
  }
  return createPortal(<CollaborationOverlay locate={locate} />, panel)
}

export function MotionCollaboration({ doc, change, views }: { doc: KitEngine; change: number; views: ViewStore }) {
  const { host } = useKitEditor()
  const view = useView(views)
  const [scene, setScene] = useState<Scene | null>(null)
  const [inProject, setInProject] = useState(false)
  const [fieldRange, setFieldRange] = useState<{local:number; anchor:number; focus:number} | null>(null)
  useEffect(() => {
    const read = () => {
      const field = document.activeElement
      if (!(field instanceof HTMLTextAreaElement) || !field.dataset.textLayer) { setFieldRange(null); return }
      const scalar = (offset: number) => [...field.value.slice(0, offset)].length
      const reverse = field.selectionDirection === 'backward'
      setFieldRange({ local:Number(field.dataset.textLayer), anchor:scalar(reverse ? field.selectionEnd : field.selectionStart), focus:scalar(reverse ? field.selectionStart : field.selectionEnd) })
    }
    const events = ['selectionchange', 'select', 'input', 'focusin', 'focusout']
    for (const event of events) document.addEventListener(event, read, true)
    return () => { for (const event of events) document.removeEventListener(event, read, true) }
  }, [])
  useEffect(() => {
    const area = (event: Event) => {
      if (event.target instanceof Element) setInProject(!!event.target.closest('.motion-project'))
    }
    document.addEventListener('pointerdown', area, true)
    document.addEventListener('focusin', area)
    return () => { document.removeEventListener('pointerdown', area, true); document.removeEventListener('focusin', area) }
  }, [])
  const fieldLayer = fieldRange && scene?.layers.find(layer => layer.comp === scene.comp && layer.local === fieldRange.local)
  const editing = fieldLayer && fieldRange ? { ...fieldRange, object: fieldLayer.id } : scene?.editing
  const endpoint = (offset: number) => editing ? { object: editing.object, field: 'text', offset } : null
  const anchor = endpoint(editing?.anchor ?? 0)
  const caret = endpoint(editing?.focus ?? 0)
  const selection = inProject ? scene?.items.filter(item => item.selected).map(item => item.id) :
    scene?.layers.flatMap(layer => [...(layer.selected ? [layer.id] : []), ...layer.keys])
  const { peers } = usePresence(host, {
    selection: selection ?? [], caret, textRange: anchor && caret ? { anchor, focus: caret } : null,
    viewport: { comp: scene?.comp, zoom: view?.zoom, x: view?.x, y: view?.y },
  })
  const positions = JSON.stringify({
    carets: peers.map(peer => peer.caret ?? peer.textRange?.focus).filter(Boolean),
    ranges: peers.map(peer => peer.textRange).filter(Boolean),
  })
  useEffect(() => {
    let active = true
    void sceneOf(doc, { geometry: true, ...JSON.parse(positions) }).then(value => { if (active) setScene(value) })
      .catch(() => { if (active) setScene(null) })
    return () => { active = false }
  }, [doc, change, positions])
  const locate: CollaborationLocate = target => {
    if (!view || !scene) return null
    const screen = ([x, y, right, bottom]: Box) => ({
      x: (x - view.x) * view.zoom, y: (y - view.y) * view.zoom,
      width: Math.max(2, (right - x) * view.zoom), height: Math.max(2, (bottom - y) * view.zoom),
    })
    if (typeof target === 'string') {
      const id = objectId(target)
      if (id === scene.comp || id === '*' || id === 'project') return { x: 0, y: 0, width: view.width, height: view.height }
      return scene.locations[id] ? screen(scene.locations[id]) : null
    }
    if ('anchor' in target) {
      const { anchor, focus } = target
      if (anchor.object !== focus.object || anchor.field !== 'text' || focus.field !== 'text') return null
      return scene.ranges[anchor.object + ':' + anchor.offset + ':' + focus.offset]?.map(screen) ?? null
    }
    const box = target.field === 'text' && scene.carets[target.object + ':' + target.offset]
    return box ? screen(box) : null
  }
  const project = document.querySelector<HTMLElement>('.motion-project')
  const timeline = document.querySelector<HTMLElement>('.motion-timeline')
  return <>
    <CollaborationOverlay locate={locate} />
    {rowOverlay(timeline, id => {
      const row = scene?.layers.find(layer => layer.comp === scene.comp && layer.id === id)
      return row ? timeline?.querySelector('[data-pick-layer="' + row.local + '"] .motion-row-name') ?? null : null
    })}
    {rowOverlay(project, id => {
      const item = scene?.items.find(item => item.id === id || item.comp === id)
      return item ? project?.querySelector('[data-testid="motion-item-' + item.local + '"]') ?? null : null
    })}
  </>
}
