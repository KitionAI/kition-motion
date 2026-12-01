// KitCommon 1.0 in the editor, on the sample project: kition-sdk's shared editor test (the export
// button and the export dialog, the File menu's order, the palette, Mod+F and the find bar, the
// status bar's zoom control), then what the shared parts do with this kit's commands: the find bar
// finds a text layer's text and selects the layer, File ▸ Properties… shows the project's facts,
// and Export writes the composition as Lottie JSON beside the project.
// node tests/common.mjs [chromium|webkit]; prints PASS or FAIL per step, exits 1 on any FAIL.
import { readFileSync } from 'node:fs'
import { checkCommonEditor } from '@kition/sdk/dev-host/common-smoke'
import { start } from './harness.mjs'

const manifest = JSON.parse(readFileSync(new URL('../../kit.json', import.meta.url), 'utf8'))
const h = await start(process.argv[2] ?? 'chromium')
const { page, kit } = h

try {
  await h.open('&modes=menus')

  // 1. The shared editor test (KitCommon 1.0, section 9, item 3).
  const frame = await (await page.waitForSelector('#kit')).contentFrame()
  for (const result of await checkCommonEditor(frame, { exports: manifest.exports.length, find: true, zoom: true })) h.step(`common ${result.step}`, result.ok, result.detail)

  // 2. Find (CM-S7): the bar runs `edit.find` over the text layers; the match's layer is selected.
  await h.setUp([{ command: 'layer.newText', params: { text: 'Kition motion' } }])
  const text = (await h.details()).info.layers.find((layer) => layer.name.startsWith('Kition'))
  await h.setUp([{ command: 'edit.deselectAll', params: {} }])
  await kit.locator('.kui-app').first().focus()
  await kit.locator('.kui-app').first().press(`${h.primary}+KeyF`)
  const field = kit.getByTestId('motion-find-bar-input')
  h.step('Mod+F opens the find bar', await h.until(async () => (await field.count()) === 1))
  await field.fill('kition')
  const selected = async () => (await h.details()).info.layers.filter((layer) => layer.selected).map((layer) => layer.id)
  h.step('typing finds the text layer and selects it', await h.until(async () => JSON.stringify(await selected()) === JSON.stringify([text?.id])), JSON.stringify(await selected()))
  await kit.locator('[data-testid=motion-find-bar-close]').first().click()
  h.step('its close button closes the find bar', await h.until(async () => (await kit.locator('[data-testid=motion-find-bar]').count()) === 0))

  // 3. File ▸ Properties… (CM-S10): the facts `file.properties` answers, and the comment it keeps.
  await kit.getByTestId('motion-menu-File').click()
  await kit.locator('[role=menu] [data-testid="motion-cmd-file.properties"]').first().click()
  const properties = kit.getByTestId('motion-properties')
  h.step('Properties… opens the properties dialog', await h.until(async () => (await properties.count()) === 1))
  h.step('it shows the project\'s facts', /Compositions/.test(await properties.innerText()), (await properties.innerText()).slice(0, 200))
  await page.keyboard.press('Escape')
  h.step('Escape closes it', await h.until(async () => (await properties.count()) === 0))

  // 4. Export (CM-F7, CM-F12): Lottie JSON from the shared dialog, beside the project.
  const before = await page.evaluate(() => [...window.devHost.files.keys()])
  await kit.getByTestId('motion-export').click()
  const dialog = kit.getByTestId('motion-export-dialog')
  h.step('the top-bar button opens the export dialog', await h.until(async () => (await dialog.count()) === 1))
  await kit.getByTestId('motion-export-dialog-format').selectOption('json')
  h.step('Lottie has no scope and offers its options', (await kit.getByTestId('motion-export-dialog-scope').count()) === 0 && (await kit.getByTestId('motion-export-dialog-field-textAsShapes').count()) === 1)
  await kit.getByTestId('motion-export-dialog-export').click()
  h.step('Export closes the dialog', await h.until(async () => (await dialog.count()) === 0, 300))
  const written = await page.evaluate((known) => [...window.devHost.files.keys()].filter((name) => !known.includes(name)), before)
  const json = written.length === 1 ? await page.evaluate((name) => new TextDecoder().decode(window.devHost.files.get(name).bytes), written[0]) : '{}'
  h.step('and writes one Lottie file with the layers beside the project', written.length === 1 && written[0].endsWith('.json') && Array.isArray(JSON.parse(json).layers), JSON.stringify(written))
  h.step('the notice names the file', (await kit.locator('.kui-toast').allTextContents()).some((said) => said.includes(written[0] ?? '?')))
} catch (error) {
  h.crashed(error)
} finally {
  await h.finish()
}
