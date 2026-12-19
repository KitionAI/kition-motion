// What the browser scripts share: the development host served by Vite, a browser, the editor's
// frame, PASS/FAIL steps, waiting for the engine's answers, the editor's own commands run as the
// host runs them for the person (to set a scene up and read the project: never what a step checks).
// A script:
//   const h = await start(process.argv[2] ?? 'chromium')
//   try { await h.open(); …; h.step('name', ok, detail) } catch (error) { h.crashed(error) } finally { await h.finish() }
import { crc32, deflateSync, inflateRawSync } from 'node:zlib'
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'
import { delayEngineReplies } from './slowEngine.mjs'

/**
 * The browser for `which`. WebKit on Linux (the CI runners: no GPU, Mesa's llvmpipe) paints with
 * Skia on the CPU: its GPU painting threads there died now and then inside WebKit, not in the page
 * (a Skia shader that failed to compile, "trap invalid opcode in libWPEWebKit", an llvmpipe or
 * SkiaGPUWorker segfault), which closed the page under the test. The switches, each one read by
 * the WPE build Playwright runs there (the names are in its libWPEWebKit; checked for build 2272):
 * `WEBKIT_SKIA_ENABLE_CPU_RENDERING=1` paints the page's tiles on the CPU,
 * `WEBKIT_SKIA_GPU_PAINTING_THREADS=0` starts no GPU painting thread, and
 * `WEBKIT_WEBGL_DISABLE_GBM=1` keeps WebGL off the GPU buffers; `LIBGL_ALWAYS_SOFTWARE=1` (Mesa's
 * own) has whatever still opens OpenGL use Mesa's software path. Even so a web process died once
 * compiling a Skia shader ("Unable to load module sksl_frag") during the first load, so `open`
 * tries a fresh page once when that happens (a `RETRY` line). `KIT_WEBKIT_GPU=1` keeps the GPU path.
 */
export function launchBrowser(which) {
  if (which !== 'webkit') return chromium.launch()
  const cpu = process.platform === 'linux' && process.env.KIT_WEBKIT_GPU !== '1'
  const env = { WEBKIT_SKIA_ENABLE_CPU_RENDERING: '1', WEBKIT_SKIA_GPU_PAINTING_THREADS: '0', WEBKIT_WEBGL_DISABLE_GBM: '1', LIBGL_ALWAYS_SOFTWARE: '1' }
  return webkit.launch(cpu ? { env: { ...process.env, ...env } } : {})
}

/** Whether an error means the page's browser process went away (it crashed) rather than a failed check. */
export const browserGone = (error) => /crash|Target (page|closed)|has been closed|Page closed|document was closed|Browser closed/i.test(String(error?.message ?? error))

/** A solid-colour PNG, `width` × `height`, made here (no file from anywhere else). */
export function png(width, height, [r, g, b]) {
  const crcTable = Array.from({ length: 256 }, (_, n) => {
    let c = n
    for (let k = 0; k < 8; k += 1) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1
    return c >>> 0
  })
  const crc = (bytes) => {
    let c = 0xffffffff
    for (const byte of bytes) c = crcTable[(c ^ byte) & 255] ^ (c >>> 8)
    return (c ^ 0xffffffff) >>> 0
  }
  const chunk = (type, data) => {
    const out = Buffer.alloc(12 + data.length)
    out.writeUInt32BE(data.length, 0)
    out.write(type, 4, 'ascii')
    data.copy(out, 8)
    out.writeUInt32BE(crc(out.subarray(4, 8 + data.length)), 8 + data.length)
    return out
  }
  const header = Buffer.alloc(13)
  header.writeUInt32BE(width, 0)
  header.writeUInt32BE(height, 4)
  header[8] = 8
  header[9] = 2
  const rows = Buffer.alloc((width * 3 + 1) * height)
  for (let y = 0; y < height; y += 1) for (let x = 0; x < width; x += 1) rows.set([r, g, b], y * (width * 3 + 1) + 1 + x * 3)
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', header), chunk('IDAT', deflateSync(rows)), chunk('IEND', Buffer.alloc(0))])
}

/** A mono 16-bit WAV of a 440 Hz tone, `seconds` long. */
export function toneWav(seconds = 1, rate = 48000) {
  const frames = Math.round(seconds * rate)
  const out = Buffer.alloc(44 + frames * 2)
  out.write('RIFF', 0, 'ascii')
  out.writeUInt32LE(36 + frames * 2, 4)
  out.write('WAVEfmt ', 8, 'ascii')
  out.writeUInt32LE(16, 16)
  out.writeUInt16LE(1, 20)
  out.writeUInt16LE(1, 22)
  out.writeUInt32LE(rate, 24)
  out.writeUInt32LE(rate * 2, 28)
  out.writeUInt16LE(2, 32)
  out.writeUInt16LE(16, 34)
  out.write('data', 36, 'ascii')
  out.writeUInt32LE(frames * 2, 40)
  for (let i = 0; i < frames; i += 1) out.writeInt16LE(Math.round(Math.sin((2 * Math.PI * 440 * i) / rate) * 12000), 44 + i * 2)
  return out
}

/** `HH:MM:SS.mmm`, for the lines that say which step a run had reached. */
/** Shows or hides the Project panel: View ▸ Project Panel (the top bar has no Project button). */
export async function toggleProjectPanel(kit) {
  await kit.getByTestId('motion-menu-View').click()
  await kit.locator('[role=menu] [data-testid="motion-control-project-panel"]').first().click()
}

/** Opens the export dialog the way a person does: File ▸ Export ▸ More Export Options… (the top bar has no Export button). */
export async function openExportDialog(kit) {
  const menu = kit.getByTestId('motion-menu-File')
  await ((await menu.count()) ? menu : kit.getByTestId('ribbon-tab-File')).click()
  await kit.getByTestId('motion-file-export-menu').hover()
  await kit.getByTestId('motion-file-export-more').click()
}

export const clock = () => new Date().toISOString().slice(11, 23)

/** Ticks in a second: the engine takes and answers every time as ticks (`kdm.Tick`). */
export const TICKS_PER_SECOND = 254_016_000_000

/** A time the engine answered (ticks), in seconds. */
export const secs = (ticks) => (typeof ticks === 'number' ? ticks / TICKS_PER_SECOND : NaN)

/** Seconds as the nearest tick: how a test gives the engine a time. */
export const ticks = (seconds) => Math.round(seconds * TICKS_PER_SECOND)

/** The text of `content.json` (the project's KDM content) in a `.kmotion` file's bytes, or null. */
export function kmotionContent(bytes) {
  const data = Buffer.from(bytes)
  for (let at = 0; at + 30 <= data.length && data.readUInt32LE(at) === 0x04034b50;) {
    const method = data.readUInt16LE(at + 8)
    const size = data.readUInt32LE(at + 18)
    const name = data.toString('utf8', at + 30, at + 30 + data.readUInt16LE(at + 26))
    const start = at + 30 + data.readUInt16LE(at + 26) + data.readUInt16LE(at + 28)
    const body = data.subarray(start, start + size)
    if (name === 'content.json') return (method === 8 ? inflateRawSync(body) : body).toString('utf8')
    at = start + size
  }
  return null
}

/** The entries of a `.kmotion` file's bytes, by name, in order. */
function kmotionEntries(bytes) {
  const data = Buffer.from(bytes)
  const entries = []
  for (let at = 0; at + 30 <= data.length && data.readUInt32LE(at) === 0x04034b50;) {
    const method = data.readUInt16LE(at + 8)
    const size = data.readUInt32LE(at + 18)
    const nameLength = data.readUInt16LE(at + 26)
    const name = data.toString('utf8', at + 30, at + 30 + nameLength)
    const start = at + 30 + nameLength + data.readUInt16LE(at + 28)
    const body = data.subarray(start, start + size)
    entries.push([name, method === 8 ? inflateRawSync(body) : Buffer.from(body)])
    at = start + size
  }
  return entries
}

/**
 * A `.kmotion` file's bytes with `content.json` replaced by `content` (text), every other entry
 * kept: what another program that edits the project's content writes. Entries are stored.
 */
export function kmotionWithContent(bytes, content) {
  const entries = kmotionEntries(bytes).map(([name, body]) => [name, name === 'content.json' ? Buffer.from(content, 'utf8') : body])
  const local = []
  const central = []
  let offset = 0
  for (const [name, body] of entries) {
    const nameBytes = Buffer.from(name, 'utf8')
    const header = Buffer.alloc(30)
    header.writeUInt32LE(0x04034b50, 0)
    header.writeUInt16LE(20, 4)
    header.writeUInt32LE(crc32(body) >>> 0, 14)
    header.writeUInt32LE(body.length, 18)
    header.writeUInt32LE(body.length, 22)
    header.writeUInt16LE(nameBytes.length, 26)
    const record = Buffer.alloc(46)
    record.writeUInt32LE(0x02014b50, 0)
    record.writeUInt16LE(20, 4)
    record.writeUInt16LE(20, 6)
    record.writeUInt32LE(crc32(body) >>> 0, 16)
    record.writeUInt32LE(body.length, 20)
    record.writeUInt32LE(body.length, 24)
    record.writeUInt16LE(nameBytes.length, 28)
    record.writeUInt32LE(offset, 42)
    local.push(header, nameBytes, body)
    central.push(record, nameBytes)
    offset += header.length + nameBytes.length + body.length
  }
  const directory = Buffer.concat(central)
  const end = Buffer.alloc(22)
  end.writeUInt32LE(0x06054b50, 0)
  end.writeUInt16LE(entries.length, 8)
  end.writeUInt16LE(entries.length, 10)
  end.writeUInt32LE(directory.length, 12)
  end.writeUInt32LE(offset, 16)
  return Buffer.concat([...local, directory, end])
}

export async function start(which) {
  const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1', watch: null }, logLevel: 'error' })
  await server.listen()
  const origin = `http://127.0.0.1:${server.httpServer.address().port}`
  let browser = await launchBrowser(which)
  const errors = []
  let failures = 0
  let page
  let kit
  /** A fresh context and page (on a new browser when the old one went away). */
  async function fresh() {
    if (!browser.isConnected()) browser = await launchBrowser(which)
    const context = await browser.newContext({ viewport: { width: 1440, height: 900 } })
    await delayEngineReplies(context)
    page = await context.newPage()
    // `CPU_THROTTLE=4` (Chromium): the page runs that many times slower, as on a busy CI runner; to
    // reproduce races that only show there.
    if (which === 'chromium' && Number(process.env.CPU_THROTTLE) > 1) {
      const cdp = await context.newCDPSession(page)
      await cdp.send('Emulation.setCPUThrottlingRate', { rate: Number(process.env.CPU_THROTTLE) })
      console.log(`(CPU throttled ${Number(process.env.CPU_THROTTLE)}×)`)
    }
    page.on('pageerror', (error) => errors.push(error.message))
    kit = page.frameLocator('#kit')
  }
  await fresh()
  /** Stands for the current page (or the frame's locator) in the scripts, also after `open` moved to a fresh one. */
  const current = (get) =>
    new Proxy(
      {},
      {
        get(_, key) {
          const target = get()
          const value = target[key]
          return typeof value === 'function' ? value.bind(target) : value
        },
        // `instanceof Page` (newCDPSession(page)) answers as for the page itself.
        getPrototypeOf: () => Object.getPrototypeOf(get()),
      },
    )
  let opened = false
  const h = {
    which,
    page: current(() => page),
    kit: current(() => kit),
    primary: 'Meta',
    step(name, ok, detail = '') {
      if (!ok) failures += 1
      console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ` - ${detail}` : ''}`)
    },
    /** Waits (up to `tries` × 100 ms) until `check` answers true; answers whether it did. */
    async until(check, tries = 50) {
      for (let i = 0; i < tries; i += 1) {
        if (await check().catch(() => false)) return true
        await page.waitForTimeout(100)
      }
      return false
    },
    async details() {
      return (await page.evaluate(async () => window.devHost.connection().ai.inspect({ origin: 'system' }))).details
    },
    async layers() {
      return (await h.details()).info.layers
    },
    async layer(id) {
      return (await h.layers()).find((each) => each.id === id)
    },
    /**
     * Runs one of the editor's own commands as the host does on the person's behalf (`ai/run` with
     * origin "system", Kit UI protocol 2.7: no undo step) and answers its result: a read of the
     * project, or a write that sets a scene up. An agent runs only the commands Kition offers it, in
     * its own forms; these are the person's commands, which the agent no longer runs.
     */
    async query(command, params) {
      return (await h.setUp([{ command, params }])).completed[0].result
    },
    /** Runs the editor's own commands as the host does for the person (see `query`): to set a scene up quickly, never what a step checks. */
    async setUp(steps) {
      return page.evaluate(async (list) => window.devHost.connection().ai.run(list, false, { origin: 'system' }), steps)
    },
    /** Puts a file in the host's workspace (where the engine reads footage and the picker finds it). */
    async putFile(name, bytes) {
      await page.evaluate(([path, data]) => window.devHost.files.set(path, { bytes: new Uint8Array(data).buffer, version: 1 }), [name, [...bytes]])
    },
    /** The project's items (`project.summary`). */
    async items() {
      return (await h.query('project.summary', {})).items
    },
    /** Opens the sample afresh; `query` adds the development host's switches (`&kdm-state=1`). */
    async open(query = '') {
      const load = async () => {
        await page.goto(`${origin}/dev.html?locale=zh-CN${query}`)
        await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 60000 })
        await kit.getByTestId('motion-timeline').waitFor()
      }
      try {
        await load()
      } catch (error) {
        // WebKit's web process dying during the first load (see launchBrowser): once more on a fresh page.
        if (opened || which !== 'webkit' || !browserGone(error)) throw error
        console.log(`RETRY ${clock()} open: the page's browser process went away during the first load (${String(error?.message ?? error).split('\n')[0]}); once more on a fresh page`)
        await page.context().close().catch(() => {})
        await fresh()
        await load()
      }
      opened = true
      await page.waitForTimeout(500)
      h.primary = (await page.evaluate(() => /Mac|iPhone|iPad/i.test(navigator.platform))) ? 'Meta' : 'Control'
    },
    async focusEditor() {
      await kit.locator('.kui-app').focus()
    },
    /** Shows or hides the Project panel (View ▸ Project Panel). */
    async toggleProjectPanel() {
      await toggleProjectPanel(kit)
    },
    /** Turns the editor's autosave off for the pages opened after it (a test that counts the host's saved versions). */
    async autosaveOff() {
      await page.addInitScript(() => window.localStorage.setItem('kit.motion.autosave', 'off'))
    },
    async undo() {
      await h.focusEditor()
      await page.keyboard.press(`${h.primary}+KeyZ`)
    },
    /** A press at `from`, moved in small steps to `to` (page points), released. */
    async drag(from, to, steps = 10) {
      await page.mouse.move(from.x, from.y)
      await page.mouse.down()
      for (let i = 1; i <= steps; i += 1) {
        await page.mouse.move(from.x + ((to.x - from.x) * i) / steps, from.y + ((to.y - from.y) * i) / steps)
        await page.waitForTimeout(16)
      }
      await page.mouse.up()
    },
    /** The centre of an element on the page, or null when it is not there. */
    async centre(locator) {
      const box = await locator.boundingBox().catch(() => null)
      return box ? { x: box.x + box.width / 2, y: box.y + box.height / 2 } : null
    },
    /** A composition point on the page, from the canvas's view. */
    async at(cx, cy) {
      const [zoom, x, y] = (await kit.getByTestId('motion-workspace').getAttribute('data-view')).split(' ').map(Number)
      const surface = await kit.getByTestId('kit-canvas-surface').boundingBox()
      return { x: surface.x + (cx - x) * zoom, y: surface.y + (cy - y) * zoom }
    },
    /** The colour the canvas shows at a composition point, [r, g, b]. */
    async rgb(cx, cy) {
      const p = await h.at(cx, cy)
      const shot = await page.screenshot({ clip: { x: Math.round(p.x), y: Math.round(p.y), width: 1, height: 1 } })
      return page.evaluate(async (data) => {
        const image = await createImageBitmap(await (await fetch(`data:image/png;base64,${data}`)).blob())
        const canvas = new OffscreenCanvas(1, 1)
        const context = canvas.getContext('2d')
        context.drawImage(image, 0, 0)
        return [...context.getImageData(0, 0, 1, 1).data.slice(0, 3)]
      }, shot.toString('base64'))
    },
    /** What the engine's frame cache reported last (the workspace's `data-preview`): frames kept, shown, rendered, found in the cache, and render milliseconds. */
    async cache() {
      const [cached, shown, rendered, hits, renderMs] = ((await kit.getByTestId('motion-workspace').getAttribute('data-preview')) ?? '').split(' ').map(Number)
      return { cached, shown, rendered, hits, renderMs }
    },
    crashed(error) {
      failures += 1
      console.log(`FAIL ran to the end - ${error instanceof Error ? (error.stack ?? error.message).split('\n').slice(0, 3).join(' ') : String(error)}`)
    },
    async finish() {
      h.step('no page errors', errors.length === 0, errors.slice(0, 8).join(' | '))
      await browser.close().catch(() => {})
      await server.close()
      console.log(failures ? `${failures} failed (${which})` : `all passed (${which})`)
      process.exit(failures ? 1 : 0)
    },
  }
  return h
}
