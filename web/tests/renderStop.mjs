// Stop while the queue takes its snapshot, renders or writes to the host. Click the panel's button
// at a known message boundary, leaving the requests and replies unchanged.
import { start, ticks } from './harness.mjs'

const h = await start(process.argv[2] ?? 'chromium')
const { page, kit } = h

function stopDuringDelivery() {
  function stop(at) {
    if (window.stopAt !== at) return
    window.stopAt = null
    document.querySelector(`[data-testid="motion-queue-${window.stopButton}"]`).click()
  }
  const Native = window.Worker
  window.Worker = class extends Native {
    constructor(...args) {
      super(...args)
      const steps = new Set()
      this.addEventListener('message', ({ data }) => {
        if (steps.delete(data?.id) && data.ok && JSON.parse(data.value).finished) stop('last step')
      })
      const post = this.postMessage.bind(this)
      this.postMessage = (message, ...rest) => {
        const { request, id } = message
        if (request?.name === 'renderSnapshotItems' && window.stopAt === 'snapshot') {
          // Give React time to put the Stop buttons on screen before the first job.
          window.startSnapshot = () => post(message, ...rest)
          return
        }
        if (request?.name === 'exportStep') steps.add(id)
        post(message, ...rest)
        if (request?.name === 'takeFile') stop('take file')
      }
    }
  }
  const send = MessagePort.prototype.postMessage
  MessagePort.prototype.postMessage = function (message, ...rest) {
    send.call(this, message, ...rest)
    if (message?.method === 'host/write' && message.params.mode === 'export' && window.stopAt === 'host write') {
      if (window.stopWrite > 1) window.stopWrite--
      else stop('host write')
    }
  }
}

try {
  await page.addInitScript(stopDuringDelivery)
  await h.open()
  const settings = { comp: (await h.details()).comp.id, timeSpan: 'custom', start: 0, end: ticks(0.1), frameRate: 30 }
  await h.setUp([
    { command: 'renderQueue.add', params: { ...settings, format: 'pngSequence', output: 'frames/picture_[#].png' } },
    { command: 'renderQueue.add', params: { ...settings, format: 'gif', output: 'next/movie.gif' } },
  ])
  await kit.getByTestId('motion-menu-File').click()
  await kit.locator('[role=menu] [data-testid="motion-control-render-queue"]').first().click()
  const panel = kit.getByTestId('motion-queue-panel')
  await panel.waitFor()
  const [first, next] = (await h.query('renderQueue.list', {})).items
  const state = item => kit.getByTestId(`motion-queue-item-${item.id}`).getAttribute('data-state')
  const files = () => page.evaluate(() => [...window.devHost.files.keys()])
  for (const [at, button] of [['snapshot', 'stop'], ['last step', 'stop'], ['take file', 'stop-all'], ['host write', 'stop'], ['host write', 'stop-all'], ['retry', null]]) {
    const before = await files()
    await panel.evaluate((_, args) => { [window.stopAt, window.stopButton] = args }, [at, button])
    await kit.getByTestId('motion-queue-render').click()
    if (at === 'snapshot') {
      await h.until(() => panel.evaluate(() => !!window.startSnapshot), 300)
      await kit.getByTestId('motion-queue-stop').click()
      await panel.evaluate(() => {
        window.startSnapshot()
        delete window.startSnapshot
      })
    }
    await h.until(async () => !(await panel.getAttribute('data-rendering')) && ['done', 'failed', 'stopped'].includes(await state(first)), 300)
    const added = (await files()).filter(name => !before.includes(name))
    const frames = added.filter(name => name.startsWith('frames/'))
    const movies = added.filter(name => name.startsWith('next/'))
    const runNext = button !== 'stop-all'
    const count = at === 'host write' ? 1 : button ? 0 : 3
    h.step(`${at}: ${button ?? 'render'} delivers ${count} frame(s)`, await state(first) === (button ? 'stopped' : 'done') && frames.length === count, frames.join(', '))
    if (at === 'host write') {
      const status = await kit.getByTestId(`motion-queue-item-${first.id}-status`).innerText()
      h.step(`${button} shows the file already written`, frames.length === 1 && status.includes(frames[0]), status)
    }
    h.step(`${at}: the next job ${runNext ? 'runs' : 'waits'}`, await state(next) === (runNext ? 'done' : 'queued') && movies.length === Number(runNext), movies.join(', '))
  }

  // A refused frame must not hide the paths the host already returned. Run again
  // in the same folder so a saved path can differ from the requested name.
  await page.evaluate(() => {
    const files = window.devHost.files
    const set = files.set.bind(files)
    files.set = (path, entry) => {
      if (String(path).startsWith('frames/')) {
        window.frameWrites++
        if (window.frameWrites === window.refuseAt) throw new Error('disk full')
      }
      return set(path, entry)
    }
  })
  for (const [refused, button] of [[2, 'stop-all'], [3, 'stop'], [2, null], [1, null], [0, null]]) {
    const before = await files()
    await page.evaluate(n => {
      window.frameWrites = 0
      window.refuseAt = n
    }, refused)
    await panel.evaluate((_, [n, button]) => {
      window.stopAt = button ? 'host write' : null
      window.stopButton = button
      window.stopWrite = n
    }, [refused, button])
    await kit.getByTestId('motion-queue-render').click()
    const expected = refused ? 'failed' : 'done'
    await h.until(async () => !(await panel.getAttribute('data-rendering')) && await state(first) === expected, 300)
    const added = (await files()).filter(name => !before.includes(name))
    const frames = added.filter(name => name.startsWith('frames/'))
    const runNext = button !== 'stop-all'
    const label = refused ? `frame ${refused} refused${button ? ' during ' + button : ''}` : 'retry after refusal'
    const status = await kit.getByTestId(`motion-queue-item-${first.id}-status`).innerText()
    h.step(`${label} sends no extra frames`, await page.evaluate(() => window.frameWrites) === (refused || 3))
    h.step(`${label} keeps only completed writes`, await state(first) === expected && frames.length === (refused ? refused - 1 : 3), frames.join(', '))
    const path = frames.length ? status.includes(frames[0]) : !status.includes('frames/')
    const count = frames.length < 2 || status.includes(`${frames.length} 个文件`) || status.includes(`${frames.length} files`)
    h.step(`${label} reports what was saved`, path && count && /Failed|失败/.test(status) === !!refused, status)
    h.step(`${label}: the next job ${runNext ? 'runs' : 'waits'}`, await state(next) === (runNext ? 'done' : 'queued') && added.filter(name => name.startsWith('next/')).length === Number(runNext))
  }
} catch (error) {
  h.crashed(error)
} finally {
  await h.finish()
}
