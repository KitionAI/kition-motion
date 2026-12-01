import type { ExportedFile, KitEngine } from '@kition/sdk/editor'

/**
 * An export job in the engine (`bindings/wasm/src/movie.rs`): `exportStart` with `file.export`'s
 * parameters (or a Render Queue job, `{queueItem, path}`) answers `{job}`; `exportStep(job, ms)`
 * works on it for that long and answers how far it is, and once finished the files it left in
 * memory (`result.files`, taken with `takeFile`) or why it failed; `exportCancel(job)` stops it.
 * `file.export` runs the same job to its end in one call (headless and for agents).
 */
export type ExportReport = {
  finished: boolean
  progress: number
  phrase?: string
  done: number
  total: number
  result?: { files: string[]; mime?: string; warnings?: unknown[] } & Record<string, unknown>
  error?: string
}

/** How long the engine works per `exportStep` before it answers (and can hear Stop). */
export const STEP_MS = 120

/** `file.export`'s parameters, as the dialog and the Render Queue send them. */
export type ExportParams = { format: string } & Record<string, unknown>

/** The PNG and JPEG formats, which `timeSpan` turns into a sequence (a numbered file per frame). */
export const PICTURES: ReadonlySet<string> = new Set(['png', 'jpg'])

/** An image sequence's file names: the name, an underscore and the frame number (`[#####]`, five digits). */
export const sequenceName = (name: string, extension: string) => `${name}_[#####].${extension}`

/** Starts a job; answers its id. */
export async function startJob(doc: KitEngine, settings: Record<string, unknown>): Promise<number> {
  const answer = JSON.parse(await doc.invoke<string>('exportStart', JSON.stringify(settings))) as { job: number }
  return answer.job
}

/** One step of job `job`. */
export async function stepJob(doc: KitEngine, job: number, milliseconds = STEP_MS): Promise<ExportReport> {
  return JSON.parse(await doc.invoke<string>('exportStep', job, milliseconds)) as ExportReport
}

/** Stops job `job`; whether it was running. */
export const cancelJob = (doc: KitEngine, job: number) => doc.invoke<boolean>('exportCancel', job).catch(() => false)

/** A finished job's files, taken out of the engine's memory, each named `prefix` + its name. */
export async function takeFiles(doc: KitEngine, report: ExportReport, prefix = ''): Promise<ExportedFile[]> {
  const files: ExportedFile[] = []
  for (const name of report.result?.files ?? []) {
    const bytes = await doc.invoke<Uint8Array | undefined>('takeFile', name)
    if (!bytes) throw new Error(`the engine kept no ${name}`)
    files.push({ name: prefix + name, bytes, ...(report.result?.mime ? { mime: report.result.mime } : {}) })
  }
  return files
}
