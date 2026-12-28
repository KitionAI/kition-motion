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
 */
export async function writeCollected(doc: Pick<KitEngine, 'invoke'>, write: (path: string, bytes: Uint8Array) => Promise<string>, folder: string, inside: string) {
  const answer = JSON.parse(await doc.invoke<string>('collectFiles', inside)) as { files: string[]; missing: string[] }
  const at = (name: string) => [folder, name].filter(Boolean).join('/')
  const project = answer.files.at(-1)
  const moved: Record<string, string> = {}
  for (const name of answer.files) {
    let bytes = await doc.invoke<Uint8Array | undefined>('takeFile', name)
    if (!bytes) throw new Error(name)
    if (name === project && Object.keys(moved).length) bytes = await doc.invoke<Uint8Array>('collectedAt', bytes, JSON.stringify(moved))
    const asked = relativePath(at(inside), at(name))
    const written = relativePath(at(inside), await write(at(name), bytes))
    if (written !== asked) moved[asked] = written
  }
  return answer
}
