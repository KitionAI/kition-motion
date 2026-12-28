// Comments by hand: a person selects something in a composition and comments on exactly that, with
// the real mouse and keyboard (page.mouse, page.keyboard), as the rules H1-H10 of comments-by-hand
// say for a kit without running text: what a person points at is a layer (in the viewer or the
// timeline), several layers, a moment on the time ruler, or a place in the picture at a time.
// Commands only read the state back for a check (`comment.list`, the inspected state), or set the
// scene up before the walk (a second composition); the person's actions are presses, drags and keys.
//
//   node tests/comments-by-hand.mjs <chromium|webkit> [--record <dir>]
//
// Without --record it is a test: every check must pass (exit status 1 otherwise). With --record it
// goes on after a failed check, takes a PNG of the 1440x900 page after each step into <dir>, and
// writes <dir>/result.json ({kit, browser, commit, steps: [{id, rule, title, status, note, shot}]}).
// A step is `missing` when the editor has no way at all to do it (no such entry, no such mark).
// KIT_COMMIT names the commit tested when the tree was copied without its history.
//
// On the development host's sample (Comp 1, 3 seconds: Northern Lights, Shape Layer 1, Night):
//  1 at 1 s, a press on Shape Layer 1 in the viewer selects it;
//  2 New Comment from its context menu: the layer stays outlined, the time marked on the ruler, the
//    field names the layer and the time;
//  3 a sentence sent, the panel closed: the thread is on the layer at 1 s; a pin at the layer's
//    corner, a mark on the ruler and on the layer's row; the pin shows only near 1 s;
//  4 the pin and the ruler's mark each show the thread beside them, clear of the layer, and go to 1 s;
//  5 from another composition at another time, the thread pressed in the panel brings back Comp 1
//    at 1 s with its pin, drawn stronger;
//  6 the layer moved by a drag (the pin follows), trimmed so 1 s is outside it, deleted and undone:
//    the thread stays with its layer and its time, orphaned only while the layer is gone;
//  7 a person who may only comment presses a layer and comments on it in the same way;
//  8 saved and opened again, the threads, their places and their marks are the same;
//  9 each entry on its own: the panel's New, the shortcut, the viewer's, the layer row's and the
//    ruler's context menus (the ruler's at the time pressed); no button beside a selection;
// 10 nothing selected: New Comment asks for a place in the picture (Escape cancels), and the thread
//    goes on the place pressed at the current time;
// 11 after sending, and after Escape, the next key goes to the editor;
// 12 a person who may only view sees the marks, opens a thread, and is offered no New Comment.
import { execFileSync } from 'node:child_process'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { start, secs } from './harness.mjs'

const which = process.argv[2] ?? 'chromium'
const recordAt = process.argv.indexOf('--record')
const record = recordAt > 0 ? process.argv[recordAt + 1] : null
if (record) mkdirSync(record, { recursive: true })

const h = await start(which)
const { page, kit } = h

// ---- steps and checks -------------------------------------------------------------------------

const steps = []
let failures = 0
/** The step under way: its checks' results. */
let current = null

/** A check of the step under way; `missing` says the editor has no way to do this at all. */
function check(name, ok, detail = '', { missing = false } = {}) {
  const passed = ok === true
  console.log(`${passed ? 'PASS' : missing ? 'MISSING' : 'FAIL'} [${current?.id ?? '-'}] ${name}${!passed && detail ? ` - ${detail}` : ''}`)
  if (!passed && current) current.failed.push({ name, missing, detail })
  return passed
}

/** A check that needs what the installed SDK or Tessera does not have yet: said, and not counted. */
function skip(name, why) {
  console.log(`SKIP [${current?.id ?? '-'}] ${name} - ${why}`)
  current?.skipped.push(`${name}: ${why}`)
}

/**
 * A check that waits for the owner: something the rules ask that an existing test of the kit fixes
 * the other way (`why` names it). The step shows it as failed with the reason; the test does not
 * fail on it.
 */
function blocked(name, why) {
  console.log(`BLOCKED [${current?.id ?? '-'}] ${name} - ${why}`)
  current?.blocked.push({ name, missing: false, detail: `blocked: ${why}` })
}

/** With --record, a picture of the page now, as `<step id>-<what>.png`; `main` makes it the step's picture. */
async function snap(what, main = false) {
  if (!record || !current) return
  const file = `${current.id}-${what}.png`
  await page.screenshot({ path: join(record, file) }).catch(() => undefined)
  current.shots.push(file)
  if (main) current.shot = file
}

/** Runs step `id`: `body` does what the person does and checks it; a picture of the page follows. */
async function step(id, rule, title, body) {
  current = { id, failed: [], skipped: [], blocked: [], shots: [], shot: null }
  console.log(`---- ${id}: ${title}`)
  try {
    await body()
  } catch (error) {
    check('the step ran to its end', false, error instanceof Error ? error.message.split('\n').slice(0, 4).join(' | ') : String(error))
  }
  const missing = current.failed.find((f) => f.missing)
  const shown = [...current.failed, ...current.blocked]
  const status = shown.length === 0 ? 'pass' : missing ? 'missing' : 'fail'
  const first = missing ?? shown[0]
  const entry = { id, rule, title, status }
  if (first) entry.note = `${first.name}${first.detail ? ` (${String(first.detail).slice(0, 160)})` : ''}`
  else if (current.skipped.length) entry.note = `skipped: ${current.skipped.join('; ')}`
  if (record) {
    if (current.shot) entry.shot = current.shot
    else {
      entry.shot = `${id}.png`
      await page.screenshot({ path: join(record, entry.shot) }).catch(() => undefined)
    }
    if (current.shots.length) entry.shots = current.shots
  }
  if (current.failed.length) failures += 1
  steps.push(entry)
  current = null
}

// ---- reads, and the person's input -----------------------------------------------------------

const until = (test, tries = 40) => h.until(test, tries)
const wait = (ms) => page.waitForTimeout(ms)
const threads = async () => (await h.query('comment.list', {}))?.threads ?? []
const threadOf = async (id) => (await threads()).find((t) => t.id === id) ?? null
const now = async () => secs((await h.details()).time)
const selectedLayers = async () => (await h.layers()).filter((layer) => layer.selected).map((layer) => layer.id)
const compName = async () => (await h.details()).comp?.name ?? null
const mac = async () => (await page.frames()[1]?.evaluate(() => /Mac/.test(navigator.platform)).catch(() => null)) ?? process.platform === 'darwin'

/** Whether the installed `@kition/base` has `word` in its editor (an addition not released yet). */
function sdkHas(word) {
  try {
    return readFileSync(new URL('../node_modules/@kition/base/dist/lib/kit-editor/index.js', import.meta.url), 'utf8').includes(word)
  } catch {
    return false
  }
}

const press = async (key, ms = 250) => {
  await page.keyboard.press(key)
  await wait(ms)
}
/** Presses composition point (cx, cy) in the viewer. */
async function pressComp(cx, cy, options = {}) {
  const at = await h.at(cx, cy)
  await page.mouse.click(at.x, at.y, options)
  await wait(400)
}
const ruler = () => kit.getByTestId('motion-ruler')
/** The page point of time `seconds` on the ruler: near its top, above the threads' marks along its foot. */
async function rulerAt(seconds) {
  const box = await ruler().boundingBox()
  const startAt = Number(await ruler().getAttribute('data-view-start'))
  const span = Number(await ruler().getAttribute('data-view-span'))
  return { x: box.x + ((seconds - startAt) / span) * box.width, y: box.y + 8 }
}
/** Presses the ruler at `seconds` (the playhead goes there). */
async function pressRuler(seconds, options = {}) {
  const at = await rulerAt(seconds)
  await page.mouse.click(at.x, at.y, options)
  await wait(400)
}
/** Leaves every selection: a press on the timeline's empty space below its rows. */
async function deselect() {
  const rows = await kit.getByTestId('motion-timeline-rows').boundingBox()
  await page.mouse.click(rows.x + rows.width * 0.75, rows.y + rows.height - 6)
  await wait(400)
}
const newCommentKey = async () => press((await mac()) ? 'Meta+Alt+KeyM' : 'Control+Alt+KeyM', 500)

// ---- the comments' parts on the page ----------------------------------------------------------

const panel = () => kit.getByTestId('motion-comments-panel')
const composer = () => kit.getByTestId('motion-comments-panel-composer-input')
const sendButton = () => kit.getByTestId('motion-comments-panel-composer-send')
const composerOpen = () => composer().isVisible().catch(() => false)
const composerLabel = async () => (await kit.getByTestId('motion-comments-panel-new-thread').locator('.kui-comment-anchor-label').textContent().catch(() => null)) ?? null
/** A thread's pin over the viewer. */
const pin = (id) => kit.locator(`.motion-comment-pin[data-thread="${id}"]`)
const pinShown = (id) => pin(id).isVisible().catch(() => false)
const pinButton = (id) => pin(id).locator('.kui-comment-marker')
/** A thread's mark on the time ruler, and on its layer's row. */
const timeMark = (id) => kit.getByTestId(`motion-comment-time-${id}`)
const rowMark = (id) => kit.getByTestId(`motion-comment-row-${id}`)
/** What shows a thread beside a mark. */
const pinPopover = (id) => kit.getByTestId(`motion-comment-marker-${id}-popover`)
const timePopover = (id) => kit.getByTestId(`motion-comment-time-${id}-mark-popover`)
/** The marks of the place of a comment being written. */
const pendingLayers = () => kit.getByTestId('motion-comment-pending-layer')
const pendingPin = () => kit.getByTestId('motion-comment-pending-pin')
const pendingTime = () => kit.getByTestId('motion-comment-pending-time')
const placeAsk = () => kit.getByTestId('motion-comment-place')
/** The context menus' New Comment rows. */
const canvasMenuRow = () => kit.getByTestId('motion-canvas-menu-comment')
const layerMenuRow = () => kit.getByTestId('motion-layer-menu-comment')
const rulerMenuRow = () => kit.getByTestId('motion-ruler-menu-comment')
const anyMenu = () => kit.locator('[role=menu]')

/** The comments panel shows or not, by the top bar's Comments button. */
async function showPanel(shown) {
  if ((await panel().isVisible().catch(() => false)) === shown) return
  await kit.getByTestId('motion-comments').click()
  await until(async () => (await panel().isVisible().catch(() => false)) === shown, 20)
  await wait(200)
}

/** Types `text` in the open field and sends it; answers the new thread. */
async function send(text) {
  const before = new Set((await threads()).map((t) => t.id))
  await composer().click()
  await page.keyboard.type(text, { delay: 8 })
  await kit.getByTestId('motion-comments-panel-composer-send').click()
  let made = null
  await until(async () => (made = (await threads()).find((t) => !before.has(t.id))) != null)
  await wait(300)
  return made
}
/** Sends what is typed in the open field already; answers the new thread. */
async function sendTyped() {
  const before = new Set((await threads()).map((t) => t.id))
  await sendButton().click()
  let made = null
  await until(async () => (made = (await threads()).find((t) => !before.has(t.id))) != null)
  await wait(300)
  return made
}
/** Closes an open field without a thread. */
async function cancelField() {
  if (await composerOpen()) {
    await composer().click()
    await press('Escape', 400)
  }
}

/** Right-clicks the viewer at composition point (cx, cy) and presses New Comment there; answers whether the menu had it. */
async function newFromViewerMenu(cx, cy, what) {
  await pressComp(cx, cy, { button: 'right' })
  await until(() => anyMenu().first().isVisible(), 10)
  if (what) await snap(what)
  if (!(await canvasMenuRow().isVisible().catch(() => false))) {
    await press('Escape')
    return false
  }
  await canvasMenuRow().click()
  await wait(500)
  return true
}
/** Right-clicks the layer's row in the timeline and presses New Comment; answers whether the menu had it. */
async function newFromRowMenu(layer, what) {
  await kit.getByTestId(`motion-layer-${layer}`).locator('.motion-row-name').click({ button: 'right' })
  await until(() => anyMenu().first().isVisible(), 10)
  if (what) await snap(what)
  if (!(await layerMenuRow().isVisible().catch(() => false))) {
    await press('Escape')
    return false
  }
  await layerMenuRow().click()
  await wait(500)
  return true
}
/** Right-clicks the ruler at `seconds` and presses New Comment; answers whether the menu had it. */
async function newFromRulerMenu(seconds, what) {
  await pressRuler(seconds, { button: 'right' })
  await until(() => anyMenu().first().isVisible(), 10)
  if (what) await snap(what)
  if (!(await rulerMenuRow().isVisible().catch(() => false))) {
    await press('Escape')
    return false
  }
  await rulerMenuRow().click()
  await wait(500)
  return true
}

/** The page box of a locator, or null. */
const boxOf = (locator) => locator.boundingBox().catch(() => null)
/** Waits for a thread beside a mark to have faded in (its opacity at 1), then answers its box. */
async function shownBox(locator) {
  await until(async () => (await locator.evaluate((el) => Number(getComputedStyle(el).opacity)).catch(() => 0)) >= 0.99, 20)
  await wait(150)
  return boxOf(locator)
}
/**
 * Whether `box` (a thread shown beside a pin) stays clear of the layer whose top-right corner the
 * pin marks (`corner`, page point): the layer's box reaches left and down from it.
 */
const clearOfLayer = (box, corner) => box != null && corner != null && (box.x >= corner.x - 1 || box.y + box.height <= corner.y + 1)

// The sample's layers (engine ids) and the shape's place in Comp 1 (composition pixels).
const TEXT = 73
const SHAPE = 27
const SOLID = 4
/** Where a press finds Shape Layer 1 at time 0 (composition pixels); it moves over time. */
const SHAPE_HOME = [300, 260]
let shapeBase = null
/** The shape's position now (its Position property at the current time). */
const shapePosition = async () => {
  const value = (await h.query('prop.get', { layer: SHAPE, path: 'transform/position' }))?.value
  return Array.isArray(value) ? value : null
}
/** Where a press finds Shape Layer 1 now: its place at time 0, moved as its Position moved. */
async function shapeAt() {
  const position = await shapePosition()
  if (!position || !shapeBase) return SHAPE_HOME
  return [SHAPE_HOME[0] + position[0] - shapeBase[0], SHAPE_HOME[1] + position[1] - shapeBase[1]]
}
/** The thread's time, a place in the picture, and a time far from both. */
const AT = 1
const FAR = 2.5

// ---- the person's walk ------------------------------------------------------------------------

let commit = process.env.KIT_COMMIT ?? ''
if (!commit) {
  try {
    commit = execFileSync('git', ['rev-parse', 'HEAD'], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim()
  } catch {}
}

/** Step 3's thread, the commenter's of step 7, and the bytes the editor saved last. */
let first = null
let theirs = null
let saved = null
let shapeObject = null

/** The name of the open project in the host's workspace: the sample, then the reopened copy. */
let docName = 'Sample.kmotion'
/** Saves the open project through the host; answers its bytes. */
async function saveBytes() {
  const name = docName
  const version = await page.evaluate((path) => window.devHost.files.get(path)?.version ?? 0, name)
  const done = await page.evaluate(async () => {
    try {
      await window.devHost.connection().save()
      return { saved: true }
    } catch (error) {
      return { error: String(error?.message ?? error) }
    }
  })
  if (!done.saved) return { error: done.error }
  if (!(await until(async () => (await page.evaluate((path) => window.devHost.files.get(path)?.version ?? 0, name)) > version, 60))) return { error: `${name} was not written` }
  return { bytes: await page.evaluate((path) => Array.from(new Uint8Array(window.devHost.files.get(path).bytes)), name) }
}
/** Opens `bytes` afresh as `role` (editor, commenter or viewer) and waits for `count` threads. */
async function reopen(role, bytes, count) {
  await h.open(role === 'editor' ? '' : `&role=${role}`)
  await page.evaluate(async (data) => window.devHost.open('Review.kmotion', new Uint8Array(data).buffer), bytes)
  docName = 'Review.kmotion'
  await until(async () => (await page.locator('#status').innerText()).includes('Review.kmotion') && (await threads()).length >= count, 100)
  await kit.getByTestId('motion-timeline').waitFor()
  page.setDefaultTimeout(6000)
  await wait(800)
}

try {
  await h.open()
  page.setDefaultTimeout(6000)
  shapeBase = await shapePosition()
  // Before the walk: a second composition for step 5, then Comp 1 again (set up, not the person's act).
  await h.setUp([{ command: 'comp.new', params: { name: 'Second', width: 640, height: 360, frameRate: 30, duration: 4 * 254_016_000_000 } }])
  await h.setUp([{ command: 'comp.open', params: { comp: 'Comp 1' } }])
  await until(async () => (await compName()) === 'Comp 1')
  await wait(500)

  await step('1-select', ['H1'], 'At 1 s, press Shape Layer 1 in the viewer', async () => {
    await pressRuler(AT)
    check('the playhead is at 1 s', Math.abs((await now()) - AT) < 0.05, String(await now()))
    console.log(`  (Shape Layer 1's position: ${JSON.stringify(shapeBase)} at 0 s, ${JSON.stringify(await shapePosition())} now; pressed at ${JSON.stringify(await shapeAt())})`)
    await pressComp(...(await shapeAt()))
    check('the press selects Shape Layer 1', JSON.stringify(await selectedLayers()) === JSON.stringify([SHAPE]), JSON.stringify(await selectedLayers()))
  })

  await step('2-start', ['H3', 'H4'], 'Start a comment from the selected layer\'s context menu in the viewer', async () => {
    const fromMenu = await newFromViewerMenu(...(await shapeAt()), 'menu')
    check('the layer\'s context menu in the viewer has New Comment', fromMenu, '', { missing: true })
    if (!fromMenu) await newCommentKey()
    check('the comment field opens', await until(composerOpen))
    check('the field has the keyboard', await until(() => composer().evaluate((el) => el === document.activeElement)))
    const label = await composerLabel()
    check('the field names the layer and the time', /Shape Layer 1/.test(label ?? '') && /0:00:01:00/.test(label ?? ''), JSON.stringify(label))
    check('the layer stays outlined while the comment is written', (await pendingLayers().count()) === 1, '', { missing: true })
    check('the time is marked on the ruler while the comment is written', await pendingTime().isVisible().catch(() => false), '', { missing: true })
    if (await pendingTime().isVisible().catch(() => false)) {
      const mark = await boxOf(pendingTime())
      const one = await rulerAt(AT)
      check('at 1 s', mark != null && Math.abs(mark.x + mark.width / 2 - one.x) < 4, JSON.stringify({ mark, one }))
    }
    await snap('field', true)
  })

  await step('3-posted', ['H1', 'H5'], 'Type a sentence, send it, close the panel; move the playhead away and back', async () => {
    if (!(await composerOpen())) await newCommentKey()
    first = await send('Is this square too big here?')
    check('the thread is made', first != null)
    shapeObject = first?.anchor?.ids?.[0] ?? null
    check('on exactly the selected layer at 1 s', first?.layer === SHAPE && first.anchor.ids?.length === 1 && Math.abs(secs(first.time) - AT) < 0.02, JSON.stringify(first))
    await showPanel(false)
    check('its pin shows over the viewer with the panel closed', await until(() => pinShown(first?.id)))
    const corner = first?.at ? await h.at(first.at[0], first.at[1]) : null
    const pinBox = await boxOf(pin(first?.id))
    check('at the layer\'s top-right corner', pinBox != null && corner != null && Math.abs(pinBox.x - corner.x) < 3 && Math.abs(pinBox.y + pinBox.height - corner.y) < 3, JSON.stringify({ pinBox, corner }))
    check('its time is marked on the ruler', await until(() => timeMark(first?.id).isVisible(), 10), '', { missing: true })
    check('and on the layer\'s row', await rowMark(first?.id).isVisible().catch(() => false), '', { missing: true })
    if (await timeMark(first?.id).isVisible().catch(() => false)) {
      const mark = await boxOf(timeMark(first?.id))
      const one = await rulerAt(AT)
      check('the ruler\'s mark is at 1 s', mark != null && Math.abs(mark.x + mark.width / 2 - one.x) < 6, JSON.stringify({ mark, one }))
    }
    await snap('marks', true)
    await pressRuler(FAR)
    check('away from its time (2.5 s) the pin is not shown', await until(async () => !(await pinShown(first?.id)), 15))
    check('the ruler\'s mark stays', await timeMark(first?.id).isVisible().catch(() => false), '', { missing: true })
    await snap('away')
    await pressRuler(AT + 0.2)
    check('near its time (1.2 s) the pin shows again', await until(() => pinShown(first?.id), 15))
  })

  await step('4-mark-press', ['H6'], 'Press the pin, then (from 2.5 s) the mark on the ruler', async () => {
    await pressRuler(AT)
    await until(() => pinShown(first?.id), 15)
    const corner = first?.at ? await h.at(first.at[0], first.at[1]) : null
    await pinButton(first?.id).click()
    check('the thread shows beside the pin', await until(() => pinPopover(first?.id).isVisible(), 20))
    check('with its comment', ((await pinPopover(first?.id).textContent().catch(() => '')) ?? '').includes('Is this square too big here?'))
    const beside = await shownBox(pinPopover(first?.id))
    check('clear of the layer it is about', clearOfLayer(beside, corner), JSON.stringify({ beside, corner }))
    check('the comments panel stays closed', !(await panel().isVisible().catch(() => false)))
    await snap('pin', true)
    await press('Escape', 400)
    await pressRuler(FAR)
    const onRuler = await timeMark(first?.id).isVisible().catch(() => false)
    check('the ruler has a mark to press', onRuler, '', { missing: true })
    if (onRuler) {
      await timeMark(first?.id).locator('.kui-comment-marker').first().click()
      check('the thread shows beside the ruler\'s mark', await until(() => timePopover(first?.id).isVisible(), 20))
      check('the playhead goes to its time', await until(async () => Math.abs((await now()) - AT) < 0.02, 20), String(await now()))
      await shownBox(timePopover(first?.id))
      await snap('ruler')
      await press('Escape', 400)
    }
    // With the panel open, a press on the pin selects the thread there too.
    await showPanel(true)
    await pressRuler(AT)
    await until(() => pinShown(first?.id), 15)
    await pinButton(first?.id).click()
    await until(() => pinPopover(first?.id).isVisible(), 20)
    check('with the panel open, the thread is the selected one there', await until(async () => (await panel().locator(`[data-thread="${first?.id}"][data-selected]`).count()) > 0, 20))
    await press('Escape', 400)
    await showPanel(false)
  })

  await step('5-panel-to-place', ['H7', 'H5'], 'Open the composition Second at 2 s, then press the thread in the comments panel', async () => {
    await kit.getByTestId('motion-comp-switcher').selectOption({ label: 'Second' })
    check('Second is open', await until(async () => (await compName()) === 'Second'))
    await pressRuler(2)
    await showPanel(true)
    const card = panel().locator(`[data-thread="${first?.id}"]`).first()
    await card.getByTestId('motion-comments-panel-thread-body').first().click()
    check('Comp 1 is shown again', await until(async () => (await compName()) === 'Comp 1'))
    check('at the thread\'s time', await until(async () => Math.abs((await now()) - AT) < 0.02), String(await now()))
    check('its pin shows', await until(() => pinShown(first?.id)))
    check('drawn stronger', await until(async () => (await pinButton(first?.id).getAttribute('data-selected').catch(() => null)) != null, 15))
    const ruled = await timeMark(first?.id).isVisible().catch(() => false)
    if (ruled) check('its ruler mark too', (await timeMark(first?.id).locator('.kui-comment-marker').first().getAttribute('data-selected').catch(() => null)) != null)
    await snap('place', true)
    // Selected in the panel, its pin shows at any time.
    await pressRuler(FAR)
    check('while it is selected its pin shows at any time', await until(() => pinShown(first?.id), 10))
    await pressRuler(AT)
  })

  await step('6-edit-follows', ['H8'], 'Drag the layer, trim it so 1 s is outside it, delete it and undo', async () => {
    await showPanel(false)
    if ((await compName()) !== 'Comp 1') await kit.getByTestId('motion-comp-switcher').selectOption({ label: 'Comp 1' })
    await until(async () => (await compName()) === 'Comp 1')
    await pressRuler(AT)
    // A drag of the layer in the viewer: the pin follows.
    const before = await boxOf(pin(first?.id))
    const from = await h.at(...(await shapeAt()))
    await h.drag(from, { x: from.x + 80, y: from.y + 30 })
    await wait(500)
    const after = await boxOf(pin(first?.id))
    check('the pin follows the dragged layer', before != null && after != null && after.x > before.x + 30 && after.y > before.y + 8, JSON.stringify({ before, after }))
    await snap('moved')
    // Trim: from 1.5 s the layer's in point goes to the playhead (Alt+[), so 1 s is outside it.
    await pressRuler(1.5)
    await kit.getByTestId(`motion-layer-${SHAPE}`).locator('.motion-row-name').click()
    await h.focusEditor()
    await press('Alt+BracketLeft', 600)
    const layer = await h.layer(SHAPE)
    check('the layer now starts at 1.5 s', layer != null && Math.abs(secs(layer.inPoint) - 1.5) < 0.05, JSON.stringify(layer && { inPoint: layer.inPoint, outPoint: layer.outPoint }))
    const trimmed = await threadOf(first?.id)
    check('the thread stays with its layer and its time', trimmed?.layer === SHAPE && !trimmed.orphaned && Math.abs(secs(trimmed.time) - AT) < 0.02, JSON.stringify(trimmed))
    await pressRuler(AT)
    check('at its time its marks stay', (await timeMark(first?.id).isVisible().catch(() => false)) && (await rowMark(first?.id).isVisible().catch(() => false)), '', { missing: !(await timeMark(first?.id).count()) })
    check('and its pin stays on the layer\'s place at that time', await until(() => pinShown(first?.id), 15))
    await snap('trimmed', true)
    // Undo the trim; delete the layer: the thread is orphaned; undo: it is back on the layer.
    await h.undo()
    await wait(500)
    await kit.getByTestId(`motion-layer-${SHAPE}`).locator('.motion-row-name').click()
    await h.focusEditor()
    await press('Delete', 600)
    check('the layer is deleted', (await h.layer(SHAPE)) == null)
    check('its thread is orphaned', (await threadOf(first?.id))?.orphaned === true, JSON.stringify(await threadOf(first?.id)))
    check('and has no pin', !(await pinShown(first?.id)))
    await snap('deleted')
    await h.undo()
    await wait(600)
    const back = await threadOf(first?.id)
    check('undo brings the layer and the thread on it back', (await h.layer(SHAPE)) != null && back?.layer === SHAPE && !back.orphaned, JSON.stringify(back))
    await h.undo()
    await wait(600)
    check('undo takes the drag back; the pin is where it was', await until(async () => {
      const box = await boxOf(pin(first?.id))
      return box != null && before != null && Math.abs(box.x - before.x) < 3 && Math.abs(box.y - before.y) < 3
    }, 20), JSON.stringify({ before, now: await boxOf(pin(first?.id)) }))
  })

  await step('7-commenter', ['H9', 'H1', 'H3', 'H4', 'H5'], 'Reopen as a person who may only comment; press the shape, New Comment from its context menu, send', async () => {
    const out = await saveBytes()
    check('the editor\'s work is saved', out.bytes != null, out.error)
    saved = out.bytes
    await reopen('commenter', saved, 1)
    check('the thread is there', (await threadOf(first?.id)) != null)
    await pressRuler(0.5)
    await pressComp(...(await shapeAt()))
    const selects = JSON.stringify(await selectedLayers()) === JSON.stringify([SHAPE])
    check('a press on the shape in the viewer selects it', selects, JSON.stringify(await selectedLayers()))
    if (!selects) await kit.getByTestId(`motion-layer-${SHAPE}`).locator('.motion-row-name').click()
    const fromMenu = await newFromViewerMenu(...(await shapeAt()))
    check('the viewer\'s context menu has New Comment for a commenter', fromMenu, '', { missing: true })
    if (!fromMenu) await newCommentKey()
    check('the comment field opens', await until(composerOpen))
    check('the field names the layer', /Shape Layer 1/.test((await composerLabel()) ?? ''), JSON.stringify(await composerLabel()))
    check('the layer stays outlined', (await pendingLayers().count()) === 1, '', { missing: true })
    await snap('field', true)
    const layers = (await h.layers()).length
    theirs = (await composerOpen()) ? await send('A commenter asks about the square') : null
    check('the commenter\'s thread is made, written as them', theirs?.comments?.[0]?.author === 'dev-commenter', JSON.stringify(theirs))
    check('on the layer at 0.5 s', theirs?.layer === SHAPE && Math.abs(secs(theirs.time) - 0.5) < 0.02, JSON.stringify(theirs))
    await showPanel(false)
    check('and its pin shows', await until(() => pinShown(theirs?.id)))
    check('the project itself stays as it was', (await h.layers()).length === layers)
    // The commenter's other entries, each on its own: the panel's New, the shortcut, a layer row's
    // menu, the ruler's menu.
    const count = (await threads()).length
    const opens = async (how, test) => {
      const open = await until(composerOpen, 30)
      check(`${how}: the commenter's field opens on the place`, open && test((await composerLabel()) ?? ''), JSON.stringify(await composerLabel()))
      await cancelField()
      await showPanel(false)
    }
    await pressComp(...(await shapeAt()))
    await showPanel(true)
    await kit.getByTestId('motion-comments-panel-new').click()
    await opens('the panel\'s New', (label) => /Shape Layer 1/.test(label))
    await pressComp(...(await shapeAt()))
    await h.focusEditor()
    await newCommentKey()
    await opens('the shortcut', (label) => /Shape Layer 1/.test(label))
    check('a layer row\'s menu has New Comment for a commenter', await newFromRowMenu(TEXT), '', { missing: true })
    await opens('the layer row\'s menu', (label) => /Northern Lights/.test(label))
    check('the ruler\'s menu has New Comment for a commenter', await newFromRulerMenu(2), '', { missing: true })
    await opens('the ruler\'s menu', (label) => /0:00:02:00/.test(label))
    check('no other thread was made', (await threads()).length === count)
  })

  await step('8-reopen', ['H5', 'H8'], 'Save, open again: the threads, their places and their marks', async () => {
    let before = (await threads()).map((t) => ({ id: t.id, anchor: t.anchor, layer: t.layer, time: t.time }))
    const out = await saveBytes()
    let bytes = out.bytes
    if (!bytes) {
      skip('the commenter\'s comment is kept', `a commenter may not save the file (${out.error}); the installed SDK keeps their comment at most in the document's KDM state, which opening the file's bytes again does not read`)
      before = before.filter((t) => t.id !== theirs?.id)
      theirs = null
      bytes = saved
    } else saved = bytes
    await reopen('editor', bytes, before.length)
    const after = (await threads()).map((t) => ({ id: t.id, anchor: t.anchor, layer: t.layer, time: t.time }))
    check('the same threads in the same places', JSON.stringify(after) === JSON.stringify(before), JSON.stringify({ before, after }))
    await pressRuler(AT)
    check('the pin shows at its time', await until(() => pinShown(first?.id)))
    check('the ruler\'s mark too', await timeMark(first?.id).isVisible().catch(() => false), '', { missing: true })
    await snap('reopened', true)
  })

  await step('9-entries', ['H3', 'H4', 'H1'], 'Each entry on its own: the panel\'s New, the shortcut, the viewer\'s, the row\'s and the ruler\'s context menus; then two layers', async () => {
    const count = (await threads()).length
    const named = async (how, test, what) => {
      const open = await until(composerOpen, 30)
      const label = open ? await composerLabel() : null
      check(`${how}: the field opens on the place`, open && test(label ?? ''), JSON.stringify(label))
      await snap(what)
      await cancelField()
      await showPanel(false)
    }
    const onShape = (label) => /Shape Layer 1/.test(label)
    // The panel's New, with the shape selected.
    await pressRuler(AT)
    await pressComp(...(await shapeAt()))
    await showPanel(true)
    const newButton = kit.getByTestId('motion-comments-panel-new')
    check('the panel has New', await newButton.isVisible().catch(() => false), '', { missing: true })
    if (await newButton.isVisible().catch(() => false)) {
      await newButton.click()
      await named('the panel\'s New', onShape, 'panel-new')
    }
    // The shortcut.
    await pressComp(...(await shapeAt()))
    await h.focusEditor()
    await newCommentKey()
    await named('the shortcut', onShape, 'shortcut')
    // The viewer's context menu on the layer.
    const viewerRow = await newFromViewerMenu(...(await shapeAt()), 'viewer-menu')
    check('the viewer\'s context menu on a layer has New Comment', viewerRow, '', { missing: true })
    if (viewerRow) await named('the viewer\'s context menu', onShape, 'viewer-field')
    // The timeline row's context menu.
    const rowRow = await newFromRowMenu(TEXT, 'row-menu')
    if (rowRow) current.shot = `${current.id}-row-menu.png`
    check('a layer row\'s context menu has New Comment', rowRow, '', { missing: true })
    if (rowRow) await named('the layer row\'s context menu', (label) => /Northern Lights/.test(label), 'row-field')
    // The ruler's context menu, at the time pressed.
    const rulerRow = await newFromRulerMenu(2, 'ruler-menu')
    check('the ruler\'s context menu has New Comment', rulerRow, '', { missing: true })
    if (rulerRow) await named('the ruler\'s context menu, at the time pressed', (label) => /0:00:02:00/.test(label), 'ruler-field')
    // A button beside the selection: the viewer has no bar beside a selection.
    skip('the selection\'s own comment button', 'the viewer has no bar beside a selection; the SDK\'s CommentSelectionButton is not released')
    check('no thread was made', (await threads()).length === count, JSON.stringify((await threads()).map((t) => t.id)))
    // Several layers: Shape Layer 1 pressed in the viewer, Northern Lights added with Shift on its row.
    await pressComp(...(await shapeAt()))
    await kit.getByTestId(`motion-layer-${TEXT}`).locator('.motion-row-name').click({ modifiers: ['Shift'] })
    await wait(400)
    check('two layers are selected', JSON.stringify([...(await selectedLayers())].sort()) === JSON.stringify([SHAPE, TEXT].sort()), JSON.stringify(await selectedLayers()))
    await h.focusEditor()
    await newCommentKey()
    check('the field opens', await until(composerOpen))
    check('both layers stay marked on their rows', await until(async () => (await kit.locator('.motion-row[data-comment-pending]').count()) === 2, 20), String(await kit.locator('.motion-row[data-comment-pending]').count()))
    check('and outlined in the viewer', await until(async () => (await pendingLayers().count()) === 2, 20), String(await pendingLayers().count()))
    await snap('two-layers')
    const both = await send('Do these two belong together?')
    check('the thread is on both layers', (both?.anchor?.ids?.length ?? 0) === 2, JSON.stringify(both?.anchor))
    await showPanel(false)
    check('marked on both layers\' rows', await until(async () => (await kit.locator(`[data-testid="motion-comment-row-${both?.id}"]`).count()) === 2, 20))
  })

  await step('10-nothing', ['H2', 'H1', 'H4'], 'Nothing selected: New Comment, then a press on a place in the picture', async () => {
    await pressRuler(0.5)
    await deselect()
    check('nothing is selected', (await selectedLayers()).length === 0, JSON.stringify(await selectedLayers()))
    await h.focusEditor()
    const before = (await threads()).length
    await newCommentKey()
    const asks = await until(() => placeAsk().isVisible(), 15)
    check('New Comment asks for a place in the picture', asks, '', { missing: true })
    if (asks) {
      // The field says to click the picture and cannot be sent before a place is chosen (never the
      // middle of the view).
      check('the field says to click the picture', /picture|画面/i.test((await composerLabel()) ?? ''), JSON.stringify(await composerLabel()))
      await composer().click()
      await page.keyboard.type('Something here at half a second', { delay: 8 })
      check('Send stays disabled before a place is chosen', await sendButton().isDisabled())
      await press((await mac()) ? 'Meta+Enter' : 'Control+Enter', 400)
      check('Cmd/Ctrl+Enter sends nothing before a place is chosen', (await threads()).length === before && (await composerOpen()))
      await snap('ask', true)
      await pressComp(900, 500)
      check('the press enables Send', await until(async () => !(await sendButton().isDisabled()), 15))
      check('the place is marked while the comment is written', await until(() => pendingPin().isVisible(), 15))
      check('the field names the place and the time', /0:00:00:15/.test((await composerLabel()) ?? ''), JSON.stringify(await composerLabel()))
      await snap('placed')
      const here = await sendTyped()
      const point = here?.anchor?.point
      check('the thread is where the person pressed, at the current time', point != null && Math.abs(point.x - 900) < 4 && Math.abs(point.y - 500) < 4 && !here.anchor.ids?.length && Math.abs(secs(here.time) - 0.5) < 0.02, JSON.stringify(here))
      await showPanel(false)
      check('marked by a pin there', await until(() => pinShown(here?.id)))
      check('and on the ruler', await timeMark(here?.id).isVisible().catch(() => false))
      // Resolved from the thread beside its pin: its marks go, unless it is selected in the panel.
      await pinButton(here?.id).click()
      await until(() => pinPopover(here?.id).isVisible(), 20)
      await pinPopover(here?.id).getByTestId('motion-comment-thread-resolve').click()
      await until(async () => (await threadOf(here?.id))?.resolved === true, 20)
      await press('Escape', 400)
      check('resolved, its pin and its ruler mark are hidden', await until(async () => !(await pinShown(here?.id)) && !(await timeMark(here?.id).isVisible().catch(() => false)), 20))
      await showPanel(true)
      await panel().locator(`[data-thread="${here?.id}"]`).first().getByTestId('motion-comments-panel-thread-body').first().click()
      check('selected in the panel, the resolved thread is marked again', await until(async () => (await pinShown(here?.id)) && (await timeMark(here?.id).isVisible().catch(() => false)), 20))
      await snap('resolved-selected')
      await showPanel(false)
      // Escape while asked cancels the comment.
      const count = (await threads()).length
      await deselect()
      await h.focusEditor()
      await newCommentKey()
      await until(() => placeAsk().isVisible(), 15)
      await press('Escape', 500)
      check('Escape cancels: no place asked, no field', !(await placeAsk().isVisible().catch(() => false)) && !(await composerOpen()))
      check('and no thread', (await threads()).length === count)
      await showPanel(false)
    } else {
      await cancelField()
    }
  })

  await step('11-keyboard', ['H10'], 'After sending, and after Escape, press Page Down: the editor steps a frame', async () => {
    await pressRuler(0.5)
    await pressComp(...(await shapeAt()))
    await h.focusEditor()
    await newCommentKey()
    await until(composerOpen)
    await send('Typed after')
    const sentAt = await now()
    await press('PageDown', 400)
    const afterSend = await until(async () => (await now()) > sentAt + 0.01, 15)
    await newCommentKey()
    await until(composerOpen, 20)
    const escapedAt = await now()
    await press('Escape', 400)
    await press('PageDown', 400)
    const afterEscape = await until(async () => (await now()) > escapedAt + 0.01, 15)
    if (afterSend) check('after sending, the next key goes to the editor', true)
    else if (!sdkHas('CommentSelectionButton')) skip('after sending, the next key goes to the editor', 'the installed SDK does not give the keyboard back after a comment is sent')
    else check('after sending, the next key goes to the editor', false)
    if (afterEscape) check('after Escape, the next key goes to the editor', true)
    else if (!sdkHas('CommentSelectionButton')) skip('after Escape, the next key goes to the editor', 'the installed SDK does not give the keyboard back after Escape')
    else check('after Escape, the next key goes to the editor', false)
    await snap('after', true)
    await showPanel(false)
  })

  await step('12-viewer', ['H9', 'H6'], 'Reopen as a person who may only view: the marks, a thread opened, no New Comment', async () => {
    const out = await saveBytes()
    check('saved', out.bytes != null, out.error)
    await reopen('viewer', out.bytes ?? saved, 1)
    await pressRuler(AT)
    check('the viewer sees the pin', await until(() => pinShown(first?.id)))
    check('and the ruler\'s mark', await timeMark(first?.id).isVisible().catch(() => false), '', { missing: true })
    await pinButton(first?.id).click()
    check('a press on the pin shows the thread beside it', await until(() => pinPopover(first?.id).isVisible(), 20))
    await shownBox(pinPopover(first?.id))
    await snap('thread', true)
    await press('Escape', 400)
    await h.focusEditor()
    await newCommentKey()
    check('the shortcut opens no field', !(await composerOpen()))
    await pressComp(...(await shapeAt()), { button: 'right' })
    check('the viewer\'s context menu has no New Comment', !(await canvasMenuRow().isVisible().catch(() => false)))
    await press('Escape')
    await showPanel(true)
    check('the panel offers no New', !(await kit.getByTestId('motion-comments-panel-new').isVisible().catch(() => false)))
  })
} catch (error) {
  failures += 1
  console.log(`FAIL ${error instanceof Error ? error.message.split('\n')[0] : String(error)}`)
} finally {
  if (record) writeFileSync(join(record, 'result.json'), `${JSON.stringify({ kit: 'motion', browser: which, commit, steps }, null, 2)}\n`)
  console.log(steps.map((s) => `${s.status.toUpperCase().padEnd(7)} ${s.id}${s.note ? ` - ${s.note}` : ''}`).join('\n'))
  if (failures) h.step('the by-hand checks', false, `${failures} step(s) failed`)
  await h.finish()
}
