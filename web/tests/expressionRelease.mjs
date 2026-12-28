// Leaving an expression at the end of a pick-whip drag, before a timer or the engine can answer.
import { start } from './harness.mjs'
import { engineCanBeSlowed } from './slowEngine.mjs'

const h = await start(process.argv[2] ?? 'chromium')
const { page, kit } = h
const layer = 27
const path = 'transform/rotation'
const row = `motion-expr-${layer}-transform.rotation`
const field = kit.getByTestId(`${row}-field`)
const delay = (input, ms) => input.evaluate((_, value) => void (globalThis.__engineDelayMs = value), ms)
const left = () => field.evaluate((input) => document.activeElement !== input)
const expression = async () => {
  const pending = [(await h.query('layer.tree', { layer })).properties]
  while (pending.length) {
    const item = pending.pop()
    if (item?.path === path) return item.expression
    pending.push(...(item?.children ?? []))
  }
}

async function release(prefix, key, target, source = row, keepSlow = false) {
  const input = kit.getByTestId(`${source}-field`)
  await input.click()
  await input.selectText()
  await page.keyboard.type(prefix)
  const handle = kit.getByTestId(`${source}-whip`)
  await handle.scrollIntoViewIfNeeded()
  await target.scrollIntoViewIfNeeded()
  await delay(input, keepSlow ? 800 : 1800)
  // The window receives pointerup after React handles the drop. Send the edit and blur
  // in that event turn so a delayed refocus cannot hide a missed commit.
  await input.evaluate((input, key) => {
    window.addEventListener('pointerup', () => {
      if (input !== document.activeElement) throw new Error('the field lost focus before the drop')
      input.setRangeText(' + 7', input.selectionStart, input.selectionEnd, 'end')
      input.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: ' + 7' }))
      input.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }))
    }, { once: true })
  }, key)
  try {
    await h.drag(await h.centre(handle), await h.centre(target), 12)
  } finally {
    if (!keepSlow) await delay(input, 0)
  }
}

// Escape before release cancels the drag. The ensuing pointerup must neither link the
// property nor carry the discarded draft into the next edit.
async function cancelOver(name, next) {
  const before = await expression()
  await field.click()
  await field.selectText()
  await page.keyboard.type('4 * ')
  const handle = kit.getByTestId(`${row}-whip`)
  const target = kit.getByTestId(`motion-prop-row-${layer}-transform.${name}`)
  await handle.scrollIntoViewIfNeeded()
  await target.scrollIntoViewIfNeeded()
  const from = await h.centre(handle)
  const to = await h.centre(target.locator('.motion-prop-label'))
  await page.mouse.move(from.x, from.y)
  await page.mouse.down()
  try {
    await page.mouse.move(to.x, to.y, { steps: 12 })
    await target.and(kit.locator('[data-pick-over]')).waitFor()
    await page.keyboard.press('Escape')
  } finally {
    await page.mouse.up()
  }
  const cancelled = await h.until(async () => await left() && (await field.inputValue()) === before)
  h.step(`Escape while dragging over ${name} cancels the link and draft`, cancelled && (await expression()) === before, await expression())
  await field.click()
  await field.selectText()
  await page.keyboard.type(next)
  await page.keyboard.press('Enter')
  const saved = await h.until(async () => (await expression()) === next && (await field.inputValue()) === next)
  h.step(`the edit after cancelling over ${name} commits`, saved, await expression())
}

// Whip drags can start without entering the expression. Escape belongs to that
// gesture even if another field still holds the keyboard focus and a draft.
async function cancelOutsideSource(mode) {
  await h.open()
  await page.setViewportSize({ width: 1600, height: 1650 })
  await h.setUp([
    { command: 'prop.setExpression', params: { layer, path, expression: 'value + 1' } },
    { command: 'prop.setExpression', params: { layer, path: 'transform/opacity', expression: 'value + 2' } },
  ])
  await kit.getByTestId(`motion-twirl-layer-${layer}`).click()
  const other = kit.getByTestId(`motion-expr-${layer}-transform.opacity-field`)
  if (mode === 'sibling') {
    await other.click()
    await other.selectText()
    await page.keyboard.type('value + 40')
  }
  const handle = kit.getByTestId(`${row}-whip`)
  const target = kit.getByTestId(`motion-prop-row-${layer}-transform.position`)
  await handle.scrollIntoViewIfNeeded()
  await target.scrollIntoViewIfNeeded()
  const from = await h.centre(handle)
  const to = await h.centre(target.locator('.motion-prop-label'))
  await page.mouse.move(from.x, from.y)
  await page.mouse.down()
  const clear = () => h.until(async () => !(await target.getAttribute('data-pick-over')) && !(await kit.locator('.motion-whip-line').count()), 8)
  try {
    await page.mouse.move(to.x, to.y, { steps: 12 })
    await target.and(kit.locator('[data-pick-over]')).waitFor()
    if (mode === 'removed') {
      await h.setUp([{ command: 'prop.setExpression', params: { layer, path, expression: '' } }])
      await field.waitFor({ state: 'detached' })
    } else await page.keyboard.press('Escape')
    h.step(`the drag and target clear before release (${mode})`, await clear())
  } finally {
    await page.mouse.up()
  }
  if (mode === 'sibling') {
    const editing = await other.evaluate((input) => document.activeElement === input && input.value === 'value + 40')
    if (editing) await page.keyboard.press('Enter')
    h.step('Escape leaves the other field focused with its draft ready to commit', editing && await h.until(async () => (await h.query('prop.get', { layer, path: 'transform/opacity' })).expression === 'value + 40'))
  }
  const after = await expression()
  h.step(`releasing after cancellation never writes a link (${mode})`, mode === 'removed' ? !after : after === 'value + 1', after)
}

// Two instances have the same name and property paths change with the stack order.
// Track the effect and its property separately so a write to the new #1 cannot pass.
async function blurs() {
  const { properties } = await h.query('layer.tree', { layer, depth: 8 })
  const effects = properties.children.find((group) => group.path === 'effects')
  return effects.children.map((group) => {
    const blur = group.children.find((node) => node.match === 'blurriness')
    return { group: group.uid, uid: blur.uid, expression: blur.expression }
  })
}

async function openBlurs(both = false) {
  await h.open()
  await page.setViewportSize({ width: 1600, height: 1750 })
  await h.setUp([1, 2].map(() => ({ command: 'effect.apply', params: { layers: [layer], effect: 'ec.blur.gaussian' } })))
  await h.setUp(['value + 1', 'value + 99'].map((expression, i) => ({
    command: 'prop.setExpression', params: { layer, path: `effects/#${i + 1}/blurriness`, expression },
  })))
  const [first, other] = await blurs()
  if (!first.uid || !other.uid || first.uid === other.uid || other.expression !== 'value + 99') throw new Error('expected two distinct blur expressions')
  await kit.getByTestId(`motion-twirl-layer-${layer}`).click()
  for (const group of both ? ['effects', 'effects.#1', 'effects.#2'] : ['effects', 'effects.#1']) {
    const toggle = kit.getByTestId(`motion-twirl-${layer}-${group}`)
    if (await toggle.getAttribute('aria-expanded') !== 'true') await toggle.click()
  }
  // Keep the handle and Position visible together in the timeline.
  const at = await h.centre(kit.getByTestId('motion-splitter'))
  await h.drag(at, { x: at.x, y: at.y - 410 })
  return { first, other }
}

// A host edit can move a property while the person is still typing, before any
// drop or blur. Follow the focused field even into a previously closed slot.
async function moveDraft(both, key) {
  const { first, other } = await openBlurs(both)
  const fieldAt = (slot) => kit.getByTestId(`motion-expr-${layer}-effects.#${slot}.blurriness-field`)
  const from = fieldAt(1)
  const to = fieldAt(2)
  const typed = 'value + 37'
  await from.click()
  await from.selectText()
  await page.keyboard.type(typed)
  await from.evaluate((input) => input.setSelectionRange(3, 7))
  const steps = [{ command: 'prop.moveGroup', params: { layer, prop: first.group, index: 2 } }]
  if (key === 'Escape') steps.push({ command: 'prop.setExpression', params: { layer, prop: first.uid, expression: 'value + 42' } })
  await h.setUp(steps)
  const label = `${key}, ${both ? 'open' : 'closed'} destination`
  const moved = await h.until(async () => (await from.inputValue()) === other.expression)
  const focused = await to.count() > 0 && await to.evaluate((input) => document.activeElement === input && input.selectionStart === 3 && input.selectionEnd === 7)
  const before = await blurs()
  const expected = key === 'Escape' ? 'value + 42' : first.expression
  h.step(`moving a draft keeps focus and selection (${label})`, moved && focused && (await to.inputValue()) === typed && before[1]?.uid === first.uid && before[1].expression === expected)
  await page.keyboard.press(key)
  const wanted = key === 'Escape' ? expected : typed
  const settled = await h.until(async () => {
    const [a, b] = await blurs()
    return a.uid === other.uid && a.expression === other.expression && b.uid === first.uid && b.expression === wanted
  }, 20)
  const restored = key !== 'Escape' || (await to.inputValue()) === wanted
  h.step(`a moved draft commits or restores the latest edit (${label})`, settled && restored, JSON.stringify(await blurs()))
}

async function changeStack(action, afterLink = false) {
  const { first, other } = await openBlurs()
  const source = `motion-expr-${layer}-effects.#1.blurriness`
  const target = kit.getByTestId(`motion-prop-row-${layer}-transform.position`).locator('.motion-prop-label')
  const replacement = kit.getByTestId(`${source}-field`)
  const linked = '4 * transform.position[0] + 7'
  await release('4 * ', 'Enter', target, source, afterLink)
  if (afterLink) {
    // The reference is visible, but checking the property before saving the suffix
    // still needs a round trip. Have the host change the text during that check.
    if (!await h.until(async () => (await replacement.inputValue()) === linked)) throw new Error('the linked draft never appeared')
  }
  const changes = {
    move: { command: 'prop.moveGroup', params: { layer, prop: first.group, index: 2 } },
    remove: { command: 'prop.removeGroup', params: { layer, prop: first.group } },
    edit: { command: 'prop.setExpression', params: { layer, prop: first.uid, expression: 'value + 42' } },
  }
  const result = await h.setUp([changes[action]])
  if (afterLink) await delay(replacement, 0)
  if (result.completed.length !== 1) throw new Error(`host ${action} did not complete`)
  // Wait for the host edit to reach the timeline, after the queued pick-whip reply.
  const expected = action === 'edit' ? 'value + 42' : other.expression
  const refreshed = await h.until(async () => (await replacement.inputValue()) === expected)
  if (action === 'move') await h.until(async () => (await blurs())[1]?.expression === linked, 20)
  const after = await blurs()
  const untouched = after.find((item) => item.uid === other.uid)?.expression === other.expression
  const picked = after.find((item) => item.uid === first.uid)
  const saved = action === 'remove' ? !picked : picked?.expression === (action === 'move' ? linked : expected)
  const inPlace = after[0]?.uid === (action === 'edit' ? first.uid : other.uid)
  const when = afterLink ? 'while checking the linked text' : 'during a pending link'
  h.step(`${action} ${when} preserves the right expression on each blur`, refreshed && inPlace && untouched && saved, JSON.stringify(after))
}

try {
  await engineCanBeSlowed(page)
  await h.open()
  await h.setUp([{ command: 'prop.setExpression', params: { layer, path, expression: 'time * 0' } }])
  await kit.getByTestId(`motion-twirl-layer-${layer}`).click()
  await field.waitFor()
  const property = (name) => kit.getByTestId(`motion-prop-row-${layer}-transform.${name}`).locator('.motion-prop-label')
  await release('4 * ', 'Enter', property('position'))
  const committed = await h.until(async () => (await expression()) === '4 * transform.position[0] + 7')
  h.step('Enter commits the link and suffix without stealing focus', committed && await left(), await expression())
  await release('5 * ', 'Escape', property('position'))
  const escaped = await h.until(async () => (await field.inputValue()) === '5 * transform.position[0]')
  h.step('Escape drops the suffix and keeps focus outside', escaped && await left() && (await expression()) === '5 * transform.position[0]', await field.inputValue())
  await field.click()
  await field.selectText()
  await page.keyboard.type('value + 6')
  await page.keyboard.press('Enter')
  h.step('the next Enter still commits', await h.until(async () => (await expression()) === 'value + 6'), await expression())
  await release('value', 'Enter', property('rotation'))
  const unchanged = await h.until(async () => (await expression()) === 'value + 7')
  h.step('dropping on the same property still releases the draft', unchanged && await left(), await expression())
  await cancelOver('rotation', 'value + 8')
  await cancelOver('position', 'value + 9')
  for (const action of ['move', 'remove', 'edit']) await changeStack(action)
  await changeStack('edit', true)
  await moveDraft(false, 'Enter')
  await moveDraft(true, 'Enter')
  await moveDraft(true, 'Escape')
  for (const mode of ['unfocused', 'sibling', 'removed']) await cancelOutsideSource(mode)
} catch (error) {
  h.crashed(error)
} finally {
  await h.finish()
}
