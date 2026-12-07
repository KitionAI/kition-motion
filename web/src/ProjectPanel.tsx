import { useEffect, useMemo, useRef, useState, type ComponentType, type KeyboardEvent } from 'react'
import {
  AudioLinesIcon as AudioIcon,
  ClapperboardIcon as CompIcon,
  FilePlusIcon as NewCompIcon,
  FolderIcon,
  FolderPlusIcon,
  ImageIcon,
  SquareIcon as SolidIcon,
  UploadIcon,
  VideoIcon,
} from '@kition/tessera/icons/react'
import { Button, ContextMenu, Dialog, IconButton, MenuItem, MenuSeparator, Panel, TextInput, toast, useEngineQuery, useKitEditor, useReadOnly, type ContextMenuPoint } from '@kition/sdk/editor'
import { TreeView, type ListHandle, type ListRow } from '@kition/tessera/ui'
import type { MotionInfo } from './motion'
import { secondsOf } from './ticks'
import { ITEM_MIME, ITEMS_MIME, isLayerSource, parseAnswer, type ProjectItem, type ProjectSummary } from './footage'
import { LabelMenu, labelHex } from './labels'
import { counted } from './strings'

const KEY = 'kition-motion.project-width'
const OPEN_KEY = 'kition-motion.project-open'
const DEFAULT_WIDTH = 240
const MIN_WIDTH = 180
const MAX_WIDTH = 480

const clampWidth = (width: number) => Math.round(Math.max(MIN_WIDTH, Math.min(MAX_WIDTH, width)))

function stored(key: string) {
  try {
    return globalThis.sessionStorage?.getItem(key) ?? null
  } catch {
    return null
  }
}

function store(key: string, value: string) {
  try {
    sessionStorage.setItem(key, value)
  } catch {
    // Storage refused (private mode): the setting holds until the page closes.
  }
}

/** Whether the Project panel is shown, and its width: both kept for the session. */
export function useProjectPanel() {
  const [open, setOpen] = useState(() => stored(OPEN_KEY) === '1')
  const [width, setWidth] = useState(() => {
    const value = Number(stored(KEY))
    return Number.isFinite(value) && value >= MIN_WIDTH ? clampWidth(value) : DEFAULT_WIDTH
  })
  return {
    open,
    width,
    toggle: () =>
      setOpen((now) => {
        store(OPEN_KEY, now ? '0' : '1')
        return !now
      }),
    show: () => {
      store(OPEN_KEY, '1')
      setOpen(true)
    },
    setWidth: (next: number) => {
      const value = clampWidth(next)
      setWidth(value)
      store(KEY, String(value))
    },
  }
}

const ICONS: Record<string, ComponentType<{ size?: number; 'aria-hidden'?: boolean | 'true' }>> = {
  comp: CompIcon,
  folder: FolderIcon,
  solid: SolidIcon,
  still: ImageIcon,
  video: VideoIcon,
  audio: AudioIcon,
}

/** Footage (a file), as Interpret Footage and Replace Footage take it. */
const isFootage = (item: ProjectItem) => item.footage != null

/** The folder `item` is in, when that folder is in the project. */
const parentOf = (items: readonly ProjectItem[], item: ProjectItem) => (item.parent != null && items.some((other) => other.id === item.parent) ? item.parent : null)

/**
 * `items` in the project's tree order (each folder's items under it, by name), only inside the
 * `open` folders; with a `search`, the items whose names have it and the folders they are in.
 */
function treeOrder(items: readonly ProjectItem[], open: ReadonlySet<number>, search: string) {
  const children = new Map<number | null, ProjectItem[]>()
  for (const item of items) {
    const parent = parentOf(items, item)
    children.set(parent, [...(children.get(parent) ?? []), item])
  }
  const needle = search.trim().toLocaleLowerCase()
  // With a search: the matches and every folder above one.
  const wanted = new Set<number>()
  if (needle) {
    const byId = new Map(items.map((item) => [item.id, item]))
    for (const item of items) {
      if (!item.name.toLocaleLowerCase().includes(needle)) continue
      let at: ProjectItem | undefined = item
      for (let depth = 0; at && depth < 32 && !wanted.has(at.id); depth += 1) {
        wanted.add(at.id)
        at = at.parent != null ? byId.get(at.parent) : undefined
      }
    }
  }
  const out: Array<{ item: ProjectItem; depth: number }> = []
  // Each item once, and the nesting bounded, even in a project whose folders loop.
  const seen = new Set<number>()
  const walk = (parent: number | null, depth: number) => {
    if (depth > 32) return
    for (const item of [...(children.get(parent) ?? [])].sort((a, b) => a.name.localeCompare(b.name))) {
      if (seen.has(item.id) || (needle && !wanted.has(item.id))) continue
      seen.add(item.id)
      out.push({ item, depth })
      if (item.kind === 'folder' && (needle || open.has(item.id))) walk(item.id, depth + 1)
    }
  }
  walk(null, 0)
  return out
}

/** What was asked of the person before deleting: the items and what uses them. */
type Deleting = { items: ProjectItem[]; layers: number; comps: number }

/** A name no project item has: `Folder 1`, `Folder 2`. */
const unusedName = (items: readonly ProjectItem[], base: string) => {
  const names = new Set(items.map((item) => item.name))
  let n = 1
  while (names.has(`${base} ${n}`)) n += 1
  return `${base} ${n}`
}

/** Seconds as `1.25 s`, rounded to hundredths. */
const round = (value: number) => Math.round(value * 100) / 100

/**
 * The Project panel, left of the composition: the project's compositions, footage, solids and
 * folders from `project.summary`, each with its type's icon, name, and size or duration, and the
 * selected item's details underneath (type, size, duration, frame rate, how many layers use it,
 * and for footage how it is interpreted). A search box filters the list by name.
 *
 * The list is Tessera's TreeView, holding the keyboard itself: click selects (Cmd or Ctrl adds or
 * removes one, Shift a run from the row clicked last; the selection keeps the order it was made
 * in), the arrows move the selection (Shift extends it; Right opens a folder, then goes into it,
 * Left closes it, then goes to its folder), Enter or F2 renames, Delete removes (asking first when
 * layers use what goes), a double-click opens a composition or places footage and solids in the
 * active composition. Rows drag into a folder (marked while it would take them; or out to the
 * list's empty space), and onto the timeline or the composition to make a layer. The selection is
 * the engine's (`project.select`): File ▸ New Composition from Selection and Interpret Footage act
 * on it.
 */
export function ProjectPanel({
  info,
  width,
  onWidth,
  onImport,
  onNewComp,
  onPlace,
  onReplace,
  onInterpret,
  onQueue,
  reveal,
}: {
  info: MotionInfo
  width: number
  onWidth: (width: number) => void
  onImport: () => void
  onNewComp: () => void
  onPlace: (item: number) => void
  onReplace: (item: ProjectItem) => void
  onInterpret: (item: ProjectItem) => void
  /** Add to Render Queue, for compositions. */
  onQueue: (comps: number[]) => void
  /** An item to show and select (Reveal Layer Source in Project), and with `rename` to rename at once (File ▸ New ▸ New Folder); a new object each time. */
  reveal: { item: number; rename?: boolean } | null
}) {
  const { run, query, t } = useKitEditor()
  const readOnly = useReadOnly()
  const summary = useEngineQuery<ProjectSummary>('project.summary', {})
  const items = useMemo(() => summary?.items ?? [], [summary])
  const [open, setOpen] = useState<ReadonlySet<number>>(() => new Set())
  const [search, setSearch] = useState('')
  const rows = useMemo(() => treeOrder(items, open, search), [items, open, search])
  const [selected, setSelected] = useState<number[]>([])
  // The row the list's keys move from (its active row), held here so a reveal or a new folder sets it.
  const [activeRow, setActiveRow] = useState<string | null>(null)
  // The selection last sent to the engine, and how many selections are on their way.
  const sent = useRef('')
  const pending = useRef(0)
  const [renaming, setRenaming] = useState<number | null>(null)
  // A new folder to rename once its row is in the list (the engine's summary has it).
  const renameWhenShown = useRef<number | null>(null)
  const [menu, setMenu] = useState<{ at: ContextMenuPoint; item: ProjectItem | null } | null>(null)
  const [deleting, setDeleting] = useState<Deleting | null>(null)
  const list = useRef<ListHandle>(null)
  const listElement = useRef<HTMLDivElement>(null)
  const edge = useRef<{ pointerId: number; x: number; width: number } | null>(null)
  const byId = (id: number | null) => items.find((item) => item.id === id) ?? null
  const chosen = selected.map(byId).filter((item): item is ProjectItem => item != null)
  const single = chosen.length === 1 ? chosen[0] : null

  /** Selects `ids` here and in the engine (where File's commands read it). */
  const choose = (ids: number[]) => {
    setSelected(ids)
    const key = ids.join()
    if (key === sent.current || readOnly) return
    sent.current = key
    pending.current += 1
    void run('project.select', { items: ids }).finally(() => (pending.current -= 1))
  }
  // The engine's selection changed by itself (an import, New Folder, a duplicate): shown here too.
  useEffect(() => {
    const engine = (summary?.selection ?? []).filter((id) => items.some((item) => item.id === id))
    const key = engine.join()
    if (pending.current > 0 || key === sent.current) return
    sent.current = key
    setSelected(engine)
  }, [summary, items])
  // Items gone (deleted, undone) leave the selection.
  useEffect(() => {
    setSelected((now) => {
      const kept = now.filter((id) => items.some((item) => item.id === id))
      return kept.length === now.length ? now : kept
    })
  }, [items])
  // A new folder's name is ready to type over once its row shows.
  useEffect(() => {
    const id = renameWhenShown.current
    const shown = rows.find((row) => row.item.id === id)?.item
    if (!shown) return
    renameWhenShown.current = null
    rename(shown)
  }, [rows])

  /** Opens the folders above `id`, so its row shows. */
  const showRow = (id: number) => {
    const above: number[] = []
    let at = byId(id)
    for (let depth = 0; at?.parent != null && depth < 32; depth += 1) {
      above.push(at.parent)
      at = byId(at.parent)
    }
    if (above.length) setOpen((now) => (above.every((folder) => now.has(folder)) ? now : new Set([...now, ...above])))
  }
  // Reveal Layer Source in Project: the item's folders open, it is selected and scrolled to.
  const revealed = useRef<{ item: number; rename?: boolean } | null>(null)
  useEffect(() => {
    if (!reveal || reveal === revealed.current || !items.some((item) => item.id === reveal.item)) return
    revealed.current = reveal
    setSearch('')
    showRow(reveal.item)
    choose([reveal.item])
    setActiveRow(String(reveal.item))
    if (reveal.rename && !readOnly) {
      // As the header's New Folder button: the new folder's name is ready to type over. Its row may
      // show already (the summary with it came first): then no change of rows follows to start it.
      const shown = search === '' ? rows.find((row) => row.item.id === reveal.item)?.item : undefined
      if (shown) rename(shown)
      else renameWhenShown.current = reveal.item
      return
    }
    requestAnimationFrame(() => {
      list.current?.scrollTo(String(reveal.item))
      list.current?.focus()
    })
  }, [reveal, items]) // eslint-disable-line react-hooks/exhaustive-deps

  const typeName = (item: ProjectItem) => t(`project.type.${item.kind}`)
  const detail = (item: ProjectItem) => {
    const size = item.size ? `${item.size[0]} × ${item.size[1]}` : ''
    const seconds = item.duration != null && item.kind !== 'still' && item.kind !== 'solid' ? t('project.seconds', { value: round(secondsOf(item.duration)) }) : ''
    return [size, seconds].filter(Boolean).join(' · ')
  }
  /** A double-click: a composition opens, footage and solids become a layer, a folder opens or closes. */
  const activate = (item: ProjectItem) => {
    if (item.kind === 'comp') {
      if (!readOnly) void run('comp.open', { comp: item.id })
    }
    else if (item.kind === 'folder') toggleFolder(item.id)
    else if (isLayerSource(item) && !readOnly) onPlace(item.id)
  }
  const toggleFolder = (id: number, to?: boolean) =>
    setOpen((now) => {
      const on = to ?? !now.has(id)
      if (on === now.has(id)) return now
      const next = new Set(now)
      if (on) next.add(id)
      else next.delete(id)
      return next
    })
  const rename = (item: ProjectItem) => {
    if (readOnly) return
    setRenaming(item.id)
  }
  /** Delete, asking first when layers use what goes (they go with it). */
  const remove = async (doomed: ProjectItem[]) => {
    if (readOnly || !doomed.length) return
    const ids = doomed.map((item) => item.id)
    const usage = await query<{ layers?: number; comps?: number }>('project.usage', { items: ids })
    if ((usage?.layers ?? 0) > 0) setDeleting({ items: doomed, layers: usage?.layers ?? 0, comps: usage?.comps ?? 0 })
    else void run('project.delete', { items: ids })
  }
  /** New Folder: inside `parent` (a folder) or at the top, named for renaming at once. */
  const newFolder = async (parent: number | null) => {
    if (readOnly) return
    const folderName = unusedName(items, t('project.folderName'))
    const made = parseAnswer<{ item?: number }>(await run('project.newFolder', { name: folderName, ...(parent != null ? { parent } : {}) }))
    if (made?.item == null) return
    if (parent != null) toggleFolder(parent, true)
    setSelected([made.item])
    sent.current = String(made.item)
    setActiveRow(String(made.item))
    renameWhenShown.current = made.item
  }
  /** New Composition from Selection: one composition holding every selected item (or one per item, when it is one). */
  const newCompFromSelection = async (from: ProjectItem[]) => {
    const ids = from.filter((item) => item.kind !== 'folder').map((item) => item.id)
    if (!ids.length || readOnly) return
    if ((await run('project.select', { items: ids })) === null) return
    sent.current = ids.join()
    await run('comp.newFromSelection', { single: ids.length > 1 })
  }
  const removeUnused = async () => {
    const answer = parseAnswer<{ removed?: number }>(await run('file.removeUnusedFootage', {}))
    if (answer) toast.success(t('project.removedUnused', { count: answer.removed ?? 0 }))
  }
  /** Moves `ids` into `folder` (null: the top of the project), leaving out a folder dropped into itself. */
  const moveInto = (ids: number[], folder: number | null) => {
    const within = (inner: number | null, outer: number) => {
      for (let at = inner, depth = 0; at != null && depth < 32; depth += 1) {
        if (at === outer) return true
        at = byId(at)?.parent ?? null
      }
      return false
    }
    const moving = ids.filter((id) => byId(id) && byId(id)?.parent !== folder && !(folder != null && within(folder, id)))
    if (!moving.length || readOnly) return
    if (folder != null) toggleFolder(folder, true)
    void run('project.move', { items: moving, folder })
  }

  /**
   * The panel's own keys, before the list's (which move, extend with Shift, select all with
   * Cmd/Ctrl+A, open and close folders with Right and Left, and ask for a rename on F2): Enter
   * renames, Delete and Backspace delete, and neither reaches the timeline.
   */
  const keyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (renaming !== null || event.target !== event.currentTarget) return
    const plain = !event.metaKey && !event.ctrlKey && !event.altKey
    if (event.key === 'Enter' && plain && !event.shiftKey) {
      if (single) rename(single)
    } else if ((event.key === 'Delete' || event.key === 'Backspace') && plain) void remove(chosen)
    else return
    event.preventDefault()
    event.stopPropagation()
  }

  /** Where a drag over `key`'s row would put the dragged items: into it (a folder) or beside it (its folder; none: the top). */
  const dropTarget = (key: string | null): string | null => {
    const item = key == null ? null : byId(Number(key))
    if (item == null) return null
    if (item.kind === 'folder') return String(item.id)
    const parent = parentOf(items, item)
    return parent == null ? null : String(parent)
  }

  const menuItems = menu?.item ? (selected.includes(menu.item.id) ? chosen : [menu.item]) : []
  const menuFirst = menuItems.length === 1 ? menuItems[0] : null
  const sources = menuItems.filter((item) => isLayerSource(item) && item.id !== info.comp?.id)
  const comps = menuItems.filter((item) => item.kind === 'comp')
  const folderFor = (item: ProjectItem | null) => (item == null ? null : item.kind === 'folder' ? item.id : parentOf(items, item))
  /** Where a row's menu opens: at the pointer, or (the Context Menu key) under the row. */
  const menuPoint = (key: string, event: { clientX?: number; clientY?: number }): ContextMenuPoint => {
    if (event.clientX || event.clientY) return { x: event.clientX ?? 0, y: event.clientY ?? 0 }
    const box = listElement.current?.querySelector(`[data-testid="motion-item-${key}"]`)?.getBoundingClientRect()
    return box ? { x: box.left + 24, y: box.bottom } : { x: 0, y: 0 }
  }

  const treeRows: ListRow[] = rows.map(({ item, depth }) => {
    const Icon = ICONS[item.kind] ?? ImageIcon
    const folder = item.kind === 'folder'
    const hex = labelHex(item.label)
    return {
      key: String(item.id),
      text: item.name,
      label: <span className="motion-project-name">{item.name}</span>,
      depth,
      expanded: folder ? open.has(item.id) || search.trim() !== '' : undefined,
      lead: (
        <>
          {/* Its colour label (Label in its menu). */}
          <span className="motion-label-swatch motion-project-label" style={{ width: 8, height: 8, background: hex ?? 'transparent', borderColor: hex ? undefined : 'transparent' }} data-label={item.label} data-testid={`motion-item-label-${item.id}`} aria-hidden="true" />
          <Icon size={14} aria-hidden="true" />
        </>
      ),
      trailing: <span className="motion-project-detail kui-muted">{detail(item)}</span>,
      // The active composition's name in bold.
      current: (item.kind === 'comp' && item.id === info.comp?.id) || undefined,
      draggable: !readOnly && renaming !== item.id,
      title: item.name,
      className: 'motion-project-row',
      data: { kind: item.kind, missing: item.footage?.missing || undefined },
      testId: `motion-item-${item.id}`,
      toggleTestId: `motion-item-twirl-${item.id}`,
    }
  })

  return (
    <Panel
      width={width}
      title={<span className="motion-project-title">{t('project.title')}</span>}
      // A read-only document has no Import, New Folder or New Composition.
      actions={
        readOnly ? undefined : (
          <>
            <IconButton icon={UploadIcon} label={t('project.import')} onClick={onImport} data-testid="motion-project-import" />
            <IconButton icon={FolderPlusIcon} label={t('project.newFolder')} onClick={() => void newFolder(folderFor(single))} data-testid="motion-project-new-folder" />
            <IconButton icon={NewCompIcon} label={t('project.newComp')} onClick={onNewComp} data-testid="motion-project-new-comp" />
          </>
        )
      }
      before={
        <div className="motion-project-search">
          <TextInput
            value={search}
            placeholder={t('project.search')}
            aria-label={t('project.search')}
            onChange={(event) => setSearch(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Escape' || event.key === 'ArrowDown' || event.key === 'Enter') {
                event.preventDefault()
                event.stopPropagation()
                if (event.key === 'Escape') setSearch('')
                list.current?.focus()
              }
            }}
            data-testid="motion-project-search"
          />
        </div>
      }
      after={
        <>
          <ProjectDetails items={chosen} typeName={typeName} />
          <div
            className="motion-panel-edge"
            data-side="right"
            role="separator"
            aria-orientation="vertical"
            aria-label={t('project.resize')}
            aria-valuenow={width}
            tabIndex={0}
            onPointerDown={(event) => {
              if (event.button !== 0) return
              event.preventDefault()
              event.currentTarget.setPointerCapture(event.pointerId)
              edge.current = { pointerId: event.pointerId, x: event.clientX, width }
            }}
            onPointerMove={(event) => {
              const current = edge.current
              if (current?.pointerId === event.pointerId) onWidth(current.width + event.clientX - current.x)
            }}
            onPointerUp={() => (edge.current = null)}
            onPointerCancel={() => (edge.current = null)}
            onKeyDown={(event) => {
              if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return
              event.preventDefault()
              event.stopPropagation()
              onWidth(width + (event.key === 'ArrowRight' ? 16 : -16))
            }}
            data-testid="motion-project-edge"
          />
          <ContextMenu at={menu?.at ?? null} onClose={() => setMenu(null)} label={t('project.title')} testId="motion-item-menu">
            {menuFirst?.kind === 'comp' ? <MenuItem label={t('project.open')} onSelect={() => activate(menuFirst)} testId="motion-item-menu-open" /> : null}
            {sources.length ? <MenuItem label={t('project.addToComp')} disabled={readOnly || !info.comp} onSelect={() => sources.forEach((item) => onPlace(item.id))} testId="motion-item-menu-add" /> : null}
            {menuItems.some((item) => item.kind !== 'folder') ? (
              <MenuItem label={t('project.newCompFrom')} disabled={readOnly} onSelect={() => void newCompFromSelection(menuItems)} testId="motion-item-menu-new-comp" />
            ) : null}
            {comps.length ? <MenuItem label={t('project.addToQueue')} disabled={readOnly} onSelect={() => onQueue(comps.map((item) => item.id))} testId="motion-item-menu-queue" /> : null}
            {menuFirst && isFootage(menuFirst) ? (
              <>
                <MenuSeparator />
                <MenuItem label={t('project.interpret')} disabled={readOnly} onSelect={() => onInterpret(menuFirst)} testId="motion-item-menu-interpret" />
                <MenuItem label={t('project.replace')} disabled={readOnly} onSelect={() => onReplace(menuFirst)} testId="motion-item-menu-replace" />
              </>
            ) : null}
            {menuItems.length && !readOnly ? (
              <LabelMenu
                current={menuItems.length && menuItems.every((item) => item.label === menuItems[0].label) ? menuItems[0].label : undefined}
                onLabel={(label) => void run('project.setLabel', { items: menuItems.map((item) => item.id), label })}
                onSelectGroup={() => void run('edit.selectLabelGroup', {})}
                testId="motion-item-menu"
              />
            ) : null}
            <MenuSeparator />
            <MenuItem label={t('project.newFolder')} disabled={readOnly} onSelect={() => void newFolder(folderFor(menu?.item ?? null))} testId="motion-item-menu-new-folder" />
            {menu?.item == null ? (
              <>
                <MenuItem label={t('project.import')} disabled={readOnly} onSelect={onImport} testId="motion-item-menu-import" />
                <MenuItem label={t('project.newComp')} disabled={readOnly} onSelect={onNewComp} testId="motion-item-menu-comp" />
              </>
            ) : null}
            {menuFirst ? <MenuItem label={t('project.rename')} shortcut="Enter" disabled={readOnly} onSelect={() => rename(menuFirst)} testId="motion-item-menu-rename" /> : null}
            {menuItems.length ? <MenuItem label={t('project.delete')} shortcut="Delete" disabled={readOnly} onSelect={() => void remove(menuItems)} testId="motion-item-menu-delete" /> : null}
            <MenuSeparator />
            <MenuItem label={t('project.removeUnused')} disabled={readOnly || !items.some((item) => (item.kind === 'still' || item.kind === 'video' || item.kind === 'audio' || item.kind === 'solid') && (item.uses ?? 0) === 0)} onSelect={() => void removeUnused()} testId="motion-item-menu-remove-unused" />
          </ContextMenu>
          {deleting ? (
            <Dialog
              title={deleting.items.length === 1 ? t('project.deleteTitle', { name: deleting.items[0].name }) : t('project.deleteTitleMany', { count: deleting.items.length })}
              testId="motion-delete-dialog"
              onClose={() => setDeleting(null)}
              actions={
                <>
                  <Button onClick={() => setDeleting(null)} data-testid="motion-delete-dialog-cancel">
                    {t('dialog.cancel')}
                  </Button>
                  <Button
                    variant="primary"
                    onClick={() => {
                      void run('project.delete', { items: deleting.items.map((item) => item.id) })
                      setDeleting(null)
                    }}
                    data-testid="motion-delete-dialog-ok"
                  >
                    {t('project.delete')}
                  </Button>
                </>
              }
            >
              <p>{t('project.deleteUsed', { layers: counted(t, 'count.layers', deleting.layers), comps: counted(t, 'count.compositions', deleting.comps) })}</p>
            </Dialog>
          ) : null}
        </>
      }
      bodyProps={{ className: 'motion-project-body' }}
      bodyRef={listElement}
      className="motion-project"
      testId="motion-project-panel"
    >
      <TreeView
        handle={list}
        label={t('project.title')}
        rows={treeRows}
        rowHeight={26}
        focus="list"
        selection="multiple"
        selectionOrder="click"
        selected={selected.map(String)}
        onSelect={(keys) => choose(keys.map(Number))}
        active={activeRow}
        onActiveChange={setActiveRow}
        clearOnBackground
        onToggle={(key, expanded) => toggleFolder(Number(key), expanded)}
        onActivate={(key) => {
          const item = byId(Number(key))
          if (item) activate(item)
        }}
        onKeyDown={keyDown}
        // The list's rename field opens with the name in it and selected, ready to type over; Enter
        // and Escape give the keyboard back to the list.
        renaming={renaming === null ? null : String(renaming)}
        onRename={(key, text) => {
          setRenaming(null)
          const item = byId(Number(key))
          const next = text?.trim()
          if (item && next && next !== item.name) void run('project.rename', { item: item.id, name: next })
        }}
        renameLabel={t('project.rename')}
        renameTestId={renaming === null ? undefined : `motion-item-rename-${renaming}`}
        onRenameRequest={(key) => {
          const item = byId(Number(key))
          if (item) rename(item)
        }}
        // A read-only document has no item menu: its rows edit, and Open runs `comp.open`, declared as
        // a change, which the shell refuses there.
        onContextMenu={(key, event) => {
          const item = byId(Number(key))
          if (item && !readOnly) setMenu({ at: menuPoint(key, event as { clientX?: number; clientY?: number }), item })
        }}
        onBackgroundContextMenu={(event) => {
          if (!readOnly) setMenu({ at: { x: event.clientX, y: event.clientY }, item: null })
        }}
        draggable={!readOnly}
        onDragStart={(key, event) => {
          const item = byId(Number(key))
          if (!item) return
          const ids = selected.includes(item.id) ? selected : [item.id]
          if (!selected.includes(item.id)) choose([item.id])
          event.dataTransfer.setData(ITEMS_MIME, JSON.stringify(ids))
          if (isLayerSource(item)) event.dataTransfer.setData(ITEM_MIME, String(item.id))
          event.dataTransfer.setData('text/plain', item.name)
          event.dataTransfer.effectAllowed = 'copyMove'
        }}
        // A drag over an item lands in its folder (marked), over the empty space at the top.
        resolveDrop={({ key }) => ({ key: dropTarget(key), position: 'inside' })}
        canDrop={(_target, event) => {
          if (readOnly || !event.dataTransfer.types.includes(ITEMS_MIME)) return false
          event.dataTransfer.dropEffect = 'move'
          return true
        }}
        onDrop={(target, event) => {
          const ids = parseAnswer<number[]>(event.dataTransfer.getData(ITEMS_MIME))
          if (!Array.isArray(ids)) return
          moveInto(
            ids.filter((id) => typeof id === 'number'),
            target.key == null ? null : Number(target.key),
          )
        }}
        empty={<p className="kui-muted motion-empty">{search.trim() ? t('project.noMatch', { search: search.trim() }) : t(readOnly ? 'project.emptyView' : 'project.empty')}</p>}
        data={{ selection: selected.join(' ') }}
        className="motion-project-list"
        testId="motion-project-list"
      />
    </Panel>
  )
}

/** The selected item's details under the list: what it is, its size, length and rate, how many layers use it, and how footage is interpreted. */
function ProjectDetails({ items, typeName }: { items: ProjectItem[]; typeName: (item: ProjectItem) => string }) {
  const { t } = useKitEditor()
  if (!items.length) return null
  if (items.length > 1)
    return (
      <div className="motion-project-info" role="status" data-testid="motion-project-info">
        <span className="kui-muted">{t('project.info.many', { count: items.length })}</span>
      </div>
    )
  const item = items[0]
  const footage = item.footage
  const rows: Array<[string, string, string]> = [['type', t('project.info.type'), typeName(item)]]
  if (item.size) rows.push(['size', t('project.info.size'), `${item.size[0]} × ${item.size[1]}`])
  if (item.duration != null && item.kind !== 'still' && item.kind !== 'solid' && item.kind !== 'folder') rows.push(['duration', t('project.info.duration'), t('project.seconds', { value: round(secondsOf(item.duration)) })])
  if (item.frameRate != null) rows.push(['frameRate', t('project.info.frameRate'), footage?.conformed ? t('project.info.conformed', { fps: round(item.frameRate), native: round(footage.nativeFrameRate) }) : t('project.info.fps', { fps: round(item.frameRate) })])
  if (footage) {
    if (footage.hasVideo) rows.push(['alpha', t('project.info.alpha'), t(`interpret.alpha.${footage.alphaChannel}`)])
    if (footage.loop > 1) rows.push(['loop', t('project.info.loop'), t('project.info.times', { count: footage.loop })])
    if (footage.hasVideo && Math.abs(footage.pixelAspect - 1) > 1e-6) rows.push(['pixelAspect', t('project.info.pixelAspect'), String(round(footage.pixelAspect))])
    if (footage.missing) rows.push(['missing', t('project.info.file'), t('project.info.missing')])
  }
  if (item.uses != null) rows.push(['uses', t('project.info.uses'), counted(t, 'project.info.usedTimes', item.uses)])
  return (
    <div className="motion-project-info" data-testid="motion-project-info" data-item={item.id}>
      <strong className="motion-project-info-name" title={item.name}>
        {item.name}
      </strong>
      <dl>
        {rows.map(([key, label, value]) => (
          <div key={key} data-testid={`motion-project-info-${key}`}>
            <dt className="kui-muted">{label}</dt>
            <dd>{value}</dd>
          </div>
        ))}
      </dl>
    </div>
  )
}
