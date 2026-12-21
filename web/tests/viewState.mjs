// The person's view state (Kit UI protocol section 7n): the composition shown, the viewer's camera
// and the current time are kept by the host, never in the file; written a second after the view
// rests and at once when another composition shows; read back when the project opens again (the
// kept composition opened, the camera and the time put back); a kept composition that is gone
// leaves the first one.
// node tests/viewState.mjs [chromium|webkit]
import { start, secs, ticks } from './harness.mjs'

const h = await start(process.argv[2] ?? 'chromium')
const { page, kit } = h
const NAME = 'Sample.kmotion'
const kept = () => page.evaluate((name) => window.devHost.history.viewState(name)?.state ?? null, NAME)
const view = async () => (await kit.getByTestId('motion-workspace').getAttribute('data-view')).split(' ').map(Number)
const fileText = async () => Buffer.from(await page.evaluate((name) => Array.from(new Uint8Array(window.devHost.files.get(name).bytes)), NAME)).toString('utf8')
/** Opens `bytes` as the project again in the same host (its kept view states stay). */
const reopen = (bytes) => page.evaluate(async ([name, data]) => window.devHost.open(name, new Uint8Array(data).buffer), [NAME, bytes])
/** Zooms in one step, and waits until the view shows it: a press answers before its zoom is drawn. */
const zoomIn = async () => {
  await h.until(async () => (await view())[0] > 0)
  const [from] = await view()
  await page.keyboard.press('Period')
  await h.until(async () => (await view())[0] > from)
}

try {
  await h.open('&view-state=1')
  const first = (await h.details()).comp.id

  // 1. The view rests: written a second later, with the composition, the camera and the time.
  await h.focusEditor()
  await zoomIn()
  await zoomIn()
  await page.keyboard.press('End')
  const zoomed = await view()
  h.step('the view zooms in', zoomed[0] > 0)
  h.step('nothing is kept before the view rests', (await kept())?.camera?.zoom !== zoomed[0])
  await h.until(async () => (await kept())?.camera?.zoom === zoomed[0], 40)
  const rested = await kept()
  h.step('the kept view has the composition, the camera and the time', rested?.v === 1 && rested.page === `comp:${first}` && Math.abs(rested.camera.zoom - zoomed[0]) < 1e-9 && rested.time > 0, JSON.stringify(rested))

  // 2. Another composition shown: kept at once.
  await h.setUp([{ command: 'comp.new', params: { name: 'Second', width: 640, height: 360, frameRate: 30, duration: ticks(4) } }])
  const second = (await h.items()).find((item) => item.kind === 'comp' && item.name === 'Second')?.id
  await kit.getByTestId('motion-comp-switcher').selectOption(String(second))
  await h.until(async () => (await h.details()).comp.id === second, 40)
  h.step('a second composition opened', second !== undefined && second !== first && (await h.details()).comp.id === second)
  h.step('the composition shown is kept at once', await h.until(async () => (await kept())?.page === `comp:${second}`, 20), JSON.stringify(await kept()))
  await zoomIn()
  const secondView = await view()
  await h.until(async () => (await kept())?.camera?.zoom === secondView[0], 40)
  const keptSecond = await kept()

  // 3. The file holds none of it.
  await page.evaluate(() => window.devHost.connection().save())
  await h.until(async () => (await page.evaluate((name) => window.devHost.files.get(name).version, NAME)) > 1)
  const text = await fileText()
  h.step('the file holds no view state', !/"camera"|"view-state"|viewState/.test(text))

  // 4. Opened again: the kept composition, camera and time come back.
  const saved = await page.evaluate((name) => Array.from(new Uint8Array(window.devHost.files.get(name).bytes)), NAME)
  await reopen(saved)
  await kit.getByTestId('motion-timeline').waitFor()
  h.step('the kept composition opens', await h.until(async () => (await h.details())?.comp?.id === second, 60), String((await h.details())?.comp?.id))
  h.step('its camera comes back', await h.until(async () => Math.abs((await view())[0] - keptSecond.camera.zoom) < 1e-6 && Math.abs((await view())[1] - keptSecond.camera.x) < 1 && Math.abs((await view())[2] - keptSecond.camera.y) < 1, 60), `${await view()} vs ${JSON.stringify(keptSecond.camera)}`)
  h.step('and its time', await h.until(async () => Math.abs(secs((await h.details()).time) - keptSecond.time) < 0.05, 40), `${secs((await h.details()).time)} vs ${keptSecond.time}`)

  // 5. A kept composition that is gone leaves the first one, at its own (fitted) view.
  await page.evaluate((name) => window.devHost.history.views.set(name, { state: { v: 1, page: 'comp:987654', camera: { x: 1, y: 2, zoom: 7 } } }), NAME)
  const original = await page.evaluate(async () => Array.from(new Uint8Array(await (await fetch('/sample/Sample.kmotion')).arrayBuffer())))
  await reopen(original)
  await kit.getByTestId('motion-timeline').waitFor()
  await page.waitForTimeout(1000)
  h.step('a composition that is gone leaves the first one, fitted', (await h.details()).comp.id === first && (await view())[0] !== 7, `${(await h.details()).comp.id} ${await view()}`)
} catch (error) {
  h.crashed(error)
} finally {
  await h.finish()
}
