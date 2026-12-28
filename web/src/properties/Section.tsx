import { useState, type ReactNode } from 'react'
import { Disclosure } from '@kition/base/editor'

const KEY = 'kition-motion.sections'

/** Which sections and groups the person opened or closed, per layer type, for the session. */
function remembered(): Record<string, boolean> {
  try {
    return JSON.parse(globalThis.sessionStorage?.getItem(KEY) ?? '{}') as Record<string, boolean>
  } catch {
    return {}
  }
}

/** Opens or closes the section or group `key` of layer type `scope`, as a click on it would. */
export function remember(key: string, open: boolean) {
  const all = remembered()
  all[key] = open
  try {
    sessionStorage.setItem(KEY, JSON.stringify(all))
  } catch {
    // Storage refused (private mode): the panel forgets on the next layer.
  }
}

/**
 * Whether the section or group `key` is open, remembered per layer kind (`text`, `shape`) for the
 * session; `byDefault` until the person toggles it.
 */
export function useOpen(scope: string, key: string, byDefault: boolean) {
  const id = `${scope}:${key}`
  const [, redraw] = useState(0)
  const stored = remembered()[id]
  const open = stored ?? byDefault
  const set = (next: boolean) => {
    remember(id, next)
    redraw((n) => n + 1)
  }
  return [open, set] as const
}

/**
 * A collapsible section of the Properties panel (Tessera's Disclosure), its state remembered per
 * layer type. `actions` sit at the right of its header.
 */
export function Section({ scope, id, title, children, byDefault = true, actions, testId }: { scope: string; id: string; title: ReactNode; children: ReactNode; byDefault?: boolean; actions?: ReactNode; testId?: string }) {
  const [open, setOpen] = useOpen(scope, id, byDefault)
  return (
    <Disclosure
      className="motion-section"
      title={title}
      open={open}
      onOpenChange={setOpen}
      chevronSize={13}
      actions={actions}
      // The header row always: a section with and without actions lines up the same.
      headerProps={{ 'data-testid': undefined }}
      triggerProps={{ 'data-testid': testId ? `${testId}-toggle` : undefined }}
      testId={testId}
    >
      {children}
    </Disclosure>
  )
}

/** A group the panel shows next and scrolls to (an item just added from an Add menu). */
let pendingReveal: string | null = null

/**
 * Opens every group from the section down to the group at `path` (of layer type `scope`) and has
 * it scroll into view once the panel draws it: what was just added is shown, not left inside
 * closed groups.
 */
export function reveal(scope: string, path: string) {
  const parts = path.split('/')
  for (let at = 1; at <= parts.length; at += 1) remember(`${scope}:${parts.slice(0, at).join('/')}`, true)
  pendingReveal = path
}

/** Whether `path` is the group to reveal now (taken once). */
export function takeReveal(path: string) {
  if (pendingReveal !== path) return false
  pendingReveal = null
  return true
}
