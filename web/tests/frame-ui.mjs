// The editor's frame, menus and tools as the frame redesign asks (M-UI1..7), through the development
// host in Chinese, 1280 px wide: the top bar's save state, Ask Agent and More, without Export, Undo,
// Redo or a Project button; no timing readout in the status bar; tools that each have their own icon
// and say their name and key; an icon on every menu row, and different icons on the rows of a menu
// and of a submenu (but the submenus that pick one value of a list: Label, Resolution, 3D View, an
// Effect category's effects, File's export formats); no English left in the Chinese menus but format
// and effect names; File's New Folder beside the host's New and one Export ▸; an edit that saves
// itself; Classic keeping every menu tab's ribbon at 1280 px, with Undo drawn once; no focus ring on
// the canvas when the editor focuses it.
// node tests/frame-ui.mjs [chromium|webkit]
import { launchBrowser } from './harness.mjs'
import { createServer } from 'vite'

const which = process.argv[2] ?? 'chromium'
const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const origin = `http://127.0.0.1:${server.httpServer.address().port}`
const browser = await launchBrowser(which)
const page = await browser.newPage({ viewport: { width: 1280, height: 860 } })
const errors = []
let failures = 0
page.on('pageerror', (error) => errors.push(error.message))
const step = (name, ok, detail = '') => {
  if (!ok) failures += 1
  console.log(`${ok ? 'PASS' : 'FAIL'} ${which} ${name}${detail ? ` - ${detail}` : ''}`)
}
const until = async (check, tries = 60) => {
  for (let i = 0; i < tries; i += 1) {
    if (await check().catch(() => false)) return true
    await page.waitForTimeout(100)
  }
  return false
}
const kit = page.frameLocator('#kit')
const MENUS = ['File', 'Edit', 'Composition', 'Layer', 'Effect', 'Animation', 'View']
/** Submenus whose rows pick one value of a list: they share a mark (the SDK's format rows too). */
const isList = (id) => ['menu:File/Export', 'menu:Layer/Label', 'menu:View/Resolution', 'menu:View/3D View'].includes(id ?? '') || (id ?? '').startsWith('menu:Effect/')
/** English a Chinese menu keeps: format, colour-space and effect names. */
const NAMES = /^(?:MP4|H|264|WebM|VP9|GIF|PNG|JPEG|WAV|JSON|Lottie|dotLottie|lottie|Alpha|CDL|Cineon|Cryptomatte|EXtractoR|IDentifier|ID|HDR|HLS|RGB|LUT|OCIO|VR|II)$/
/** A menu's own rows (a submenu's row sits in a wrapper), not its submenus' rows. */
const ROWS = ':scope > [role="menuitem"], :scope > [role="menuitemradio"], :scope > [role="menuitemcheckbox"], :scope > :not([role="menu"]) > [role="menuitem"]'
/** The drawn icon of a button or menu row: its first svg's markup. */
const iconOf = (locator) => locator.evaluate((element) => element.querySelector('svg')?.innerHTML ?? '')
const closeMenus = async () => {
  for (let i = 0; i < 4; i += 1) await page.keyboard.press('Escape')
  await page.waitForTimeout(150)
}
const open = async (modes) => {
  await page.goto(`${origin}/dev.html?locale=zh-CN&modes=${modes}&file-services=1`)
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 90000 })
  await kit.getByTestId('motion-timeline').waitFor({ timeout: 60000 })
  await page.waitForTimeout(800)
}

/** Every row of the open menu at `depth` and of its submenus: no row without an icon, and no two rows of one menu alike. */
async function readMenu(depth, path, list, bare, same, english) {
  const menu = kit.locator('[role="menu"]').nth(depth)
  await menu.waitFor({ timeout: 3000 })
  const seen = new Map()
  let rows = 0
  for (const row of await menu.locator(ROWS).all()) {
    if (!(await row.isVisible())) continue
    rows += 1
    const name = (await row.innerText()).split('\n')[0].trim()
    const icon = await iconOf(row)
    const id = await row.getAttribute('data-kit-ui-id')
    if (!icon) bare.push(`${path}: ${name}`)
    // A checked row shows its check mark, not its icon.
    else if (!list && (await row.getAttribute('aria-checked')) !== 'true') {
      if (seen.has(icon)) same.push(`${path}: ${seen.get(icon)} = ${name}`)
      else seen.set(icon, name)
    }
    for (const word of name.match(/\b[A-Za-z][A-Za-z0-9]*/g) ?? []) if (!NAMES.test(word)) english.push(`${path}: ${name}`)
    if ((await row.getAttribute('aria-haspopup')) === 'menu') {
      await row.hover()
      await page.waitForTimeout(200)
      rows += await readMenu(depth + 1, `${path}/${name}`, isList(id), bare, same, english)
      await row.hover()
    }
  }
  return rows
}

try {
  await open('menus,classic')

  // M-UI1: the top bar's right side is the save state, Ask Agent and More; no Export, Undo, Redo or Project there.
  const top = kit.locator('.kui-frame-top')
  step('the top bar says Saved', (await kit.getByTestId('motion-save-state').getAttribute('data-state')) === 'saved')
  step('the top bar has Ask Agent and More', (await kit.getByTestId('motion-ask-agent').count()) === 1 && (await kit.getByTestId('motion-more').count()) === 1)
  step('no Export, Undo, Redo or Project button in the top bar', (await top.locator('[data-testid="motion-export"], [data-testid="motion-undo"], [data-testid="motion-redo"], [data-testid="motion-project-toggle"]').count()) === 0)
  step('Ask Agent keeps the shared wording', ((await kit.getByTestId('motion-ask-agent').innerText()).trim()) === '询问 Agent', await kit.getByTestId('motion-ask-agent').innerText())
  // No timing readout in the status bar.
  const statusText = (await kit.locator('.kui-status-bar').first().innerText()).replace(/\s+/g, ' ')
  step('no timing readout in the status bar', !/毫秒|ms\b/.test(statusText), statusText)

  // M-UI2: the canvas draws no focus ring when the editor focuses it (it does after a click or a key).
  const ring = await kit.locator('.kui-canvas, [data-testid="motion-canvas"]').first().evaluate((element) => {
    const target = element.matches('[tabindex]') ? element : element.querySelector('[tabindex]') ?? element
    target.focus()
    const style = getComputedStyle(target)
    return `${style.outlineStyle} ${style.outlineWidth} ${style.boxShadow}`
  })
  step('a canvas focused by the editor draws no ring', /^(none|\S+ 0px) /.test(ring) && /none$/.test(ring), ring)

  // M-UI3: every tool has an icon of its own, and names itself and its key.
  const tools = new Map()
  for (const button of await kit.locator('.kui-tool-slot > button').all()) {
    tools.set(await button.getAttribute('data-testid'), { icon: await iconOf(button), label: await button.getAttribute('aria-label') })
  }
  const byIcon = new Map()
  for (const [id, { icon }] of tools) byIcon.set(icon, [...(byIcon.get(icon) ?? []), id])
  const shared = [...byIcon.values()].filter((ids) => ids.length > 1)
  step('every tool has its own icon', tools.size >= 7 && shared.length === 0, `${tools.size} tools; shared: ${JSON.stringify(shared)}`)
  const selection = tools.get('motion-tool-selection')?.label ?? ''
  step('a tool names itself and its key', /^选取工具 \(V\)$/.test(selection), selection)

  // M-UI4, M-UI5: every row of every menu has an icon; the rows of a menu differ; no English but
  // names. A layer is selected, so the menus show their layer rows and the effects.
  await kit.getByText('Shape Layer 1', { exact: true }).first().click()
  await page.waitForTimeout(400)
  const bare = []
  const same = []
  const english = []
  let read = 0
  for (const menu of MENUS) {
    await kit.getByTestId(`motion-menu-${menu}`).click()
    await kit.locator('[role="menu"]').first().locator('[role="menuitem"]').first().waitFor()
    read += await readMenu(0, menu, false, bare, same, english)
    await closeMenus()
  }
  step('the menus are read', read > 300, `${read} rows`)
  step('every menu row has an icon', bare.length === 0, bare.join(', '))
  step('the rows of a menu and of a submenu have different icons', same.length === 0, same.join(', '))
  step('no English in the Chinese menus but names', english.length === 0, english.join(', '))

  // M-UI6: File's own New Folder is a row of its own name beside the host's New; Export ▸ is there once.
  await kit.getByTestId('motion-menu-File').click()
  const fileMenu = kit.locator('[role="menu"]').first()
  await fileMenu.locator('[role="menuitem"]').first().waitFor()
  const fileRows = (await fileMenu.locator(ROWS).allInnerTexts()).map((text) => text.split('\n')[0].trim())
  step('File has one Export submenu', fileRows.filter((text) => text === '导出').length === 1, JSON.stringify(fileRows))
  step('File › New Folder and no second New', fileRows.includes('新建文件夹') && fileRows.filter((text) => text === '新建').length === 1, JSON.stringify(fileRows))
  await closeMenus()

  // M-UI7: an edit saves itself; the top bar says Saved again and offers no Save button.
  const version = () => page.evaluate(() => window.devHost.files.get('Sample.kmotion')?.version ?? 0)
  const before = await version()
  await page.evaluate(() => window.devHost.connection().ai.run([{ command: 'layer.add', params: { comp: 'comp:1', kind: 'null' } }], false, { times: 'seconds' }))
  step('an edit saves without Save', await until(async () => (await version()) > before, 100), `version ${before} → ${await version()}`)
  step('and the top bar says Saved', await until(async () => (await kit.getByTestId('motion-save-state').getAttribute('data-state')) === 'saved', 60))
  step('no Save button left', await until(async () => (await kit.getByTestId('motion-save').count()) === 0, 60))

  // M-UI1: the Project panel opens from View ▸ Project Panel.
  const panelOpen = () => kit.locator('.motion-project-title').count()
  const wasOpen = await panelOpen()
  await kit.getByTestId('motion-menu-View').click()
  await kit.locator('[role=menu] [data-testid="motion-control-project-panel"]').first().click()
  step('View › Project Panel shows or hides the panel', await until(async () => ((await panelOpen()) > 0) !== (wasOpen > 0), 30))

  // Classic keeps every menu tab's ribbon at 1280 px, and draws Undo once.
  await open('classic,menus')
  const stepped = []
  for (const tab of ['home', ...MENUS]) {
    await kit.getByTestId(`ribbon-tab-${tab}`).click()
    await page.waitForTimeout(400)
    if ((await kit.locator('.kui-app').first().getAttribute('data-mode')) !== 'classic') {
      stepped.push(tab)
      break
    }
    const undos = await kit.locator('[data-kit-ui-id="command:edit.undo"], [data-kit-ui-id="action:undo"]').count()
    if (undos !== 1) step(`${tab}'s ribbon draws Undo once`, false, `${undos}`)
    await page.keyboard.press('Escape')
  }
  step('Classic keeps every menu tab\'s ribbon at 1280 px', stepped.length === 0, stepped.join(', '))
  step('no page errors', errors.length === 0, errors.join(' | '))
} catch (error) {
  failures += 1
  console.log(`FAIL ${which} ${error instanceof Error ? error.message.split('\n')[0] : String(error)}`)
} finally {
  await browser.close()
  await server.close()
}
process.exit(failures ? 1 : 0)
