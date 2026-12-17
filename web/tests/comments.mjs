// Comments on a project (feature motion.review.comments), in a real browser through the
// development host: node tests/comments.mjs [chromium|webkit].
// The person selects the sample's shape layer and starts a thread from the frame's comments panel:
// the thread is anchored to the layer at the current time, its pin at the layer box's top-right
// corner, and the pin follows the layer when the person aligns it; a reply; Cmd/Ctrl+Z after the
// comments takes back the alignment and never a comment; resolving takes the pin away. A person
// who may only comment (`&role=commenter`) starts a thread on the read-only project with nothing
// selected: the field says to click the picture and its Send stays disabled until a press there
// gives the thread that point, written as them. Prints PASS or FAIL per step.
import { start, secs, TICKS_PER_SECOND } from './harness.mjs'

const h = await start(process.argv[2] ?? 'chromium')
const { page, kit, step, until } = h

const SHAPE = 27
const threads = async () => (await h.query('comment.list', {})).threads
const panel = () => kit.getByTestId('motion-comments-panel')
const pin = (thread) => kit.locator(`.motion-comment-pin[data-thread="${thread}"]`)
/** Where a thread's pin points (its bottom-left corner), in page pixels; null without a pin. */
const pinAt = async (thread) => {
  if ((await pin(thread).count()) === 0) return null
  const box = await pin(thread).boundingBox()
  return box ? { x: box.x, y: box.y + box.height } : null
}
async function openPanel() {
  if ((await panel().count()) === 0) await kit.getByTestId('motion-comments').click()
  return until(async () => (await panel().count()) === 1)
}
async function startThread(text) {
  const start = (await kit.getByTestId('motion-comments-panel-new').count()) ? kit.getByTestId('motion-comments-panel-new') : kit.getByTestId('motion-comments-panel-empty-new')
  await start.click()
  const input = kit.getByTestId('motion-comments-panel-composer-input')
  if (!(await until(async () => (await input.count()) === 1))) return false
  await input.fill(text)
  await kit.getByTestId('motion-comments-panel-composer-send').click()
  return true
}

try {
  await h.open()
  await kit.getByTestId(`motion-layer-${SHAPE}`).locator('.motion-row-name').click()
  step('the shape layer is selected', await until(async () => (await h.layer(SHAPE))?.selected))
  step('the comments button is in the top bar', (await kit.getByTestId('motion-comments').count()) === 1)
  step('the comments panel opens', await openPanel())
  step('a new thread on the selected layer', await startThread('Is this square too big?'))
  step('the engine holds the thread', await until(async () => (await threads()).length === 1))
  let [thread] = await threads()
  const time = secs((await h.details()).time)
  step('anchored to the layer at the current time', thread.layer === SHAPE && Math.abs(secs(thread.time) - time) < 0.01 && /\d:\d\d:\d\d:\d\d/.test(thread.anchor.label ?? ''), JSON.stringify(thread))
  step('its pin sits at the layer box’s top-right corner', JSON.stringify(thread.at) === JSON.stringify([350, 210]), JSON.stringify(thread.at))
  step('the panel lists it', await until(async () => (await panel().textContent()).includes('Is this square too big?')))
  step('its pin shows over the viewer', await until(async () => (await pinAt(thread.id)) !== null))

  // The person aligns the layer to the composition's right edge: the pin follows.
  const before = await pinAt(thread.id)
  await kit.getByTestId('motion-section-align').waitFor()
  if ((await kit.getByTestId('motion-align-panel').count()) === 0) await kit.getByTestId('motion-section-align-toggle').click()
  await kit.getByTestId('motion-align-to-composition').click()
  await until(async () => (await kit.getByTestId('motion-align-align-right').getAttribute('disabled')) === null)
  await kit.getByTestId('motion-align-align-right').click()
  step('the pin follows the layer', await until(async () => {
    const after = await pinAt(thread.id)
    return after && before && after.x > before.x + 20 && Math.abs(after.y - before.y) <= 2
  }), JSON.stringify({ before, after: await pinAt(thread.id), at: (await threads())[0]?.at }))

  // A reply.
  await kit.getByTestId('motion-comments-panel-thread-body').first().click()
  const reply = kit.getByTestId('motion-comments-panel-thread-reply-input').first()
  step('the thread takes a reply', await until(async () => (await reply.count()) === 1))
  await reply.fill('Yes, a little.')
  await kit.getByTestId('motion-comments-panel-thread-reply-send').first().click()
  step('the reply is in the thread', await until(async () => (await threads())[0]?.comments.length === 2))

  // Undo after the comments: the alignment goes back, the comments stay.
  await h.undo()
  step('Undo takes back the alignment', await until(async () => JSON.stringify((await threads())[0]?.at) === JSON.stringify([350, 210])), JSON.stringify((await threads())[0]?.at))
  step('and leaves both comments', (await threads())[0]?.comments.length === 2)

  // The panel reaches the same frame as the pin, even after moving the playhead.
  const away = time < 0.5 ? TICKS_PER_SECOND : 0
  const seek = await h.setUp([{ command: 'time.set', params: { time: away } }])
  step('the host command returns the requested tick', seek.completed.length === 1 && seek.completed[0].result.time === away, JSON.stringify(seek))
  // A host command can restore the person's view. Move the editor's own playhead as well.
  await h.focusEditor()
  await page.keyboard.press('Alt+Shift+J')
  await kit.getByTestId('motion-time-field').fill(away === 0 ? '0:00:00:00' : '0:00:01:00')
  await page.keyboard.press('Enter')
  step('Go to Time shows the requested frame', await until(async () => (await h.details()).time === away))
  step('the host seeks to a different frame in ticks', seek.completed.length === 1 && (await h.details()).time === away, JSON.stringify(seek))
  step('the playhead leaves the anchor', await until(async () => Math.abs(secs((await h.details()).time) - time) > 0.25))
  await panel().locator('[data-thread]').first().press('Enter')
  step('activating the thread restores its frame', await until(async () => (await h.details()).time === thread.time))
  step('activating a comment does not rename the selected layer', (await kit.getByTestId('motion-rename-dialog').count()) === 0)

  // Resolve: the pin goes.
  ;[thread] = await threads()
  await kit.getByTestId('motion-comments-panel-thread-body').first().click().catch(() => undefined)
  await kit.getByTestId('motion-comments-panel-thread-resolve').first().click()
  step('resolve marks the thread resolved', await until(async () => (await threads())[0]?.resolved === true))
  step('a resolved thread has no pin', await until(async () => (await pinAt(thread.id)) === null))

  // A person who may only comment: the project is read-only, a thread is theirs.
  await h.open('&role=commenter')
  const layers = (await h.layers()).length
  step('the commenter has the comments panel', await openPanel())
  // Nothing selected (plan 5.2 D1, D5): no thread where the person did not point. The field opens
  // saying to click the picture, Send stays disabled until the press, the thread is at that point.
  await kit.getByTestId('motion-comments-panel-new').or(kit.getByTestId('motion-comments-panel-empty-new')).first().click()
  const field = kit.getByTestId('motion-comments-panel-composer-input')
  const sendButton = kit.getByTestId('motion-comments-panel-composer-send')
  step('the commenter starts a thread', await until(async () => (await field.count()) === 1))
  step('it says to click the picture', /picture|画面/i.test((await kit.getByTestId('motion-comments-panel-new-thread').textContent()) ?? ''), await kit.getByTestId('motion-comments-panel-new-thread').textContent())
  await field.fill('A commenter’s question')
  step('Send stays disabled until a place is pressed', await sendButton.isDisabled())
  const press = await h.at(900, 500)
  await page.mouse.click(press.x, press.y)
  step('a press on the picture enables Send', await until(async () => !(await sendButton.isDisabled())))
  await sendButton.click()
  step('written as the commenter, at a point of the composition', await until(async () => {
    const theirs = (await threads()).find((item) => item.comments[0]?.body === 'A commenter’s question')
    return theirs && theirs.comments[0].author === 'dev-commenter' && theirs.layer === undefined && Array.isArray(theirs.at) && Math.abs(theirs.at[0] - 900) < 4 && Math.abs(theirs.at[1] - 500) < 4
  }), JSON.stringify(await threads()))
  step('the project itself stays as it was', (await h.layers()).length === layers)
} catch (error) {
  h.crashed(error)
} finally {
  await h.finish()
}
