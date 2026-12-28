// KitCommon 1.0 in the editor, on the sample project: kition-base's shared editor test (the export
// button and the export dialog, the File menu's order, the palette, Mod+F and the find bar, the
// status bar's zoom control), then what the shared parts do with this kit's commands: the find bar
// finds a text layer's text and selects the layer, File ▸ Properties… shows the project's facts,
// and Export writes the composition as Lottie JSON beside the project.
// node tests/common.mjs [chromium|webkit]; prints PASS or FAIL per step, exits 1 on any FAIL.
import { readFileSync } from 'node:fs'
import { checkCommonEditor } from '@kition/base/dev-host/common-smoke'
import { kmotionContent, openExportDialog, start } from './harness.mjs'

const manifest = JSON.parse(readFileSync(new URL('../../kit.json', import.meta.url), 'utf8'))
const h = await start(process.argv[2] ?? 'chromium')
// The editor's autosave off: this test counts the host's saved versions (Save, Save a Copy).
await h.autosaveOff()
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
  h.step('Motion keeps Shift+F3 for its Graph Editor while Find has a query', (await kit.locator('.kui-app').first().getAttribute('data-ceded-keys')).split(' ').includes('Shift+F3'))
  await kit.locator('[data-testid=motion-find-bar-close]').first().click()
  h.step('its close button closes the find bar', await h.until(async () => (await kit.locator('[data-testid=motion-find-bar]').count()) === 0))

  const sourceVersion = await page.evaluate(() => window.devHost.files.get('Sample.kmotion').version)
  await kit.getByTestId('motion-menu-File').click()
  await kit.locator('[role=menu] [data-testid="motion-cmd-file.saveCopy"]').click()
  const copy = await h.until(async () => page.evaluate(() => [...window.devHost.files.keys()].some((name) => name !== 'Sample.kmotion' && name.endsWith('.kmotion'))))
  const saved = await page.evaluate(() => {
    const entry = [...window.devHost.files].find(([name]) => name !== 'Sample.kmotion' && name.endsWith('.kmotion'))
    return entry ? { name: entry[0], bytes: Array.from(new Uint8Array(entry[1].bytes)) } : null
  })
  h.step('Save a Copy writes the edited project and leaves the open file at its original version', copy && saved !== null && (kmotionContent(saved.bytes) ?? '').includes('Kition motion') && (await page.evaluate(() => window.devHost.files.get('Sample.kmotion').version)) === sourceVersion, saved?.name)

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
  await openExportDialog(kit)
  const dialog = kit.getByTestId('motion-export-dialog')
  h.step('the top-bar button opens the export dialog', await h.until(async () => (await dialog.count()) === 1))
  const queueButton = kit.getByTestId('motion-export-queue')
  await kit.getByTestId('motion-export-dialog-format').selectOption('jpg')
  await kit.getByTestId('motion-export-dialog-scope-frame').click()
  h.step('a single frame has no queue action', (await queueButton.count()) === 0)
  await kit.getByTestId('motion-export-dialog-scope-workArea').click()
  await kit.getByTestId('motion-export-dialog-field-sizePreset').selectOption('pixels')
  const width = kit.getByTestId('motion-export-dialog-field-size-width-input')
  const heightField = kit.getByTestId('motion-export-dialog-field-size-height-input')
  const preset = kit.getByTestId('motion-export-dialog-field-size-preset')
  await preset.selectOption('portrait')
  h.step('the portrait composition preset sets both export dimensions', await width.inputValue() === '1080' && await heightField.inputValue() === '1920')
  await width.fill('320')
  await width.press('Tab')
  const height = Number(await heightField.inputValue())
  h.step('editing a preset selects Custom and keeps its aspect ratio', await preset.inputValue() === '' && height === Math.round(320 * 1920 / 1080))
  const quality = kit.getByTestId('motion-export-dialog-field-quality-input')
  // JPEG quality is the shared slider from 1 to 100: a typed 0 becomes 1.
  await quality.fill('0')
  await quality.press('Tab')
  h.step('JPEG quality is a slider from 1 to 100', (await kit.getByTestId('motion-export-dialog-field-quality-slider').count()) === 1 && await quality.inputValue() === '1', await quality.inputValue())
  await quality.fill('73')
  await quality.press('Tab')
  await queueButton.click()
  const jobs = async () => (await h.query('renderQueue.list', {})).items
  await h.until(async () => (await jobs()).length === 1)
  const [queued] = await jobs()
  h.step('Add to Render Queue keeps the format, span, linked dimensions and JPEG quality', queued?.output.format === 'jpegSequence' && queued.span.kind === 'workArea' && queued.width === 320 && queued.height === height && height > 0 && queued.output.quality === 73, JSON.stringify(queued))
  h.step('queuing writes no file', JSON.stringify(await page.evaluate(() => [...window.devHost.files.keys()])) === JSON.stringify(before))
  await kit.getByTestId('motion-export-dialog-format').selectOption('json')
  h.step('switching from JPEG to Lottie clears raster controls', (await preset.count()) === 0 && (await quality.count()) === 0)
  h.step('Lottie has no queue action', (await queueButton.count()) === 0)
  h.step('Lottie has no scope and offers its options', (await kit.getByTestId('motion-export-dialog-scope').count()) === 0 && (await kit.getByTestId('motion-export-dialog-field-textAsShapes').count()) === 1)
  await kit.getByTestId('motion-export-dialog-file-name').fill('Layers.v2')
  await kit.getByTestId('motion-export-dialog-export').click()
  h.step('Export closes the dialog', await h.until(async () => (await dialog.count()) === 0, 300))
  const written = await page.evaluate((known) => [...window.devHost.files.keys()].filter((name) => !known.includes(name)), before)
  const json = written.length === 1 ? await page.evaluate((name) => new TextDecoder().decode(window.devHost.files.get(name).bytes), written[0]) : '{}'
  h.step('and writes one Lottie file with the layers beside the project', written.length === 1 && written[0].endsWith('.json') && Array.isArray(JSON.parse(json).layers), JSON.stringify(written))
  h.step('the host receives the edited Lottie file name', await page.evaluate(() => window.devHost.exportNames.at(-1)) === 'Layers.v2.json' && written[0] === 'Layers.v2.json')
  h.step('the notice names the file', (await kit.locator('.kui-toast').allTextContents()).some((said) => said.includes(written[0] ?? '?')))
} catch (error) {
  h.crashed(error)
} finally {
  await h.finish()
}
