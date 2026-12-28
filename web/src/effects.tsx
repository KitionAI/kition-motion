import { useMemo, useRef, useState } from 'react'
import { SearchIcon as Search, SparklesIcon as Sparkles, RotateCwIcon as Again, StarIcon } from '@kition/tessera/icons/react'
import { Button, Dialog, IconButton, MenuItem, RibbonButton, RibbonGroup, RibbonMenu, TextInput, useKitEditor, useReadOnly, type MenuRow } from '@kition/base/editor'
import { SuggestionList, type ListGroup, type ListRow, type SuggestionListHandle } from '@kition/tessera/ui'
import type { EffectParam } from './properties/meta'
import { counted } from './strings'

/** One effect the engine has (`effect.list`), with its parameters for the Properties panel. */
export type MotionEffect = { id: string; name: string; category: string; params?: EffectParam[] }

/** The kit row that applies an effect: `kit:effect:<id>`. */
export const EFFECT_PREFIX = 'kit:effect:'
/** The kit row that opens Find Effect. */
export const FIND_EFFECT = 'kit:find-effect'

/** Categories left out of the menus: effects kept only so old projects open. */
const LEFT_OUT = new Set(['Obsolete'])

/** The effects by category, categories and effects in alphabetical order (as the engine lists them). */
export function effectCategories(effects: readonly MotionEffect[]) {
  const categories = new Map<string, MotionEffect[]>()
  for (const effect of effects) {
    if (LEFT_OUT.has(effect.category)) continue
    const list = categories.get(effect.category) ?? []
    list.push(effect)
    categories.set(effect.category, list)
  }
  return categories
}

/** The Effect menu: Find Effect, Last Effect, then a submenu per category. */
export function effectRows(effects: readonly MotionEffect[]): MenuRow[] {
  const rows: MenuRow[] = [
    { path: ['Effect'], label: 'Find Effect…', command: FIND_EFFECT },
    { path: ['Effect'], label: 'Last Effect', command: 'effect.applyLast' },
  ]
  const categories = effectCategories(effects)
  if (categories.size) rows.push({ path: ['Effect'], label: '---', command: '---' })
  for (const [category, list] of categories) for (const effect of list) rows.push({ path: ['Effect', category], label: effect.name, command: `${EFFECT_PREFIX}${effect.id}` })
  return rows
}

/**
 * The Effect tab's ribbon (Single line and Classic): Find Effect, Last Effect, and a drop-down
 * per category, instead of a button for each of several hundred effects.
 */
export function EffectRibbon({ effects, onCommand, lastEffect }: { effects: readonly MotionEffect[]; onCommand: (command: string) => void; lastEffect: boolean }) {
  const { enabled, phrase: p } = useKitEditor()
  const readOnly = useReadOnly()
  const can = !readOnly && enabled('effect.apply')
  return (
    <>
      <RibbonGroup label={p('Effect')} icon={Sparkles}>
        <RibbonButton icon={Search} label={p('Find Effect…')} size="large" primary disabled={readOnly} onClick={() => onCommand(FIND_EFFECT)} data-testid="motion-effect-find" />
        <RibbonButton icon={Again} label={p('Last Effect')} primary disabled={!can || !lastEffect} onClick={() => onCommand('effect.applyLast')} data-testid="motion-effect-last" />
      </RibbonGroup>
      <RibbonGroup label={p('Categories')} icon={Sparkles}>
        {[...effectCategories(effects)].map(([category, list]) => (
          <RibbonMenu key={category} label={p(category)} size="small" disabled={!can} testId={`motion-effect-category-${category}`}>
            {list.map((effect) => (
              <MenuItem key={effect.id} label={p(effect.name)} onSelect={() => onCommand(`${EFFECT_PREFIX}${effect.id}`)} />
            ))}
          </RibbonMenu>
        ))}
      </RibbonGroup>
    </>
  )
}

/** How many matches Find Effect lists at once. */
const SHOWN = 60

const RECENT_KEY = 'kition-motion.effects-recent'
const FAVOURITE_KEY = 'kition-motion.effects-favourite'
/** How many effects Recently Used keeps. */
const RECENT = 8

function stored(key: string): string[] {
  try {
    const list = JSON.parse(globalThis.localStorage?.getItem(key) ?? '[]') as unknown
    return Array.isArray(list) ? list.filter((id): id is string => typeof id === 'string') : []
  } catch {
    return []
  }
}
function store(key: string, list: string[]) {
  try {
    localStorage.setItem(key, JSON.stringify(list))
  } catch {
    // Kept for this page only.
  }
}

/** An effect just applied goes first in Recently Used (kept in this browser). */
export function rememberEffect(id: string) {
  store(RECENT_KEY, [id, ...stored(RECENT_KEY).filter((each) => each !== id)].slice(0, RECENT))
}

/**
 * Find Effect, the effect browser: with nothing typed, the favourites (starred), the effects used
 * last, then every category (opened with a click on its heading), each effect with a one-line
 * description (what it does, `effectAbout.ts`, and its first parameters); typing lists the effects
 * whose name (English or translated) or category contains it. The keyboard stays in the search
 * field: Up and Down choose, Enter or a click applies to the selected layers (Tessera's
 * SuggestionList); the star in an effect's row adds it to the favourites or takes it out (kept in
 * this browser).
 */
export function FindEffectDialog({ effects, onApply, onClose }: { effects: readonly MotionEffect[]; onApply: (effect: MotionEffect) => void; onClose: () => void }) {
  const { enabled, phrase: p, t } = useKitEditor()
  const list = useRef<SuggestionListHandle>(null)
  const [text, setText] = useState('')
  const [active, setActive] = useState<string | null>(null)
  const [favourites, setFavourites] = useState(() => stored(FAVOURITE_KEY))
  const [recent] = useState(() => stored(RECENT_KEY))
  const [openCategories, setOpenCategories] = useState<ReadonlySet<string>>(() => new Set())
  const can = enabled('effect.apply')
  const categories = useMemo(() => effectCategories(effects), [effects])
  const all = useMemo(() => [...categories.values()].flat(), [categories])
  const byId = useMemo(() => new Map(all.map((effect) => [effect.id, effect])), [all])
  const query = text.trim().toLowerCase()
  const matches = useMemo(() => {
    if (!query) return all
    // Names that start with the text first, then names that contain it, then categories that do.
    const rank = (effect: MotionEffect) => {
      const names = [effect.name, p(effect.name)].map((name) => name.toLowerCase())
      if (names.some((name) => name.startsWith(query))) return 0
      if (names.some((name) => name.includes(query))) return 1
      return [effect.category, p(effect.category)].some((name) => name.toLowerCase().includes(query)) ? 2 : 3
    }
    return all
      .map((effect) => ({ effect, rank: rank(effect) }))
      .filter((match) => match.rank < 3)
      .sort((a, b) => a.rank - b.rank)
      .map((match) => match.effect)
  }, [all, p, query])
  // With nothing typed: the groups shown, in order (a category's effects only once it is opened).
  const sections = useMemo(() => {
    if (query) return [{ id: 'matches', label: '', effects: matches.slice(0, SHOWN) }]
    const pick = (ids: string[]) => ids.map((id) => byId.get(id)).filter((effect): effect is MotionEffect => effect != null)
    return [
      ...(favourites.length ? [{ id: 'favourites', label: t('effect.favourites'), effects: pick(favourites) }] : []),
      ...(recent.length ? [{ id: 'recent', label: t('effect.recent'), effects: pick(recent) }] : []),
      ...[...categories].map(([category, list]) => ({ id: `category-${category}`, label: p(category), effects: list, category })),
    ]
  }, [query, matches, favourites, recent, categories, byId, p, t])
  const keyOf = (group: string, effect: MotionEffect) => `${group}:${effect.id}`
  const effectOf = (key: string | null) => (key ? byId.get(key.slice(key.indexOf(':') + 1)) : undefined)
  const apply = (effect: MotionEffect | undefined) => {
    if (!effect || !can) return
    onApply(effect)
    onClose()
  }
  const toggleFavourite = (id: string) =>
    setFavourites((now) => {
      const next = now.includes(id) ? now.filter((each) => each !== id) : [...now, id]
      store(FAVOURITE_KEY, next)
      return next
    })
  /** An effect's one-line description: what it does (`effect.desc.<id>`, where it has one), and its first parameters. */
  const about = (effect: MotionEffect) => {
    // Its first settings, by their names in the editor's language (`PARAM_NAMES_ZH` names them in
    // Chinese; none is left out).
    const all = effect.params ?? []
    const named = all.map((param) => p(param.name))
    const params = named.slice(0, 3)
    const more = all.length > params.length ? '…' : ''
    const settings = params.length ? t('effect.params', { names: params.join(t('effect.listSeparator')) + more }) : all.length ? counted(t, 'effect.paramCount', all.length) : t('effect.noParams')
    const key = `effect.desc.${effect.id}`
    const own = t(key)
    // Without its own line, only its settings (not its category's words standing in for it).
    return own && own !== key ? `${own} · ${settings}` : settings
  }
  const rows: ListRow[] = sections.flatMap((section) =>
    section.effects.map((effect) => {
      const line = about(effect)
      const starred = favourites.includes(effect.id)
      return {
        key: keyOf(section.id, effect),
        text: p(effect.name),
        label: (
          <span className="motion-effect-name">
            <span>{p(effect.name)}</span>
            {/* Its category, where the list is not already under it. */}
            {'category' in section ? null : <span className="kui-muted">{p(effect.category)}</span>}
          </span>
        ),
        description: (
          <span className="motion-effect-about" data-testid={`motion-effect-about-${effect.id}`}>
            {line}
          </span>
        ),
        group: section.id === 'matches' ? undefined : section.id,
        disabled: !can,
        title: line,
        className: 'motion-effect-option',
        trailing: (
          <IconButton
            icon={StarIcon}
            iconSize={15}
            size="2xs"
            tabIndex={-1}
            className="motion-effect-star"
            pressed={starred}
            label={t(starred ? 'effect.unfavourite' : 'effect.favourite', { name: p(effect.name) })}
            onClick={() => toggleFavourite(effect.id)}
            data-testid={`motion-effect-star-${section.id}-${effect.id}`}
          />
        ),
        testId: section.id === 'matches' || section.id.startsWith('category-') ? `motion-effect-option-${effect.id}` : `motion-effect-${section.id}-${effect.id}`,
      }
    }),
  )
  const groups: ListGroup[] | undefined = query
    ? undefined
    : sections.map((section) =>
        'category' in section && section.category
          ? { key: section.id, label: section.label, expanded: openCategories.has(section.category), trailing: <span className="kui-muted">{section.effects.length}</span>, testId: `motion-effect-group-${section.id}` }
          : { key: section.id, label: section.label, testId: `motion-effect-group-${section.id}` },
      )
  const current = effectOf(active)
  return (
    <Dialog
      title={t('effect.find')}
      testId="motion-effect-dialog"
      onClose={onClose}
      actions={
        <>
          <Button onClick={onClose} data-testid="motion-effect-dialog-cancel">
            {t('dialog.cancel')}
          </Button>
          <Button variant="primary" disabled={!can || !current} onClick={() => apply(current)} data-testid="motion-effect-dialog-ok">
            {t('effect.apply')}
          </Button>
        </>
      }
    >
      <div className="motion-form motion-effect-find">
        <TextInput
          value={text}
          autoFocus
          prefix={<Search size={14} aria-hidden="true" />}
          placeholder={t('effect.search')}
          aria-label={t('effect.search')}
          onChange={(event) => setText(event.target.value)}
          // Up, Down and Enter go to the list; every other key types.
          onKeyDown={(event) => {
            list.current?.handleKey(event)
          }}
          data-testid="motion-effect-search"
        />
        {can ? null : <p className="kui-muted">{t('effect.selectFirst')}</p>}
        <SuggestionList
          handle={list}
          label={t('effect.find')}
          rows={rows}
          groups={groups}
          onGroupToggle={(key, open) => {
            const category = key.slice('category-'.length)
            setOpenCategories((now) => {
              if (now.has(category) === open) return now
              const next = new Set(now)
              if (open) next.add(category)
              else next.delete(category)
              return next
            })
          }}
          resetKey={query}
          onActiveChange={setActive}
          onActivate={(key) => apply(effectOf(key))}
          empty={query ? <p className="kui-muted">{t('effect.none')}</p> : undefined}
          className="motion-effect-list"
          testId="motion-effect-list"
        />
        {query && matches.length > SHOWN ? <p className="kui-muted">{t('effect.more', { count: matches.length - SHOWN })}</p> : null}
      </div>
    </Dialog>
  )
}
