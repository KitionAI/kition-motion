// Render just after OK, while the panel still shows the previous output. Exercise both
// a single file and a sequence, and check the files the development host actually receives.
import { start } from './harness.mjs'

const h = await start(process.argv[2] ?? 'chromium')
const { page, kit } = h

// Delay only the panel's queue refresh after an output change. As in slowEngine.mjs,
// forward the original worker answers unchanged. Host reads and the render itself stay live.
function latePanel() {
  const Native = window.Worker
  window.Worker = class extends Native {
    constructor(...args) {
      super(...args)
      const pending = new Set()
      const replies = []
      let editing = false
      this.addEventListener('message', (event) => {
        if (!pending.delete(event.data?.id)) return
        event.stopImmediatePropagation()
        replies.push(new MessageEvent('message', { data: event.data, ports: [...event.ports] }))
      })
      const post = this.postMessage.bind(this)
      this.postMessage = (message, ...rest) => {
        const request = message?.request
        if (request?.command === 'renderQueue.setOutputModule') editing = true
        if (editing && request?.command === 'renderQueue.list' && !request.origin) pending.add(message.id)
        if (editing && request?.method === 'invoke' && request.name.startsWith('renderSnapshot')) {
          editing = false
          pending.clear()
          for (const reply of replies.splice(0)) this.dispatchEvent(reply)
        }
        return post(message, ...rest)
      }
    }
  }
}

try {
  await page.addInitScript(latePanel)
  await h.open()
  await kit.getByTestId('motion-menu-File').click()
  await kit.locator('[role=menu] [data-testid="motion-control-add-to-render-queue"]').first().click()
  await kit.getByTestId('motion-queue-panel').waitFor()
  const read = async () => (await h.query('renderQueue.list', {})).items[0]
  const id = (await read()).id
  const row = (part) => kit.getByTestId(`motion-queue-item-${id}-${part}`)
  const field = (name) => kit.getByTestId(`motion-job-${name}`)
  const written = () => page.evaluate(() => [...window.devHost.files.keys()])

  for (const [format, folder, name] of [['gif', 'movies', 'short'], ['pngSequence', 'stills', 'frame']]) {
    await row('settings').click()
    await field('span').selectOption('custom')
    await field('start').fill('0:00:00:00')
    await field('end').fill('0:00:00:03')
    await field('format').selectOption(format)
    await field('size').selectOption('quarter')
    await field('name').fill(name)
    await field('folder').fill(folder)
    await field('dialog-ok').click()
    await field('dialog').waitFor({ state: 'detached' })

    const saved = (await read()).output.output
    const old = await row('folder').getAttribute('data-folder')
    h.step(`${format}: the new destination is saved before the row refreshes`, saved.startsWith(`${folder}/${name}`) && old !== folder, saved)
    const before = await written()
    await kit.getByTestId('motion-queue-render').click()
    await h.until(async () => (await row('folder').getAttribute('data-folder')) === folder)
    await h.until(async () => !(await kit.getByTestId('motion-queue-panel').getAttribute('data-rendering')) &&
      ['done', 'failed'].includes(await row('status').getAttribute('data-state')), 300)
    const files = (await written()).filter(path => !before.includes(path) && /\.(gif|png)$/.test(path))
    const correct = format === 'gif'
      ? files.length === 1 && files[0] === 'movies/short.gif'
      : files.length === 3 && files.every(path => /^stills\/frame_\d+\.png$/.test(path))
    h.step(`${format}: only the new destination receives output`, correct, files.join(', '))
  }

  // A saved pattern can outlive a composition rename. Separators belong to the name,
  // and neither dollar sequences nor a literal [compName] are replacements themselves.
  await h.setUp([
    { command: 'project.rename', params: { id: (await read()).comp, name: "Main/Title\\Take:? $& $' $$ [compName] #1" } },
    { command: 'renderQueue.setOutputModule', params: { id, format: 'gif', output: 'renders/[compName].[fileExtension]' } },
  ])
  const expected = "renders/Main_Title_Take__ $& $' $$ [compName] #1.gif"
  const { outputPath } = await read()
  h.step('the engine resolves the composition to a single filename', outputPath?.endsWith(`/${expected}`), outputPath)
  const before = await written()
  await kit.getByTestId('motion-queue-render').click()
  await h.until(async () => !(await kit.getByTestId('motion-queue-panel').getAttribute('data-rendering')) &&
    ((await written()).some(path => !before.includes(path) && path.endsWith('.gif')) || (await row('status').getAttribute('data-state')) === 'failed'), 300)
  const files = (await written()).filter(path => !before.includes(path) && path.endsWith('.gif'))
  h.step('the host receives the engine’s filename in the saved folder', files.length === 1 && files[0] === expected, files.join(', '))

  // A short padding field can grow beyond its width. Check both the host order and
  // the first filename the panel shows, with a numeric suffix after the frame field.
  const ticks = seconds => Math.round(seconds * 254016000000)
  await h.setUp([
    { command: 'renderQueue.setRenderSettings', params: { id, timeSpan: 'custom', start: ticks(0.3), end: ticks(0.4), frameRate: 30 } },
    { command: 'renderQueue.setOutputModule', params: { id, format: 'pngSequence', output: 'counts/Shot_[#]_take2.png' } },
    { command: 'renderQueue.setLog', params: { id, log: 'plusPerFrameInfo' } },
  ])
  const sequence = async () => (await written()).filter(path => path.startsWith('counts/'))
  await kit.getByTestId('motion-queue-render').click()
  await h.until(async () => !(await kit.getByTestId('motion-queue-panel').getAttribute('data-rendering')) &&
    ((await sequence()).length === 3 || (await row('status').getAttribute('data-state')) === 'failed'), 300)
  const frames = await sequence()
  const wanted = [9, 10, 11].map(n => `counts/Shot_${n}_take2.png`)
  h.step('the host receives only the scheduled frames in order', frames.length === wanted.length && frames.every((f, i) => f === wanted[i]), frames.join(', '))
  const status = await row('status').innerText()
  h.step('the first file shown is frame 9', status.includes('Shot_9_take2.png'), status)
} catch (error) {
  h.crashed(error)
} finally {
  await h.finish()
}
