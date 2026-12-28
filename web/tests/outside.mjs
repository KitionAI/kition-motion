// A project changed outside Kition, opened with its stored KDM state (Kit UI protocol UI-R1,
// section 7), in a real browser through the development host with a stored KDM state:
// node tests/outside.mjs [chromium|webkit]
// The person's edit is saved (the host keeps the KDM state); another program renames a layer in the
// .kmotion; the editor reopens it with the stored snapshot: the rename shows, the rest is the
// project the person saved, every layer keeps its engine id, the KDM state keeps its document id,
// and every object of the stored KDM state keeps its object id (the KDM state the next save stores). Prints PASS or FAIL per step.
import { readFileSync } from 'node:fs'
import { parseSchema, KdmState } from '@kition/base/kdm'
import { kmotionContent, kmotionWithContent, start } from './harness.mjs'

const PATH = 'Sample.kmotion'
const SCHEMA = parseSchema(readFileSync(new URL('../../crates/kdm/kdm-model/model/schema.json', import.meta.url), 'utf8'))

const h = await start(process.argv[2] ?? 'chromium')
// The editor's autosave off: this test counts the host's saved versions (Save, Save a Copy).
await h.autosaveOff()
const { page, kit, step, until } = h

const version = () => page.evaluate((path) => window.devHost.files.get(path).version, PATH)
const fileBytes = async () => page.evaluate((path) => Array.from(new Uint8Array(window.devHost.files.get(path).bytes)), PATH)
/** The objects of the KDM state the host stores for the document (object id → object), or null. */
const storedObjects = async () => {
  const bytes = await page.evaluate((path) => {
    const stored = window.devHost.history.kdmState(path)
    return stored ? Array.from(new Uint8Array(stored.snapshot)) : null
  }, PATH)
  return bytes ? KdmState.load(SCHEMA, new Uint8Array(bytes)).stateJson().objects : null
}
const docId = () => page.evaluate(() => window.devHost.connection().kdmState.info())
async function save() {
  const before = await version()
  await kit.getByTestId('motion-save').click()
  return until(async () => (await version()) > before, 300)
}

try {
  await h.open('&kdm-state=1')
  // The person's edit, saved: the host keeps the KDM state with the file.
  await h.setUp([{ command: 'layer.newNull', params: {} }])
  await until(async () => (await h.layers()).length > 0)
  step('the save writes the file', await save())
  step('the host keeps the KDM state', await until(async () => (await storedObjects()) != null, 100))
  const before = await storedObjects()
  const id = await docId()
  step('the document has a KDM state id', typeof id === 'string' && id.length > 0, String(id))
  const layers = await h.layers()
  const renamed = layers[0]

  // Another program renames the top layer in the file's content; the editor reopens it with its
  // KDM state.
  const bytes = await fileBytes()
  const content = JSON.parse(kmotionContent(bytes) ?? '{}')
  const layer = Object.values(content.objects ?? {}).find((object) => object.$type === 'Layer' && object.id === renamed.id)
  step('the saved file holds the layer', layer != null, JSON.stringify(renamed))
  layer.name = 'Changed outside'
  const changed = Array.from(kmotionWithContent(bytes, JSON.stringify(content)))
  await page.evaluate((list) => window.devHost.reopenChanged(new Uint8Array(list).buffer), changed)
  await kit.getByTestId('motion-timeline').waitFor({ timeout: 60000 })
  const shows = await until(async () => (await h.layers()).some((layer) => layer.name === 'Changed outside'), 300)
  step('the outside change shows', shows, JSON.stringify((await h.layers()).map((layer) => layer.name)))
  const after = await h.layers()
  step(
    'every layer keeps its engine id, and only the renamed one changed',
    JSON.stringify(after.map((layer) => [layer.id, layer.id === renamed.id ? renamed.name : layer.name])) === JSON.stringify(layers.map((layer) => [layer.id, layer.name])),
    JSON.stringify({ before: layers.map((layer) => [layer.id, layer.name]), after: after.map((layer) => [layer.id, layer.name]) }),
  )
  step('the document keeps its KDM state id', (await docId()) === id, `${await docId()} vs ${id}`)

  // The KDM state the next save (after another edit: an unchanged document has nothing to save)
  // stores holds every object it held, under the same object ids.
  await h.setUp([{ command: 'layer.newNull', params: {} }])
  await until(async () => (await h.layers()).length === layers.length + 1)
  step('the next save writes the file', await save())
  const kept = await until(async () => {
    const now = await storedObjects()
    return now != null && Object.values(now).some((object) => object.name === 'Changed outside')
  }, 100)
  step('the host keeps the KDM state with the outside change', kept)
  const now = (await storedObjects()) ?? {}
  const lost = Object.keys(before).filter((object) => !(object in now))
  step('every object keeps its object id', lost.length === 0, `lost ${lost.length} of ${Object.keys(before).length}; now ${Object.keys(now).length}`)
  const object = Object.keys(before).find((key) => before[key].$type === 'Layer' && before[key].name === renamed.name && before[key].id === renamed.id)
  step('the renamed layer is the same object', object != null && now[object]?.name === 'Changed outside', String(object))
} catch (error) {
  h.crashed(error)
} finally {
  await h.finish()
}
