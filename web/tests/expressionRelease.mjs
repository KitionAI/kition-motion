// Leaving an expression at the end of a pick-whip drag, before a timer or the engine can answer.
import { start } from './harness.mjs'
import { engineCanBeSlowed } from './slowEngine.mjs'

const h = await start(process.argv[2] ?? 'chromium')
const { page, kit } = h
const layer = 27
const path = 'transform/rotation'
const row = `motion-expr-${layer}-transform.rotation`
const field = kit.getByTestId(`${row}-field`)
const delay = (ms) => field.evaluate((_, value) => void (globalThis.__engineDelayMs = value), ms)
const left = () => field.evaluate((input) => document.activeElement !== input)
const expression = async () => {
  const pending = [(await h.query('layer.tree', { layer })).properties]
  while (pending.length) {
    const item = pending.pop()
    if (item?.path === path) return item.expression
    pending.push(...(item?.children ?? []))
  }
}

async function release(prefix, key, target) {
  await field.click()
  await field.selectText()
  await page.keyboard.type(prefix)
  const handle = kit.getByTestId(`${row}-whip`)
  await handle.scrollIntoViewIfNeeded()
  await target.scrollIntoViewIfNeeded()
  await delay(1800)
  // The window receives pointerup after React handles the drop. Send the edit and blur
  // in that event turn so a delayed refocus cannot hide a missed commit.
  await field.evaluate((input, key) => {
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
    await delay(0)
  }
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
} catch (error) {
  h.crashed(error)
} finally {
  await h.finish()
}
