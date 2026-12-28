import { useEffect, useState } from 'react'
import { ColorPicker, Popover, PopoverContent, PopoverTrigger, parseHex, rgbToHex, useKitEditor } from '@kition/base/editor'
import { SwatchButton } from '@kition/tessera/ui'
import { hexOf as kdmHexOf } from '../color'

/** A colour as the engine gives it (a `kdm.Color`), or a "#rrggbb" string, as "#RRGGBB". */
export function hexOf(value: unknown): string {
  if (typeof value === 'string' && parseHex(value)) return rgbToHex(parseHex(value) ?? [0, 0, 0])
  return kdmHexOf(value)
}

/**
 * A colour's swatch: a click opens the colour picker (with its hex and RGB fields) in a popover
 * beside it. `onChange` hears every move of the picker (`final: false`) and once more when it ends.
 */
export function ColorSwatch({ value, label, onChange, testId, readOnly = false, mixed = false }: { value: string; label: string; onChange: (hex: string, final: boolean) => void; testId: string; readOnly?: boolean; mixed?: boolean }) {
  const { t } = useKitEditor()
  const [open, setOpen] = useState(false)
  // The picker shows what it was dragged to until the engine's value catches up.
  const [shown, setShown] = useState(value)
  useEffect(() => setShown(value), [value])
  const rgb = parseHex(shown) ?? parseHex(value) ?? [0, 0, 0]
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild disabled={readOnly}>
        <SwatchButton
          className="motion-swatch"
          color={mixed ? null : value}
          data-mixed={mixed || undefined}
          aria-label={`${label}: ${mixed ? t('text.mixed') : value}`}
          title={t('dialog.pickColor')}
          data-testid={`${testId}-swatch`}
        />
      </PopoverTrigger>
      <PopoverContent
        className="motion-color-popover"
        align="start"
        onFocusOutside={(event) => {
          // While text is edited on the canvas the editor gives its hidden text field the focus
          // back after every click: that is no reason to close the picker.
          if (event.target instanceof Element && event.target.classList.contains('kui-text-sink')) event.preventDefault()
        }}
        onEscapeKeyDown={(event) => {
          // Escape closes the picker only, not a dialog it is in.
          event.stopPropagation()
        }}
        data-testid={`${testId}-popover`}
      >
        <ColorPicker
          value={rgb}
          onChange={(next, final) => {
            const hex = rgbToHex(next)
            setShown(hex)
            onChange(hex, final)
          }}
          testId={`${testId}-picker`}
        />
      </PopoverContent>
    </Popover>
  )
}
