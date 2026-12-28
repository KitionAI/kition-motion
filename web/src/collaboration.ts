import { useLayoutEffect } from 'react'
import { KitRpcError } from '@kition/base/protocol'
import { kitLeases, withObjectLease, type HostConnection, type KitEngine } from '@kition/base/editor'
import { isCommentCommand, threadScope } from './engine'

type Params = Record<string, unknown>
export type Box = [number, number, number, number]
type Layer = { local: number; id: string; comp: string; source: string | null; parent: number | null; selected: boolean; named: boolean; properties: Record<string,string>; keys: string[] }
type Item = { local: number; name: string; id: string; parent: string | null; selected: boolean; comp: string | null }
export type Scene = {
  comp: string | null; comps: { local: number; id: string; item: string }[]; layers: Layer[]; items: Item[]
  editing: { object: string; anchor: number; focus: number } | null; tool: string; hit: number | null; camera: number | null
  locations: Record<string,Box>; carets: Record<string,Box>; ranges: Record<string, Box[]>
}
export async function sceneOf(doc: KitEngine, request: Params): Promise<Scene> {
  return JSON.parse(await doc.invoke<string>('collaborationScene', JSON.stringify(request)))
}
type Scope = { type: 'page'; page: string } | { type: 'object'; page: string; id: string }
const page = (page: string): Scope => ({ type: 'page', page })
const object = (page: string, id: string): Scope => ({ type: 'object', page, id })
export function parseScope(key: string): Scope | null {
  try {
    const s = JSON.parse(key)
    if (typeof s?.page === 'string' && (s.type === 'page' || s.type === 'object' && typeof s.id === 'string')) return s
  } catch { /* Unstructured object ID. */ }
  return null
}
function intersects(a: Scope, key: string) {
  if (key === '*') return true
  const b = parseScope(key)
  if (!b) return false
  return a.type === 'object' && b.type === 'object' ? a.id === b.id : a.page === b.page
}

function layerScopes(scene: Scene, layers: Layer[]): Scope[] {
  const scopes: Scope[] = []
  const visited = new Set<string>()
  const queue = [...layers]
  while (queue.length) {
    const layer = queue.pop()!
    if (visited.has(layer.id)) continue
    visited.add(layer.id)
    scopes.push(object(layer.comp, layer.id), page(layer.id))
    if (layer.source) scopes.push(page(layer.source))
    for (const child of scene.layers) {
      if (child.comp === layer.source || child.comp === layer.comp && child.parent === layer.local) queue.push(child)
    }
  }
  return scopes
}
function itemScopes(scene: Scene, picked: Item[]): Scope[] {
  const scopes: Scope[] = []
  const visited = new Set<string>()
  const queue = [...picked]
  while (queue.length) {
    const item = queue.pop()!
    if (visited.has(item.id)) continue
    visited.add(item.id)
    scopes.push(object(item.parent ?? 'project', item.id), page(item.id))
    if (item.comp) {
      scopes.push(page(item.comp), ...layerScopes(scene, scene.layers.filter(layer => layer.comp === item.comp)))
    }
    queue.push(...scene.items.filter(child => child.parent === item.id))
  }
  return scopes
}

type Agent = Parameters<KitEngine['execute']>[3]
/**
 * Whose call a command is, when it is in the form the kit's tools list: an agent's step, or a
 * host's (`published`). Its parameters are read as that form, never as the editor's own.
 */
type Listed = { origin: NonNullable<Parameters<KitEngine['execute']>[2]>; published?: boolean }

/**
 * Writes that coordinate with nobody (positional text, personal history): no lease. A writing
 * command whose scopes come out empty is another thing: what it changes is not known, so it is
 * refused (`guarded`).
 */
const FREE = null
/**
 * Commands that change the project itself (its items, Render Queue, settings): the project's
 * scope, without a trial run (an import reads files, a montage analyses a movie: once is enough).
 */
const projectCommands = /^(?:file\.(?:import|importRecent|place|removeUnusedFootage|collect|consolidate|reduce)|renderQueue\.|render\.|footage\.|item\.|video\.montage$)/

/** What the engine's trial run answers (`leaseScopes`, bindings/wasm/src/lease_scopes.rs). */
type Trial = { scopes?: Scope[]; free?: boolean; failed?: string }

/**
 * The scopes `command` needs: `FREE` (null) for none, an empty list when they cannot be told. The
 * engine runs the command on a scratch copy of the project (in the agent's call context for an
 * agent's call) and names what it changed, by object id (kit-data motion N7). A trial whose call
 * fails tells nothing, so the edit is refused (L4): a `listed` call with the engine's reason, which
 * the agent reads and acts on, the editor's own with a notice to the person.
 */
async function commandScopes(doc: KitEngine, command: string, params: Params, agent?: Agent, listed?: Listed): Promise<Scope[] | null> {
  if (/^(?:text\.(?:edit|endEdit|setSelection|moveCaret|insert|delete)|edit\.(?:undo|redo|pasteTextMatchFormatting))$/.test(command)) return FREE
  if (command === 'layer.setText' && typeof params.text === 'string' &&
      Object.keys(params).every(key => ['text', 'layer', 'comp', 'time', 'merge', 'range'].includes(key))) return FREE
  if (projectCommands.test(command)) return [page('project')]
  const by = listed ? [JSON.stringify([listed.origin.kind, listed.origin.principal, listed.origin.label ?? null]), listed.published === true] : []
  const trial = JSON.parse(await doc.invoke<string>('leaseScopes', command, JSON.stringify(params), JSON.stringify(agent ?? null), ...by)) as Trial
  if (trial.free) return FREE
  if (listed && trial.failed !== undefined) throw new Error(trial.failed)
  // A trial whose call failed tells nothing of what the edit changes: refused (L4).
  if (trial.failed !== undefined) return []
  // Rebuilt here so every scope is written the one way the host compares (its keys in order).
  return Array.isArray(trial.scopes) ? trial.scopes.flatMap((scope) => {
    const parsed = parseScope(JSON.stringify(scope))
    return parsed ? [parsed.type === 'object' ? object(parsed.page, parsed.id) : page(parsed.page)] : []
  }) : []
}

const keyCommands = /^(?:keyframe\.|prop\.(?:addKey|deleteKey|removeKey|setKey|toggleKey|toggleAnimation))/
const orderCommands = /^(?:layer\.(?:arrange|setParent|precompose)|edit\.(?:delete|cut|paste|duplicate|splitLayer|extractWorkArea|liftWorkArea))$/

/**
 * The scopes a gesture or a focused field holds from the press (or focus) until the command it
 * ends in: that command's final parameters are not known yet, so no trial can run; the layers,
 * properties and items under the pointer are read from the collaboration scene.
 */
async function heldScopes(doc: KitEngine, command: string, params: Params, agent?: Agent): Promise<Scope[] | null> {
  if (command === 'engine.batch' && Array.isArray(params.steps)) {
    const scopes: Scope[] = []
    let free = true
    for (const step of params.steps) {
      const each = await heldScopes(doc, step.command ?? step.id, step.params ?? {}, agent)
      if (each === FREE) continue
      free = false
      // One step whose scopes cannot be told leaves the whole batch unknown.
      if (!each.length) return []
      scopes.push(...each)
    }
    return free ? FREE : scopes
  }
  if (/^(?:text\.(?:edit|endEdit|setSelection|moveCaret|insert|delete)|edit\.(?:undo|redo|pasteTextMatchFormatting))$/.test(command)) return FREE
  if (command === 'layer.setText' && typeof params.text === 'string' &&
      Object.keys(params).every(key => ['text', 'layer', 'comp', 'time', 'merge', 'range'].includes(key))) return FREE

  const personal = agent?.state.state ? JSON.parse(agent.state.state) : undefined
  const comp = params.comp ?? agent?.set?.part?.comp ?? personal?.activeComp
  const selection = agent?.set?.on ?? personal?.selectedLayers
  const keyRefs: Params[] = Array.isArray(params.keys) ? params.keys : (keyCommands.test(command) && !params.path ? personal?.selectedKeys ?? [] : [])
  const targets = [params.layers, params.layer, params.parent, params.matte, params.targetLayer, ...keyRefs.map(key => key.layer)].flat().filter(value => value != null)
  const paths = [params.path, params.prop, ...keyRefs.map(key => key.path ?? key.prop)].filter(value => value != null)
  const scene = await sceneOf(doc, { comp, targets: targets.length ? targets : selection, paths })
  const cid = scene.comps.find(c => c.local === Number(comp) || c.id === comp)?.id ?? scene.comp
  const layers = scene.layers.filter(layer => layer.comp === cid)
  const rows = layers.filter(layer => targets.length || selection ? layer.named || targets.includes(layer.id) || selection?.includes(layer.id) : layer.selected)
  const order = cid ? [page(cid)] : []
  if (/^(?:layer\.(?:new|addItem$|add$)|shape\.newShape$)/.test(command)) return order

  if (/^(?:project\.|comp\.new)/.test(command)) {
    const named = [params.id, params.ids].flat().filter(value => value != null)
    const picked = scene.items.filter(item => named.length ? named.some(value => String(value) === String(item.local) || value === item.id || value === item.name) :
      personal?.projectSelection ? personal.projectSelection.includes(item.local) : item.selected)
    if (command === 'comp.new' || command === 'project.newFolder') {
      const parent = scene.items.find(item => item.local === Number(params.parent) || item.id === params.parent)
      return [page(parent?.id ?? 'project')]
    }
    const scopes = itemScopes(scene, picked)
    if (/move|delete|duplicate/i.test(command)) {
      for (const item of picked) scopes.push(page(item.parent ?? 'project'))
      const dest = scene.items.find(item => item.local === Number(params.folder) || item.id === params.folder || item.name === params.folder)
      if (command === 'project.move') scopes.push(page(dest?.id ?? 'project'))
    }
    return scopes
  }
  if (keyCommands.test(command)) {
    const keyed = targets.length || paths.length ? rows : layers.filter(layer => layer.keys.length)
    const scopes: Scope[] = []
    for (const layer of keyed) {
      const requested = keyRefs.length ? keyRefs.filter(key => String(key.layer) === String(layer.local) || key.layer === layer.id).map(key => key.path ?? key.prop) : paths
      const ids = requested.length ? requested.map(path => layer.properties[String(path)]).filter(Boolean) : layer.keys
      if (!ids.length) scopes.push(...layerScopes(scene, [layer]))
      for (const id of ids) scopes.push(object(layer.id, id), object(layer.comp, id))
    }
    return scopes
  }
  if (/^camera\.(?:orbit|pan|dolly)$/.test(command)) return layerScopes(scene, layers.filter(layer => layer.local === scene.camera))
  if (/^(?:comp\.|view\.(?:add|move|remove|clear|import)Guide)/.test(command)) return order
  if (/^layer\.(?:hideOtherVideo|showAllVideo|unlockAll)$/.test(command)) return [...order, ...layerScopes(scene, layers)]
  if (projectCommands.test(command)) return [page('project')]
  const scopes = layerScopes(scene, rows)
  if (orderCommands.test(command)) scopes.push(...order)
  return scopes.length ? scopes : order
}

type Release = () => Promise<void>
type Outcome = Awaited<ReturnType<ReturnType<typeof kitLeases>['reconfirm']>>

/** The SDK's words for a lease the host cannot be asked for (the connection is down). */
const UNREACHABLE = 'The other editors cannot be reached: this object cannot be changed until the connection is back'

/** A refused lease told to the person (who holds it, or that the others cannot be reached) and thrown. */
function refusal(host: HostConnection, outcome: Outcome, command: string, scope: string) {
  const holder = outcome.granted ? null : outcome.holder
  const reason = outcome.granted ? 'held' : outcome.reason
  const title = reason === 'unavailable' ? UNREACHABLE : (holder?.name ?? 'Another editor') + ' is editing this object'
  host.notify({ level: reason === 'unavailable' ? 'warning' : 'info', title, ...(holder?.color ? { color: holder.color } : {}) })
  return new KitRpcError(-32000, title, { reason, holder, command, scope })
}
type Grant = { users: number; ready: Promise<void>; close: () => void; finished: Promise<void> }
const grants = new WeakMap<HostConnection, Map<string, Grant>>()

// The SDK releases on callback return. A command made during a drag shares that grant
// until the last local user finishes, including when both requested it in the same tick.
async function reserve(host: HostConnection, scope: Scope, command: string): Promise<Release> {
  const key = JSON.stringify(scope)
  let held = grants.get(host)
  if (!held) grants.set(host, held = new Map())
  let grant = held.get(key)
  if (grant) {
    // A grant held since a drag, a field's focus or a tool's press began may have expired while the
    // connection was down, and someone else may hold the scope now: before the command that
    // writes, confirm it is still this session's, else ask for it again (L2).
    const leases = kitLeases(host)
    if (!leases.list().some(l => l.holder.self && l.scope === key)) {
      const again = await leases.reconfirm(key)
      if (!again.granted) throw refusal(host, again, command, key)
    }
  } else {
    const entered = latch(), done = latch()
    const blocking = kitLeases(host).list().find(l => !l.holder.self && intersects(scope, l.scope))
    if (blocking) {
      const title = blocking.holder.name + ' is editing this object'
      host.notify({ level: 'info', title, color: blocking.holder.color })
      throw new KitRpcError(-32000, title, { reason: 'held', holder: blocking.holder, command, scope: key })
    }
    const finished = withObjectLease(host, key, async () => {
      entered.resolve()
      await done.promise
    }).then(outcome => {
      // `withObjectLease` has told the person (who holds it, or that the others cannot be reached).
      if (!outcome.granted) throw new KitRpcError(-32000, outcome.reason === 'unavailable' ? UNREACHABLE : (outcome.holder?.name ?? 'Another editor') + ' is editing this object',
        { reason: outcome.reason, holder: outcome.holder, command, scope: key })
    })
    grant = { users: 0, ready: Promise.race([entered.promise, finished]), close: done.resolve, finished }
    held.set(key, grant)
  }
  const mine = grant
  mine.users++
  try {
    await mine.ready
  } catch (error) {
    if (held.get(key) === mine) held.delete(key)
    throw error
  }
  return async () => {
    if (--mine.users === 0) {
      held.delete(key)
      mine.close()
      await mine.finished
    }
  }
}

async function reserveAll(host: HostConnection, scopes: Scope[], command: string): Promise<Release> {
  const releases: Release[] = []
  const drop = async () => { for (const release of releases.splice(0).reverse()) await release() }
  try {
    for (const scope of new Map(scopes.map(s => [JSON.stringify(s), s])).values()) releases.push(await reserve(host, scope, command))
    return drop
  } catch (error) {
    await drop()
    throw error
  }
}

/** What the person is told when a command's scopes cannot be told (L4); set by `useMotionLeases`. */
let unknownNotice = 'Not changed: Motion could not tell what this edit changes, so it could not check whether someone else is editing it.'

async function guarded<T>(host: HostConnection, scopes: Scope[] | null, edit: () => Promise<T>, command: string): Promise<T> {
  if (scopes === FREE) return edit()
  // A writing command whose scopes cannot be told is not run: it might change what someone else
  // holds (L4).
  if (!scopes.length) {
    host.notify({ level: 'warning', title: unknownNotice })
    throw new KitRpcError(-32000, unknownNotice, { reason: 'unknown', command })
  }
  const release = await reserveAll(host, scopes, command)
  try { return await edit() } finally { await release() }
}

export async function reserveMotionLayers(host: HostConnection, doc: KitEngine, command: string, layers: number[]): Promise<Release> {
  return reserveAll(host, await commandScopes(doc, command, {layers}) ?? [], command)
}

/** Guard a UI action that sends several individual engine commands as one edit. */
export async function withMotionRecipients(host: HostConnection, doc: KitEngine | null, command: string, params: Params, edit: () => Promise<void>) {
  if (!doc || !host.init.capabilities.includes('lease')) return edit()
  try { await guarded(host, await commandScopes(doc, command, params), edit, command) }
  catch (error) { if (!(error instanceof KitRpcError)) throw error }
}

function latch() {
  let resolve!: () => void
  const promise = new Promise<void>(r => { resolve = r })
  return { promise, resolve }
}


// Timeline bars, keys and property fields preview changes in the DOM before the
// engine command commits. Keep the same grants across that preview and the command.
function installPanelLeases(host: HostConnection, doc: KitEngine) {
  type Hold = { end: () => void; target: Element }
  let pointer: Hold | undefined
  let focus: Hold | undefined
  const hold = (target: Element, command: string, params: Params, onRefused: () => void): Hold => {
    let ended = false
    let release: Release | undefined
    // A field or gesture whose scopes cannot be told holds nothing: the command it ends in is refused (L4).
    void heldScopes(doc, command, params).then(scopes => reserveAll(host, scopes ?? [], command)).then(grant => {
      if (ended) void grant()
      else release = grant
    }).catch(error => {
      if (!ended) onRefused()
      if (!(error instanceof KitRpcError)) host.notify({level:'warning', title: String(error)})
    })
    return { target, end: () => { ended = true; void release?.(); release = undefined } }
  }

  function recipient(target: Element, editingField: boolean): [string, Params] | null {
    if (target.closest('.motion-text-content textarea, [readonly], [disabled]')) return null
    const layerRow = target.closest<HTMLElement>('[data-layer-block]')
    const layer = layerRow ? Number(layerRow.dataset.layerBlock) : undefined
    if (editingField) {
      if (!target.matches('input, textarea') || !target.closest('.motion-timeline, .motion-side, .motion-project-row')) return null
      if (target.closest('.motion-project-row')) {
        const row = target.closest<HTMLElement>('.motion-project-row')
        const item = Number(row?.dataset.testid?.replace('motion-item-', ''))
        return Number.isFinite(item) ? ['project.rename', {id: item}] : null
      }
      return ['prop.set', layer == null ? {} : {layer}]
    }
    const mark = target.closest<HTMLElement>('[data-keys]')
    if (mark) return ['keyframe.move', {keys: JSON.parse(mark.dataset.keys ?? '[]')}]
    const curve = target.closest<SVGElement>('[data-curve-layer]')
    if (curve && target.closest('.motion-graph-key, .motion-graph-handle')) {
      return ['keyframe.set', {layer: Number(curve.dataset.curveLayer), path: curve.dataset.curvePath}]
    }
    if (layer != null && target.closest('.motion-bar')) {
      const selected = document.querySelectorAll<HTMLElement>('.motion-row[data-selected="true"][data-pick-layer]')
      const group = Array.from(selected, row => Number(row.dataset.pickLayer))
      return ['layer.timing', {layers: group.includes(layer) ? group : [layer]}]
    }
    if (target.closest('.motion-side .motion-prop-values, .motion-side .motion-prop input, .motion-prop-row input')) {
      return ['prop.set', layer == null ? {} : {layer}]
    }
    return null
  }
  const down = (event: PointerEvent) => {
    if (!(event.target instanceof Element) || event.button !== 0) return
    const target = event.target
    const request = recipient(target, false)
    if (!request) return
    pointer?.end()
    pointer = hold(target, ...request, () => {
      let receiver = target
      for (let el: Element | null = target; el; el = el.parentElement) {
        if (el.hasPointerCapture(event.pointerId)) { receiver = el; break }
      }
      receiver.dispatchEvent(new PointerEvent('pointercancel', {bubbles:true, pointerId:event.pointerId}))
    })
  }
  let namePress: { target: Element; y: number; layer: number } | undefined
  const nameDown = (event: PointerEvent) => {
    if (!(event.target instanceof Element) || event.button !== 0) return
    const name = event.target.closest('.motion-row-name')
    const row = name?.closest<HTMLElement>('[data-layer-block]')
    if (row && name) namePress = { target: name, y: event.clientY, layer: Number(row.dataset.layerBlock) }
  }
  const nameMove = (event: PointerEvent) => {
    if (!namePress || Math.abs(event.clientY - namePress.y) <= 4) return
    const {target, layer} = namePress
    namePress = undefined
    pointer = hold(target, 'layer.arrange', {layer}, () => {
      target.dispatchEvent(new PointerEvent('pointercancel', {bubbles:true, pointerId:event.pointerId}))
    })
  }
  const up = () => {
    namePress = undefined
    const previous = pointer
    pointer = undefined
    // Release after the widget's pointerup/click handlers dispatch the final command.
    if (previous) window.setTimeout(previous.end, 0)
  }
  const enter = (event: FocusEvent) => {
    if (!(event.target instanceof HTMLElement)) return
    const target = event.target
    const request = recipient(target, true)
    if (!request) return
    focus?.end()
    focus = hold(target, ...request, () => {
      target.dispatchEvent(new KeyboardEvent('keydown', {key:'Escape', bubbles:true}))
      if (document.activeElement === target) target.blur()
    })
  }
  const leave = (event: FocusEvent) => {
    if (focus?.target !== event.target) return
    const previous = focus
    focus = undefined
    if (previous) window.setTimeout(previous.end, 0)
  }
  const abort = new AbortController()
  const options = {capture: true, signal: abort.signal}
  document.addEventListener('pointerdown', down, options)
  document.addEventListener('pointerdown', nameDown, options)
  document.addEventListener('pointermove', nameMove, options)
  window.addEventListener('pointerup', up, options)
  window.addEventListener('pointercancel', up, options)
  document.addEventListener('focusin', enter, options)
  document.addEventListener('focusout', leave, options)
  return () => { abort.abort(); pointer?.end(); focus?.end() }
}

/** `unknown`: the notice of an edit whose scopes cannot be told (the editor's words, in its language). */
/**
 * A comment command: a thread's (reply, edit, resolve, move, delete) holds `thread:<id>` with the
 * comment permission, which a person who may only comment has; a new thread and the list take no
 * lease. Comments never take the project's leases.
 */
async function commentEdit<T>(host: HostConnection, execute: KitEngine['execute'], command: string, params: Params, edit: () => Promise<T>): Promise<T> {
  const scope = await threadScope(command, params, async () => JSON.parse(await execute('comment.list', {})))
  if (!scope) return edit()
  let result: T | undefined
  const outcome = await withObjectLease(host, scope, async () => { result = await edit() }, { permission: 'comment' })
  // The person was told who holds the thread: the frame says no more, keeps no count of the comment and tells nobody it mentions.
  if (!outcome.granted) {
    throw new KitRpcError(-32000, outcome.reason === 'unavailable' ? UNREACHABLE : 'Someone else is changing this comment thread', { reason: outcome.reason === 'read-only' ? 'read-only' : 'cancelled' })
  }
  return result as T
}

export function useMotionLeases(host: HostConnection, doc: KitEngine | null, unknown?: string) {
  if (unknown) unknownNotice = unknown
  useLayoutEffect(() => {
    if (!doc || !host.init.capabilities.includes('lease')) return
    if (host.readOnly) {
      // A commenter's page: only comment commands write, each with its thread's lease.
      const execute = doc.execute.bind(doc)
      doc.execute = (command, params = {}, ...stated) => {
        const edit = () => execute(command, params, ...stated)
        return isCommentCommand(command) ? commentEdit(host, execute, command, params, edit) : edit()
      }
      return () => { doc.execute = execute }
    }
    const closePanelLeases = installPanelLeases(host, doc)
    const execute = doc.execute.bind(doc)
    const tool = doc.tool.bind(doc)
    const catalog = doc.commands().then(commands => new Set(commands.filter(c => c.mutates).map(c => c.id)))
    // Local calls can overlap at the async lease boundary. Keep the engine's input order.
    let queue = Promise.resolve()
    function ordered<T>(operation: () => Promise<T>): Promise<T> {
      const result = queue.then(operation)
      queue = result.then(() => {}, () => {})
      return result
    }
    let closed = false
    let pointer: Release | null = null
    let refused = false
    const release = async () => { const held = pointer; pointer = null; await held?.() }
    // What a caller states beyond the form (the revision its answer rests on, …) reaches the engine as it came.
    doc.execute = (command, params = {}, origin, agent, published, ...rest) => ordered(async () => {
      const edit = () => execute(command, params, origin, agent, published, ...rest)
      if (isCommentCommand(command)) return commentEdit(host, execute, command, params, edit)
      const listed = origin && (origin.kind === 'agent' || published) ? { origin, published } : undefined
      // The editor's catalogue lists the editor's commands: the engine tells a listed one's writes itself.
      if (!listed && command !== 'engine.batch' && !(await catalog).has(command)) return edit()
      const scopes = await commandScopes(doc,command,params,agent,listed)
      return guarded(host, scopes, edit, command)
    })
    doc.tool = <T,>(method: Parameters<KitEngine['tool']>[0], args: unknown[] = [], settled = false, quiet = false) => ordered(async () => {
      const call = () => tool<T>(method,args,settled,quiet)
      const unchanged = () => ({ value: null as T, changed: false })
      if (closed) return unchanged()
      if (method !== 'pointer') {
        if (method === 'selectTool' || method === 'toolKey' && args[0] === 'Escape') {
          try { return await call() } finally { refused = false; await release() }
        }
        if (method === 'toolKey' && /^(Delete|Backspace|ArrowLeft|ArrowRight|ArrowUp|ArrowDown)$/.test(String(args[0]))) {
          const scene = await sceneOf(doc,{})
          if (!scene.editing && !pointer) {
            const scopes = layerScopes(scene,scene.layers.filter(l=>l.selected))
            if (scene.comp && /^(Delete|Backspace)$/.test(String(args[0]))) scopes.push(page(scene.comp))
            // No layer selected: the key moves or removes nothing of the document's layers.
            if (!scopes.length) return call()
            try { return await guarded(host,scopes,call,'selection') } catch (e) { if (e instanceof KitRpcError) return unchanged(); throw e }
          }
        }
        return call()
      }
      const p = JSON.parse(String(args[0]))
      if (p.action === 'down') {
        await release()
        refused = false
        const scene = await sceneOf(doc,{pointer:p})
        const hit = scene.layers.find(l=>l.comp===scene.comp && l.local===scene.hit)
        const selected = scene.layers.filter(l=>l.selected)
        let scopes: Scope[] = []
        if (['orbit', 'track', 'dolly'].includes(scene.tool)) {
          scopes = layerScopes(scene, scene.layers.filter(layer => layer.comp === scene.comp && layer.local === scene.camera))
        } else if (scene.tool === 'text') {
          if (!scene.editing && !hit && scene.comp) scopes = [page(scene.comp)]
        } else if (scene.tool !== 'hand' && scene.tool !== 'zoom') {
          scopes = layerScopes(scene, hit && !hit.selected ? [...selected, hit] : selected)
          if (['rectangle','ellipse','pen'].includes(scene.tool) && scene.comp) scopes.push(page(scene.comp))
        }
        try { pointer = await reserveAll(host,scopes,scene.tool) } catch (e) {
          if (!(e instanceof KitRpcError)) throw e
          refused = true
          return unchanged()
        }
        if (closed) { await release(); return unchanged() }
      }
      if (refused && ['up','drag','doubleClick'].includes(p.action)) return unchanged()
      if (p.action === 'up') { try { return await call() } finally { await release() } }
      return call()
    })
    return () => { closed = true; closePanelLeases(); doc.execute = execute; doc.tool = tool; void release() }
  }, [doc,host])
}
