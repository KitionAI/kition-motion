import type { KitEngine } from '@kition/base/editor'

/** `to` named from `folder` (both workspace paths): `footage/a.png`, `../b.mov`. */
export function relativePath(folder: string, to: string) {
  const parts = (path: string) => path.replace(/\\/g, '/').split('/').filter(Boolean)
  const from = parts(folder)
  const target = parts(to)
  let shared = 0
  while (shared < from.length && shared < target.length - 1 && from[shared] === target[shared]) shared += 1
  return [...from.slice(shared).map(() => '..'), ...target.slice(shared)].join('/')
}

/**
 * Collect Files: the engine's `collectFiles` makes the copies in memory, the project's file last,
 * and `write` (the host's `exportFile`) writes each below `folder` (the project's own), in `inside`.
 * A host writes none over another file and answers the path it wrote: the project's file is written
 * with those (`collectedAt`). Answers the files' names and those that could not be read.
 *
 * A host has no way to take a file back. Where a step fails or is refused after the first file, the
 * error is a [`LeftBehind`]: it names what was written.
 */
export async function writeCollected(doc: Pick<KitEngine, 'invoke'>, write: (path: string, bytes: Uint8Array) => Promise<string>, folder: string, inside: string) {
  const answer = JSON.parse(await doc.invoke<string>('collectFiles', inside)) as { files: string[]; missing: string[] }
  const at = (name: string) => [folder, name].filter(Boolean).join('/')
  const project = answer.files.at(-1)
  const moved: Record<string, string> = {}
  const left: string[] = []
  try {
    for (const name of answer.files) {
      let bytes = await doc.invoke<Uint8Array | undefined>('takeFile', name)
      if (!bytes) throw new Error(name)
      if (name === project && Object.keys(moved).length) bytes = await doc.invoke<Uint8Array>('collectedAt', bytes, JSON.stringify(moved))
      const path = await write(at(name), bytes)
      left.push(relativePath(folder, path))
      const asked = relativePath(at(inside), at(name))
      const written = relativePath(at(inside), path)
      if (written !== asked) moved[asked] = written
    }
  } catch (error) {
    throw left.length ? new LeftBehind(error, left) : error
  }
  return answer
}

/** Collecting stopped part-way: `files`, by their paths from the project's folder, had been written by then. */
export class LeftBehind extends Error {
  readonly files: string[]
  constructor(cause: unknown, files: string[]) {
    super(`${cause instanceof Error ? cause.message : String(cause)} (written before that: ${files.join(', ')})`, { cause })
    this.files = files
  }
}

/** The files a toast names, and how many more there are. */
export function named(files: string[], most = 5) {
  return { names: files.slice(0, most).join(', '), more: Math.max(files.length - most, 0) }
}
