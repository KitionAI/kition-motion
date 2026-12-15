// Output formats by hand, in a real browser through the development host: node tests/outputs.mjs [chromium|webkit]
// Export… (the shared export dialog) writes a PNG sequence with transparency into a folder of its
// own (a numbered file per frame), a JPEG sequence, the sound alone as WAV and the current frame
// as one PNG; a Render Queue job writes a PNG sequence too. Results are read from the host's
// files. Prints PASS or FAIL per step.
import { openExportDialog, start, secs, ticks } from './harness.mjs'

const h = await start(process.argv[2] ?? 'chromium')
const { page, kit } = h
/** The host's files under `prefix`, sorted, with their first bytes. */
const files = (prefix) =>
  page.evaluate((folder) => {
    const out = []
    for (const [path, entry] of window.devHost.files.entries()) if (path.startsWith(folder)) out.push([path, [...new Uint8Array(entry.bytes).slice(0, 32)]])
    return out.sort((a, b) => (a[0] < b[0] ? -1 : 1))
  }, prefix)
const dialog = () => kit.getByTestId('motion-export-dialog')

/** File ▸ Export… with `format` and `scope`, the rest set by `fill`, exported; waits for the dialog to close. */
async function exportAs(format, scope, fill = async () => {}) {
  await openExportDialog(kit)
  await dialog().waitFor()
  await kit.getByTestId('motion-export-dialog-format').selectOption(format)
  if (scope) await kit.getByTestId(`motion-export-dialog-scope-${scope}`).click()
  await fill()
  await kit.getByTestId('motion-export-dialog-export').click()
  await h.until(async () => (await dialog().count()) === 0, 1200)
}

/** The scale row at half size (a custom scale of 0.5). */
async function halfSize() {
  const custom = kit.getByTestId('motion-export-dialog-field-scale-custom-input')
  if (!(await custom.count())) await kit.locator('button[data-testid="motion-export-dialog-field-scale-custom"]').click()
  await kit.getByTestId('motion-export-dialog-field-scale-custom-input').fill('0.5')
  await kit.getByTestId('motion-export-dialog-field-scale-custom-input').press('Tab')
}

try {
  await h.open()
  const comp = (await h.details()).comp
  const frames = Math.round(secs(comp.duration) * comp.frameRate)

  // 1. A PNG sequence with transparency, into a folder of its own.
  await openExportDialog(kit)
  await dialog().waitFor()
  const formats = await kit.getByTestId('motion-export-dialog-format').locator('option').allTextContents()
  h.step('Export offers PNG, JPEG and WAV, in Chinese', ['PNG', 'JPEG', 'WAV（只有声音）'].every((label) => formats.includes(label)), formats.join(' | '))
  await kit.getByTestId('motion-export-dialog-format').selectOption('png')
  const scopes = await kit.getByTestId('motion-export-dialog-scope').textContent()
  h.step('PNG is a picture per frame of the composition or one of the current frame, in Chinese', scopes.includes('整个合成') && scopes.includes('当前帧'), scopes)
  await kit.getByTestId('motion-export-dialog-scope-comp').click()
  h.step('a PNG sequence keeps transparency unless told not to', await kit.getByTestId('motion-export-dialog-field-background-transparent').locator('input').isChecked().catch(() => kit.getByTestId('motion-export-dialog-field-background-transparent').isChecked()))
  await kit.getByTestId('motion-export-dialog-field-sizePreset').selectOption('half')
  await kit.getByTestId('motion-export-dialog-export').click()
  await h.until(async () => (await dialog().count()) === 0, 1200)
  let pngs = await files(`${comp.name}/`)
  h.step('one numbered PNG per frame in a folder of its own', pngs.length === frames && pngs[0][0] === `${comp.name}/${comp.name}_00000.png`, `${pngs.length} of ${frames}: ${pngs[0]?.[0]}`)
  h.step('with an alpha channel (RGBA)', pngs.length > 0 && pngs.every(([, bytes]) => String.fromCharCode(...bytes.slice(1, 4)) === 'PNG' && bytes[25] === 6))
  const header = Buffer.from(pngs[0][1])
  h.step('the named Half preset renders at half the composition dimensions', header.readUInt32BE(16) === Math.round(comp.width / 2) && header.readUInt32BE(20) === Math.round(comp.height / 2))

  // 2. A JPEG sequence.
  await exportAs('jpg', 'comp', async () => {
    h.step('a JPEG sequence has no transparency switch', (await kit.getByTestId('motion-export-dialog-field-background').count()) === 0)
    await kit.getByTestId('motion-export-dialog-field-sizePreset').selectOption('scale')
    await halfSize()
  })
  const jpegs = (await files(`${comp.name}/`)).filter(([path]) => path.endsWith('.jpg'))
  h.step('one JPEG per frame', jpegs.length === frames && jpegs.every(([, bytes]) => bytes[0] === 0xff && bytes[1] === 0xd8), String(jpegs.length))

  // 3. The sound alone.
  await exportAs('wav', 'comp', async () => {
    h.step('WAV asks no picture size or frame rate', (await kit.getByTestId('motion-export-dialog-field-scale').count()) === 0 && (await kit.getByTestId('motion-export-dialog-field-fps').count()) === 0)
  })
  const wav = await files(`${comp.name}.wav`)
  h.step('WAV writes the sound beside the project', wav.length === 1 && String.fromCharCode(...wav[0][1].slice(0, 4)) === 'RIFF', JSON.stringify(wav.map(([path]) => path)))

  // 4. The current frame as one PNG.
  const before = (await files('')).length
  await exportAs('png', 'frame')
  await h.until(async () => (await files('')).length === before + 1)
  const frame = (await files('')).find(([path]) => path.startsWith(`${comp.name} `) && path.endsWith('.png'))
  h.step('the current frame is saved as a PNG', frame != null && String.fromCharCode(...frame[1].slice(1, 4)) === 'PNG', frame?.[0])

  // A typed stem reaches the host on every frame, with the engine's original five-digit suffix.
  const firstRequest = await page.evaluate(() => window.devHost.exportNames.length)
  await exportAs('png', 'comp', async () => {
    await kit.getByTestId('motion-export-dialog-file-name').fill('Proof.v2')
    await kit.getByTestId('motion-export-dialog-field-sizePreset').selectOption('quarter')
    const fps = kit.getByTestId('motion-export-dialog-field-fps-input')
    await fps.fill('1')
    await fps.press('Tab')
  })
  const requested = await page.evaluate(start => window.devHost.exportNames.slice(start), firstRequest)
  h.step('the host receives each numbered PNG with the typed stem', requested.length === Math.round(secs(comp.duration)) && requested.length > 1 && requested.every((name, i) => name === `Proof.v2_${String(i).padStart(5, '0')}.png`), JSON.stringify(requested))
  const sequence = await files(`Proof.v2-${comp.name}/`)
  h.step('the renamed sequence has a folder of its own', sequence.length === requested.length && sequence.every(([path], i) => path.endsWith(`/${requested[i]}`)), sequence.map(([path]) => path).join(' '))

  // 5. A Render Queue job writes a PNG sequence (five frames, a quarter of the size).
  await h.setUp([{ command: 'renderQueue.add', params: { comp: comp.id, timeSpan: 'custom', start: 0, end: ticks(5 / comp.frameRate), format: 'gif', output: 'x.gif' } }])
  const job = (await h.query('renderQueue.list', {})).items[0]
  await kit.getByTestId('motion-menu-File').click()
  await kit.locator('[role=menu] [data-testid="motion-control-render-queue"]').first().click()
  await kit.getByTestId('motion-queue-panel').waitFor()
  await kit.getByTestId(`motion-queue-item-${job.id}-settings`).click()
  await kit.getByTestId('motion-job-dialog').waitFor()
  await kit.getByTestId('motion-job-format').selectOption('pngSequence')
  h.step('the job’s PNG keeps transparency', (await kit.getByTestId('motion-job-alpha').count()) === 1)
  await kit.getByTestId('motion-job-size').selectOption('quarter')
  await kit.getByTestId('motion-job-name').fill('镜头')
  await kit.getByTestId('motion-job-folder').fill('队列')
  await kit.getByTestId('motion-job-dialog-ok').click()
  await h.until(async () => (await h.query('renderQueue.list', {})).items[0]?.output?.format === 'pngSequence')
  h.step('the job is a PNG sequence named with the frame number', (await h.query('renderQueue.list', {})).items[0]?.output?.output === '队列/镜头_[#####].png', (await h.query('renderQueue.list', {})).items[0]?.output?.output)
  await kit.getByTestId('motion-queue-render').click()
  const status = kit.getByTestId(`motion-queue-item-${job.id}-status`)
  await h.until(async () => (await status.count()) === 1 && (await status.getAttribute('data-state')) === 'done', 600)
  pngs = await files('队列/')
  h.step('Render writes a PNG per frame into its folder', pngs.length === 5 && pngs[4][0] === '队列/镜头_00004.png', pngs.map(([path]) => path).join(' '))
  h.step('and the job says how many files', (await status.textContent()).includes('5 个文件'), await status.textContent())
} catch (error) {
  h.crashed(error)
} finally {
  await h.finish()
}
