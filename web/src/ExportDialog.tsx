import { useRef, useState } from 'react'
import { Button, Checkbox, Dialog, Field, Select, TextInput, toast, useKitEditor, type HostConnection, type KitEngine } from '@kition/sdk/editor'
import type { MotionInfo } from './motion'
import { counted } from './strings'
import { Said, failed } from './errors'

/**
 * The dialog's choices of format and the `format` of `file.export` (the one export command,
 * `crates/engine/engine/src/commands/export.rs`) each one is, which is also the file's extension:
 * movies in one file, PNG and JPEG sequences (`sequence`: a numbered file per frame, into a
 * folder), WAV sound alone, the current frame as one PNG (Save Frame As), and Lottie as JSON or
 * dotLottie. Every one is a format of the manifest's `exports`.
 */
const FORMATS = [
  { id: 'h264', extension: 'mp4' },
  { id: 'webm', extension: 'webm' },
  { id: 'gif', extension: 'gif' },
  { id: 'png', extension: 'png' },
  { id: 'jpeg', extension: 'jpg' },
  { id: 'wav', extension: 'wav' },
  // The current frame as a PNG beside the project (File ▸ Export ▸ Save Frame As).
  { id: 'frame', extension: 'png' },
  // A Lottie animation: vector, for the web and apps; no size, range or rate to choose.
  { id: 'lottie', extension: 'json' },
  // The same animation zipped (dotLottie).
  { id: 'dotlottie', extension: 'lottie' },
] as const

type Format = (typeof FORMATS)[number]['id']

/** The formats written as a numbered file per frame. */
export const SEQUENCES: ReadonlySet<string> = new Set(['png', 'jpeg'])

/** The Lottie formats: the engine writes them at once, with what Lottie could not carry. */
const LOTTIE: ReadonlySet<string> = new Set(['lottie', 'dotlottie'])

/** `file.export`'s parameters, as the dialog sets them. */
export type ExportParams = { format: string } & Record<string, unknown>

/** The bytes of a file `file.export` answered (its base64 `data`). */
export function fromBase64(text: string): Uint8Array {
  const raw = atob(text)
  const bytes = new Uint8Array(raw.length)
  for (let index = 0; index < raw.length; index += 1) bytes[index] = raw.charCodeAt(index)
  return bytes
}

/** An image sequence's file names: the name, an underscore and the frame number (`[#####]`, five digits). */
export const sequenceName = (name: string, extension: string) => `${name}_[#####].${extension}`

/**
 * Hands a finished export's files to the host (`exportFinishFiles`, then `takeFile` each): the
 * movie or sound, or every frame of a sequence, into `folder` (inside the project's folder, made as
 * needed). Answers the paths written.
 */
export async function writeExport(doc: KitEngine, host: HostConnection, folder: string): Promise<string[]> {
  const names = JSON.parse(await doc.invoke<string>('exportFinishFiles')) as string[]
  const written: string[] = []
  for (const name of names) {
    const bytes = await doc.invoke<Uint8Array | undefined>('takeFile', name)
    if (!bytes) throw new Error(`the engine kept no ${name}`)
    written.push(await host.exportFile([folder, name].filter(Boolean).join('/'), bytes))
  }
  return written
}

/** A whole number of pixels from 16 to 8192 typed in a field, or null. */
function side(text: string) {
  const value = Number(text.trim())
  return Number.isInteger(value) && value >= 16 && value <= 8192 ? value : null
}

/** A name for a file: the composition's, without characters a file name cannot have. */
const fileName = (name: string) => name.replace(/[\\/:*?"<>|]+/g, '_').trim() || 'Composition'

/** The dialog's sizes below full as `file.export`'s `scale`. */
const SCALES: Record<'half' | 'third' | 'quarter', number> = { half: 0.5, third: 1 / 3, quarter: 0.25 }

/** How far the engine's export is (`exportStart` and `exportStep` answer it). */
type Progress = { done: number; total: number; finished: boolean }

/** How long the engine renders per `exportStep` call before it answers (and can hear Cancel). */
const STEP_MS = 120

/**
 * Export: a form over `file.export`. The active composition (all of it or its work area) at full,
 * half, third, quarter or a custom size, at its frame rate or half of it, as H.264 MP4, WebM,
 * animated GIF, a PNG or JPEG sequence or WAV, written beside the project by the host. The engine
 * renders those a little at a time (`exportStart` with `file.export`'s parameters, then
 * `exportStep` until it has finished, then `exportFinish` hands over the file), so the dialog
 * shows the frames done and Cancel stops the render between two steps and writes no file. Lottie
 * and the current frame are one `file.export` call.
 */
export function ExportDialog({ info, doc, lottie = false, onClose, onSaveFrame }: { info: MotionInfo; doc: KitEngine | null; lottie?: boolean; onClose: () => void; /** Save Frame As: the current frame as a PNG beside the project. */ onSaveFrame: () => Promise<void> }) {
  const { host, t, run } = useKitEditor()
  const comp = info.comp
  const [format, setFormat] = useState<Format>(lottie ? 'lottie' : 'h264')
  const [span, setSpan] = useState<'comp' | 'workArea'>('comp')
  const [size, setSize] = useState<'full' | 'half' | 'third' | 'quarter' | 'custom'>('full')
  const [width, setWidth] = useState(String(comp?.width ?? 1920))
  const [height, setHeight] = useState(String(comp?.height ?? 1080))
  const [rate, setRate] = useState<'comp' | 'half'>('comp')
  const [busy, setBusy] = useState(false)
  const [progress, setProgress] = useState<Progress | null>(null)
  // Lottie: its options, and what the engine said the file could not carry (shown before closing).
  const [expressions, setExpressions] = useState(false)
  const [textAsShapes, setTextAsShapes] = useState(false)
  const [warnings, setWarnings] = useState<string[] | null>(null)
  // A PNG sequence's alpha (on: a transparent background stays transparent), and the folder a sequence goes in.
  const [alpha, setAlpha] = useState(true)
  const [folderName, setFolderName] = useState(() => fileName(comp?.name ?? 'Composition'))
  const cancelled = useRef(false)
  // Close once the render has stopped (Escape, or Cancel pressed again while it was stopping).
  const closeWhenStopped = useRef(false)
  const [stopping, setStopping] = useState(false)
  // The last export was stopped: the dialog says so above its settings.
  const [stopped, setStopped] = useState(false)
  if (!comp) return null
  const w = side(width)
  const h = side(height)
  const sequence = SEQUENCES.has(format)
  const folderOk = !sequence || (folderName.trim() !== '' && !/[\\:*?"<>|]|\.\./.test(folderName))
  const valid = (size !== 'custom' || (w !== null && h !== null)) && folderOk
  const [start, end] = comp.workArea
  const seconds = (value: number) => Math.round(value * 100) / 100

  const render = async () => {
    if (!doc || !valid || busy) return
    setBusy(true)
    const extension = FORMATS.find((each) => each.id === format)?.extension ?? 'mp4'
    const folder = host.init.document.path.split('/').slice(0, -1).join('/')
    const path = [folder, `${fileName(comp.name)}.${extension}`].filter(Boolean).join('/')
    if (LOTTIE.has(format)) {
      await exportLottie(path, { format: extension, includeExpressions: expressions, textAsShapes })
      return
    }
    if (format === 'frame') {
      await onSaveFrame()
      setBusy(false)
      onClose()
      return
    }
    // `file.export`'s parameters: only those that apply to the format (the engine refuses the rest).
    const pictures = format !== 'wav'
    const settings: ExportParams = {
      format: extension,
      ...(sequence ? { sequence: true } : {}),
      range: span,
      ...(pictures && size === 'custom' && w !== null && h !== null ? { width: w, height: h } : {}),
      ...(pictures && size !== 'custom' && size !== 'full' ? { scale: SCALES[size] } : {}),
      ...(pictures && rate === 'half' ? { fps: Math.round((comp.fps / 2) * 1000) / 1000 } : {}),
      ...(format === 'png' && alpha ? { background: 'transparent' } : {}),
    }
    // A sequence: numbered files into a folder of their own beside the project.
    const target = sequence ? [folder, folderName.trim().replace(/^\/+|\/+$/g, '')].filter(Boolean).join('/') : folder
    const engineName = sequence ? sequenceName(fileName(comp.name), extension) : (path.split('/').pop() ?? path)
    cancelled.current = false
    closeWhenStopped.current = false
    setStopped(false)
    const read = (json: string) => JSON.parse(json) as Progress
    try {
      let now = read(await doc.invoke<string>('exportStart', engineName, JSON.stringify(settings)))
      setProgress(now)
      while (!now.finished && !cancelled.current) {
        now = read(await doc.invoke<string>('exportStep', STEP_MS))
        if (!cancelled.current) setProgress(now)
      }
      if (cancelled.current) {
        await doc.invoke<boolean>('exportCancel')
        toast.info(t('export.cancelled'))
        setBusy(false)
        setStopping(false)
        setProgress(null)
        setStopped(true)
        if (closeWhenStopped.current) onClose()
        return
      }
      const written = await writeExport(doc, host, target)
      if (written.length === 1) toast.success(t('export.done', { name: written[0].split('/').pop() ?? written[0] }))
      else toast.success(t('export.doneMany', { count: written.length, folder: folderName.trim() }))
      onClose()
    } catch (error) {
      await doc.invoke<boolean>('exportCancel').catch(() => false)
      failed(t, t('renderFailed'), error)
      setBusy(false)
      setStopping(false)
      setProgress(null)
    }
  }

  /**
   * Lottie and dotLottie: `file.export` answers the file, the host saves it beside the project;
   * what Lottie could not carry (the engine's warnings) stays in the dialog to read.
   */
  const exportLottie = async (path: string, params: ExportParams) => {
    if (!doc) return
    try {
      const answer = await run('file.export', params)
      if (answer === null) throw new Said(t('export.lottieFailed'))
      const parsed = JSON.parse(answer) as { data?: string; warnings?: unknown }
      if (typeof parsed.data !== 'string') throw new Said(t('export.lottieFailed'))
      const written = await host.exportFile(path, fromBase64(parsed.data))
      toast.success(t('export.done', { name: written.split('/').pop() ?? written }))
      const said = parsed.warnings
      const list = Array.isArray(said) ? said.map((warning) => (typeof warning === 'string' ? warning : JSON.stringify(warning))) : []
      setBusy(false)
      if (list.length) setWarnings(list)
      else onClose()
    } catch (error) {
      failed(t, t('renderFailed'), error)
      setBusy(false)
    }
  }

  /**
   * While rendering, the left button reads Stop export: it stops the render (the loop above ends
   * at the engine's next answer) and the dialog goes back to its settings, saying the export was
   * stopped; otherwise Cancel (and Escape) closes the dialog. Once Stop export is pressed the
   * button reads Cancel at once: pressed again before the engine has stopped, the dialog closes as
   * soon as it has. Escape while rendering stops and closes.
   */
  const cancel = (close = false) => {
    if (!busy) {
      onClose()
      return
    }
    if (close || cancelled.current) closeWhenStopped.current = true
    cancelled.current = true
    setStopping(true)
  }

  return (
    <Dialog
      title={t('export.title')}
      testId="motion-export-dialog"
      onClose={() => cancel(true)}
      actions={
        <>
          <Button onClick={() => cancel()} data-testid="motion-export-dialog-cancel">
            {busy && progress && !stopping ? t('export.stop') : t('dialog.cancel')}
          </Button>
          {warnings ? (
            <Button variant="primary" onClick={onClose} data-testid="motion-export-dialog-close">
              {t('export.close')}
            </Button>
          ) : (
            <Button variant="primary" disabled={!valid || busy || !doc} onClick={() => void render()} data-testid="motion-export-dialog-ok">
              {t('export.render')}
            </Button>
          )}
        </>
      }
    >
      <form
        className="motion-form"
        onSubmit={(event) => {
          event.preventDefault()
          void render()
        }}
      >
        {stopped && !busy ? (
          <p className="kui-muted motion-export-note" role="status" data-testid="motion-export-stopped">
            {t('export.stopped')}
          </p>
        ) : null}
        <Field label={t('export.format')}>
          <Select value={format} disabled={busy} onChange={(event) => setFormat(event.target.value as Format)} data-testid="motion-export-format">
            {FORMATS.map((each) => (
              <option key={each.id} value={each.id}>
                {t(`export.format.${each.id}`)}
              </option>
            ))}
          </Select>
        </Field>
        {LOTTIE.has(format) ? (
          <>
            <Checkbox label={t('export.lottie.expressions')} checked={expressions} onChange={setExpressions} disabled={busy} testId="motion-export-lottie-expressions" />
            <Checkbox label={t('export.lottie.textAsShapes')} checked={textAsShapes} onChange={setTextAsShapes} disabled={busy} testId="motion-export-lottie-text" />
            <p className="kui-muted motion-export-note">{t('export.lottie.note')}</p>
          </>
        ) : format === 'frame' ? (
          <p className="kui-muted motion-export-note">{t('export.frame.note', { time: info.time.toFixed(2) })}</p>
        ) : (
          <>
        {format === 'png' ? <Checkbox label={t('export.alpha')} checked={alpha} onChange={setAlpha} disabled={busy} testId="motion-export-alpha" /> : null}
        {sequence ? (
          <Field label={t('export.folder')} error={folderOk ? undefined : t('preset.badFolder')}>
            {({ id, invalid }) => <TextInput id={id} invalid={invalid} value={folderName} disabled={busy} onChange={(event) => setFolderName(event.target.value)} data-testid="motion-export-folder" />}
          </Field>
        ) : null}
        {sequence ? <p className="kui-muted motion-export-note">{t('export.sequence.note', { name: sequenceName(fileName(comp.name), FORMATS.find((each) => each.id === format)?.extension ?? 'png').replace('[#####]', '00000') })}</p> : null}
        {format === 'wav' ? <p className="kui-muted motion-export-note">{t('export.wav.note')}</p> : null}
        <Field label={t('export.range')}>
          <Select value={span} disabled={busy} onChange={(event) => setSpan(event.target.value as 'comp' | 'workArea')} data-testid="motion-export-range">
            <option value="comp">{t('export.range.comp', { seconds: seconds(comp.duration) })}</option>
            <option value="workArea">{t('export.range.workArea', { start: seconds(start), end: seconds(end) })}</option>
          </Select>
        </Field>
        {format !== 'wav' ? (
          <>
        <Field label={t('export.size')}>
          <Select value={size} disabled={busy} onChange={(event) => setSize(event.target.value as 'full' | 'half' | 'third' | 'quarter' | 'custom')} data-testid="motion-export-size">
            <option value="full">{t('export.size.full', { width: comp.width, height: comp.height })}</option>
            <option value="half">{t('export.size.half', { width: Math.round(comp.width / 2), height: Math.round(comp.height / 2) })}</option>
            <option value="third">{t('export.size.third', { width: Math.round(comp.width / 3), height: Math.round(comp.height / 3) })}</option>
            <option value="quarter">{t('export.size.quarter', { width: Math.round(comp.width / 4), height: Math.round(comp.height / 4) })}</option>
            <option value="custom">{t('dialog.custom')}</option>
          </Select>
        </Field>
        {size === 'custom' ? (
          <div className="motion-form-pair">
            <Field label={t('dialog.width')} error={w === null ? t('export.badSize') : undefined}>
              {({ id, invalid }) => (
                <span className="motion-form-input">
                  <TextInput id={id} invalid={invalid} value={width} disabled={busy} onChange={(event) => setWidth(event.target.value)} data-testid="motion-export-width" />
                  <span className="kui-muted">px</span>
                </span>
              )}
            </Field>
            <Field label={t('dialog.height')} error={h === null ? t('export.badSize') : undefined}>
              {({ id, invalid }) => (
                <span className="motion-form-input">
                  <TextInput id={id} invalid={invalid} value={height} disabled={busy} onChange={(event) => setHeight(event.target.value)} data-testid="motion-export-height" />
                  <span className="kui-muted">px</span>
                </span>
              )}
            </Field>
          </div>
        ) : null}
        <Field label={t('dialog.frameRate')}>
          <Select value={rate} disabled={busy} onChange={(event) => setRate(event.target.value as 'comp' | 'half')} data-testid="motion-export-rate">
            <option value="comp">{t('export.rate.comp', { fps: Math.round(comp.fps * 100) / 100 })}</option>
            <option value="half">{t('export.rate.half', { fps: Math.round((comp.fps / 2) * 100) / 100 })}</option>
          </Select>
        </Field>
          </>
        ) : null}
          </>
        )}
        {warnings ? (
          <div className="motion-export-warnings" role="status" data-testid="motion-export-warnings">
            <p>{counted(t, 'export.lottie.warnings', warnings.length)}</p>
            <ul>
              {warnings.map((warning, index) => (
                <li key={index}>{warning}</li>
              ))}
            </ul>
          </div>
        ) : null}
        {busy ? (
          <div className="motion-export-busy" role="status" data-testid="motion-export-busy">
            <div
              className="motion-export-bar"
              role="progressbar"
              aria-valuemin={0}
              aria-valuemax={progress?.total ?? 0}
              aria-valuenow={progress?.done ?? 0}
              data-testid="motion-export-progress"
              data-done={progress?.done ?? 0}
              data-total={progress?.total ?? 0}
            >
              <span style={{ width: `${progress && progress.total > 0 ? Math.min(100, (progress.done / progress.total) * 100) : 0}%` }} />
            </div>
            <span className="kui-muted">
              {progress && progress.total > 0 && progress.done >= progress.total
                ? t('export.finishing')
                : t('export.frames', { done: progress?.done ?? 0, total: progress?.total ?? 0 })}
            </span>
          </div>
        ) : null}
        <button type="submit" hidden />
      </form>
    </Dialog>
  )
}
