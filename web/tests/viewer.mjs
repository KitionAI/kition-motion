// A viewer's screen (Kit UI read-only: the development host's `role=viewer`, as a customer's
// attachment preview mounts the kit): nothing on it invites editing, playback works, and nothing is
// written. The document is made beforehand by the editor (an expression on Shape Layer 1's Opacity,
// its parent Northern Lights, Night locked; the sample's own keyframes), saved, and opened again
// read-only. A person's mouse and keys only; the results are read from the page, the engine
// (ai.inspect, read-only queries) and the host's files.
// node tests/viewer.mjs [chromium|webkit] [segment…]   (segments: open, play, panels, timeline, edit)
import { start } from './harness.mjs'

const SHAPE = 27
const TEXT = 73
const SOLID = 4
const NAME = 'Viewer.kmotion'
/** The engine's tools that edit: none is on a viewer's rail. */
const EDITING_TOOLS = ['selection', 'rectangle', 'ellipse', 'text', 'pen', 'orbit', 'track', 'dolly']

const which = process.argv[2] ?? 'chromium'
const wanted = process.argv.slice(3)
const h = await start(which)
const { page, kit } = h

const version = () => page.evaluate((name) => window.devHost.files.get(name)?.version ?? null, NAME)
const fileNames = () => page.evaluate(() => [...window.devHost.files.keys()].sort().join(' '))
/** Whether the host was ever told the document changed (dirty) since the viewer opened it. */
const everDirty = () => page.evaluate(() => window.devHost.changes.some((change) => change.dirty))
const time = async () => (await h.details()).time
const tagOf = (testId) => kit.getByTestId(testId).evaluate((element) => element.tagName)
/** Whether the shell's "this document is view only" notice (a refused command) is anywhere on the page; the frame's own badge says 仅查看. */
const refused = async () => `${await kit.locator('body').innerText()} ${await page.locator('#status').innerText()}`.includes('此文档仅供查看')

/** Makes the document as an editor, saves it, and opens it again read-only. */
async function viewer() {
  await h.open()
  await h.setUp([
    { command: 'prop.setExpression', params: { layer: SHAPE, path: 'transform/opacity', expression: '50' } },
    { command: 'layer.setParent', params: { layers: [SHAPE], parent: TEXT } },
    { command: 'layer.setSwitch', params: { layers: [SOLID], switch: 'lock', value: true } },
  ])
  await page.evaluate(() => window.devHost.connection().save())
  await h.until(async () => (await page.evaluate(() => window.devHost.files.get('Sample.kmotion')?.version)) > 1)
  const saved = await page.evaluate(() => Array.from(new Uint8Array(window.devHost.files.get('Sample.kmotion').bytes)))
  await h.open('&role=viewer')
  await page.evaluate(async ([name, bytes]) => window.devHost.open(name, new Uint8Array(bytes).buffer), [NAME, saved])
  const opened = await h.until(async () => (await h.layer(SHAPE))?.parent === TEXT && (await page.locator('#status').innerText()).includes(NAME), 100)
  await kit.getByTestId('motion-timeline').waitFor()
  h.step('the saved document opens as a viewer\'s', opened)
  await page.waitForTimeout(800)
}

const SEGMENTS = [
  ['open', async () => {
    // Opening writes nothing, changes nothing and puts nothing up.
    h.step('opening writes nothing', (await version()) === 1, String(await version()))
    h.step('opening leaves the document unchanged', !(await everDirty()))
    h.step('no dialog comes up on opening', (await kit.locator('[role=dialog]').count()) === 0)
    h.step('no view-only notice comes up on opening', !(await refused()))
  }],

  ['play', async () => {
    const files = await fileNames()
    const before = await version()
    // Play and pause.
    await kit.getByTestId('motion-play').click()
    await page.waitForTimeout(900)
    await kit.getByTestId('motion-play').click()
    const played = await time()
    h.step('Play plays a read-only document (the time moves)', played > 0.1, String(played))
    // The transport's frame buttons.
    const transport = kit.getByTestId('motion-transport')
    await transport.getByRole('button', { name: '转到开头', exact: true }).click()
    h.step('Go to start goes back to 0', await h.until(async () => (await time()) === 0), String(await time()))
    await transport.getByRole('button', { name: '下一帧', exact: true }).click()
    h.step('Next frame steps one frame', await h.until(async () => (await time()) > 0 && (await time()) < 0.1), String(await time()))
    // A press on the ruler scrubs.
    const ruler = await kit.getByTestId('motion-ruler').boundingBox()
    await page.mouse.click(ruler.x + ruler.width / 2, ruler.y + ruler.height / 2)
    const duration = (await h.details()).comp.duration
    h.step('a press on the ruler moves the time there', await h.until(async () => Math.abs((await time()) - duration / 2) < duration / 10), `${await time()} of ${duration}`)
    // Space plays and stops too.
    await h.focusEditor()
    await page.keyboard.press('Space')
    await page.waitForTimeout(600)
    await page.keyboard.press('Space')
    h.step('playback, stepping and scrubbing write nothing', (await version()) === before && (await fileNames()) === files && !(await everDirty()))
    h.step('playback, stepping and scrubbing say nothing about view only', !(await refused()))
  }],

  ['panels', async () => {
    const before = await version()
    // No Properties panel, no New layer, the composition as its name, no editing tools.
    h.step('no Properties panel', (await kit.getByTestId('motion-properties-panel').count()) === 0)
    h.step('no New layer', (await kit.getByTestId('motion-new-layer').count()) === 0)
    h.step('the composition shows as its name, not a drop-down', (await kit.getByTestId('motion-comp-switcher').count()) === 0 && (await kit.getByTestId('motion-comp-name').innerText()) === 'Comp 1')
    const tools = await Promise.all(EDITING_TOOLS.map(async (id) => [id, await kit.getByTestId(`motion-tool-${id}`).count()]))
    h.step('no editing tool on the rail', tools.every(([, count]) => count === 0), JSON.stringify(tools))
    // The Project panel lists the items with nothing that adds, renames or deletes.
    await kit.getByTestId('motion-project-toggle').click()
    await kit.getByTestId('motion-project-list').waitFor()
    h.step('the Project panel has no Import, New Folder or New Composition', (await Promise.all(['import', 'new-folder', 'new-comp'].map((id) => kit.getByTestId(`motion-project-${id}`).count()))).every((count) => count === 0))
    await kit.getByTestId('motion-item-1').click({ button: 'right' })
    await page.waitForTimeout(300)
    h.step('an item\'s right-click opens no menu', (await kit.getByTestId('motion-item-menu').count()) === 0)
    await page.keyboard.press('Escape')
    await kit.getByTestId('motion-item-1').dblclick()
    await page.waitForTimeout(300)
    h.step('a double-click on the composition says nothing about view only', !(await refused()))
    h.step('the panels write nothing', (await version()) === before && !(await everDirty()))
  }],

  ['timeline', async () => {
    const before = await version()
    const rows = kit.getByTestId('motion-timeline-rows')
    // The switches show how they are set, and none is a button; Night's lock is on.
    h.step('no layer switch is a button', (await rows.locator('button.motion-switch').count()) === 0)
    h.step('the switches show how they are set (Night is locked)', (await tagOf(`motion-switch-lock-${SOLID}`)) === 'SPAN' && (await kit.getByTestId(`motion-switch-lock-${SOLID}`).getAttribute('data-on')) === 'true' && (await kit.getByTestId(`motion-switch-lock-${SHAPE}`).getAttribute('data-on')) === 'false')
    h.step('Hide Shy Layers in the header is not a button', (await tagOf('motion-comp-switch-hideShy')) === 'SPAN')
    // The parent column holds text, not a drop-down.
    h.step('no drop-down in the timeline', (await rows.locator('select').count()) === 0)
    h.step('the parent shows as text', (await tagOf(`motion-cell-parent-${SHAPE}`)) === 'SPAN' && (await kit.getByTestId(`motion-cell-parent-${SHAPE}`).innerText()).includes('Northern Lights'), await kit.getByTestId(`motion-cell-parent-${SHAPE}`).innerText())
    // The work area shows without its handles.
    h.step('the work area has no handles', (await kit.getByTestId('motion-work-start').count()) === 0 && (await kit.getByTestId('motion-work-end').count()) === 0)
    // A layer twirled open: its values as text, its diamonds as marks, its expression as text.
    await kit.getByTestId(`motion-twirl-layer-${SHAPE}`).click()
    await kit.getByTestId(`motion-prop-row-${SHAPE}-transform.position`).waitFor()
    h.step('no field in the timeline', (await rows.locator('input, textarea, select').count()) === 0)
    const position = kit.getByTestId(`motion-row-value-${SHAPE}-transform.position`)
    h.step('a value shows as text', (await tagOf(`motion-row-value-${SHAPE}-transform.position`)) === 'SPAN' && /\d/.test(await position.innerText()), await position.innerText())
    const diamond = `motion-row-add-key-${SHAPE}-transform.position`
    h.step('an animated property\'s diamond is a mark, not a button', (await tagOf(diamond)) === 'SPAN' && (await kit.getByTestId(diamond).getAttribute('data-animated')) !== null)
    h.step('a still property\'s diamond is left blank', (await tagOf(`motion-row-add-key-${SHAPE}-transform.rotation`)) === 'SPAN' && (await kit.getByTestId(`motion-row-add-key-${SHAPE}-transform.rotation`).locator('svg').count()) === 0)
    const expression = `motion-expr-${SHAPE}-transform.opacity`
    h.step('an expression shows as text', (await kit.getByTestId(`${expression}-text`).innerText()).trim() === '50', await kit.getByTestId(`${expression}-text`).innerText().catch(() => ''))
    h.step('an expression has no switch, Remove, pick-whip, functions or field', (await Promise.all(['switch', 'remove', 'whip', 'functions', 'field'].map((part) => kit.getByTestId(`${expression}-${part}`).count()))).every((count) => count === 0))
    // A right-click on a layer and on a keyframe opens no menu; a double-click on a name renames nothing.
    await kit.getByTestId(`motion-name-${TEXT}`).click({ button: 'right' })
    await page.waitForTimeout(300)
    h.step('a layer\'s right-click opens no menu', (await kit.getByTestId('motion-layer-menu').count()) === 0)
    await page.keyboard.press('Escape')
    const key = kit.getByTestId(`motion-prop-row-${SHAPE}-transform.position`).locator('.motion-key').first()
    await key.click({ button: 'right' })
    await page.waitForTimeout(300)
    h.step('a keyframe\'s right-click opens no menu', (await kit.getByTestId('motion-key-menu').count()) === 0)
    await page.keyboard.press('Escape')
    await key.dblclick()
    await page.waitForTimeout(300)
    h.step('a double-click on a keyframe opens no dialog', (await kit.locator('[role=dialog]').count()) === 0)
    await kit.getByTestId(`motion-name-${TEXT}`).dblclick()
    await page.waitForTimeout(300)
    h.step('a double-click on a name opens no rename field', (await kit.getByTestId(`motion-rename-${TEXT}`).count()) === 0)
    // Selected (a viewing step), the layer stays through Delete, Backspace, Cut and Duplicate.
    await kit.getByTestId(`motion-name-${TEXT}`).click()
    await h.until(async () => (await h.layer(TEXT))?.selected === true)
    const count = (await h.layers()).length
    for (const press of ['Delete', 'Backspace', `${h.primary}+KeyX`, `${h.primary}+KeyD`]) await page.keyboard.press(press)
    await page.waitForTimeout(500)
    h.step('Delete, Backspace, Cut and Duplicate change no layer', (await h.layers()).length === count && (await h.layer(TEXT)) !== undefined)
    h.step('the timeline\'s gestures write nothing', (await version()) === before && !(await everDirty()))
  }],

  ['edit', async () => {
    // The same document as an editor keeps every control.
    await h.open()
    const rows = kit.getByTestId('motion-timeline-rows')
    h.step('an editor has New layer and the composition drop-down', (await kit.getByTestId('motion-new-layer').count()) === 1 && (await kit.getByTestId('motion-comp-switcher').count()) === 1)
    h.step('an editor\'s switches are buttons', (await tagOf(`motion-switch-lock-${SOLID}`)) === 'BUTTON' && (await rows.locator('select').count()) > 0)
    h.step('an editor has the work area\'s handles and the Properties panel', (await kit.getByTestId('motion-work-start').count()) === 1 && (await kit.getByTestId('motion-properties-panel').count()) === 1)
    await kit.getByTestId(`motion-twirl-layer-${SHAPE}`).click()
    await kit.getByTestId(`motion-prop-row-${SHAPE}-transform.position`).waitFor()
    h.step('an editor\'s values are fields and its diamonds buttons', (await kit.getByTestId(`motion-row-value-${SHAPE}-transform.position-0`).count()) === 1 && (await tagOf(`motion-row-add-key-${SHAPE}-transform.position`)) === 'BUTTON')
  }],
]

try {
  const chosen = wanted.length ? SEGMENTS.filter(([name]) => wanted.includes(name)) : SEGMENTS
  if (wanted.some((name) => !SEGMENTS.some(([known]) => known === name))) throw new Error(`unknown segment in ${wanted.join(' ')}`)
  await viewer()
  for (const [name, run] of chosen) {
    console.log(`-- ${name}`)
    await run()
  }
} catch (error) {
  h.crashed(error)
} finally {
  await h.finish()
}
