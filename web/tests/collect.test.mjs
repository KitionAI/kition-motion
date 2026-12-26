// Collect Files writes each copy through the host, which writes none over another file: the
// project's file, written last, points at the names the host answered.
// Runs on its own: `node --test web/tests/collect.test.mjs` (Node strips the types of the .ts).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { relativePath, writeCollected } from '../src/collect.ts'

/** An engine that collected `files` (each its own name as bytes); `collectedAt` answers what it was asked. */
const engine = (files) => ({
  invoke: async (name, ...params) => {
    if (name === 'collectFiles') return JSON.stringify({ files, missing: ['gone.mov'] })
    if (name === 'takeFile') return new TextEncoder().encode(params[0])
    if (name === 'collectedAt') return new TextEncoder().encode(`${new TextDecoder().decode(params[0])} with ${params[1]}`)
    throw new Error(name)
  },
})
/** A host that writes the paths `renames` has under another name. */
const host = (renames = {}) => {
  const written = {}
  const write = async (path, bytes) => {
    const to = renames[path] ?? path
    written[to] = new TextDecoder().decode(bytes)
    return to
  }
  return { written, write }
}
const files = ['Job/(Footage)/logo.svg', 'Job/(Footage)/shot/0001.png', 'Job/Motion.kmotion']

test('the project points at the names the host wrote', async () => {
  const { written, write } = host({
    'Shots/Job/(Footage)/logo.svg': 'Shots/Job/(Footage)/logo 2.svg',
    'Shots/Job/Motion.kmotion': 'Shots/Job/Motion 2.kmotion',
  })
  const answer = await writeCollected(engine(files), write, 'Shots', 'Job')
  assert.deepEqual(answer, { files, missing: ['gone.mov'] })
  assert.deepEqual(written, {
    'Shots/Job/(Footage)/logo 2.svg': 'Job/(Footage)/logo.svg',
    'Shots/Job/(Footage)/shot/0001.png': 'Job/(Footage)/shot/0001.png',
    'Shots/Job/Motion 2.kmotion': 'Job/Motion.kmotion with {"(Footage)/logo.svg":"(Footage)/logo 2.svg"}',
  })
})

test('written as asked, the project is the one the engine made, in the top folder too', async () => {
  const { written, write } = host()
  await writeCollected(engine(files), write, '', 'Job')
  assert.deepEqual(Object.entries(written), files.map((name) => [name, name]))
})

test('a path is named from a folder', () => {
  assert.equal(relativePath('Shots/Job', 'Shots/Job/(Footage)/a.png'), '(Footage)/a.png')
  assert.equal(relativePath('Shots/Job', 'Shots/b.mov'), '../b.mov')
})
