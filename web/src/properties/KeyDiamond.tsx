import { useState } from 'react'
import { DiamondIcon as Diamond } from '@kition/tessera/icons/react'
import { ContextMenu, IconButton, MenuItem, useKitEditor, type ContextMenuPoint } from '@kition/base/editor'
import { ticks } from '../ticks'

/** Whether `times` (composition seconds) has a keyframe at `time`, within half a frame. */
export function keyAt(times: readonly number[], time: number, frame: number) {
  return times.some((at) => Math.abs(at - time) < frame / 2)
}

/**
 * A property's keyframe diamond (the Properties panel's and the timeline's), the stopwatch:
 * hollow when the property is not animated, outlined in the accent colour when it is, filled when
 * it has a keyframe at the current time. A click starts animation on a still property (a keyframe
 * here), adds a keyframe between keyframes, or removes the one here. Alt-click adds an expression,
 * or removes the one there (in the panel and on the timeline alike); 清除动画 in its right-click
 * menu removes every keyframe (the property keeps its value here). Each is one undo step.
 */
export function KeyDiamond({ layer, path, name, times, time, frame, testId, readOnly, expression }: { layer: number; path: string; name: string; times: readonly number[]; time: number; frame: number; testId: string; readOnly: boolean; expression?: boolean }) {
  const { run, t } = useKitEditor()
  const [menu, setMenu] = useState<ContextMenuPoint | null>(null)
  const here = keyAt(times, time, frame)
  const animated = times.length > 0
  const label = t(here ? 'removeKey' : 'addKey', { name })
  const clear = () => void run('prop.toggleAnimation', { layer, path, value: false })
  // A read-only document: the diamond shows whether the property is animated and has a keyframe
  // here, with nothing to press (a still property's place is left blank).
  if (readOnly) {
    return animated ? (
      <span className="motion-key-spacer motion-key-state" role="img" aria-label={name} title={name} data-animated data-key-here={here || undefined} data-testid={testId}>
        <Diamond size={12} aria-hidden="true" />
      </span>
    ) : (
      <span className="motion-key-spacer" aria-hidden="true" data-testid={testId} />
    )
  }
  return (
    <>
      <IconButton
        icon={Diamond}
        iconSize={12}
        size="2xs"
        className="motion-key-button"
        data-animated={animated}
        data-key-here={here || undefined}
        label={label}
        title={expression === undefined ? label : `${label}${t('expr.altHint')}`}
        disabled={readOnly}
        onClick={(event) => {
          if (event.altKey) {
            if (expression !== undefined) void run('prop.setExpression', expression ? { layer, path, expression: '' } : { layer, path, enabled: true })
            return
          }
          void (here ? run('prop.toggleKey', { layer, path }) : run('prop.addKey', { layer, path, time: ticks(time), timeBase: 'comp' }))
        }}
        onContextMenu={(event) => {
          if (readOnly) return
          event.preventDefault()
          event.stopPropagation()
          setMenu({ x: event.clientX, y: event.clientY })
        }}
        data-testid={testId}
      />
      <ContextMenu at={menu} onClose={() => setMenu(null)} label={name} testId={`${testId}-menu`}>
        <MenuItem label={label} onSelect={() => void (here ? run('prop.toggleKey', { layer, path }) : run('prop.addKey', { layer, path, time: ticks(time), timeBase: 'comp' }))} testId={`${testId}-menu-key`} />
        <MenuItem label={t('clearAnimation')} disabled={!animated} onSelect={clear} testId={`${testId}-menu-clear`} />
        {expression === undefined ? null : expression ? (
          <MenuItem label={t('expr.remove')} onSelect={() => void run('prop.setExpression', { layer, path, expression: '' })} testId={`${testId}-menu-expression`} />
        ) : (
          <MenuItem label={t('expr.add')} onSelect={() => void run('prop.setExpression', { layer, path, enabled: true })} testId={`${testId}-menu-expression`} />
        )}
      </ContextMenu>
    </>
  )
}
