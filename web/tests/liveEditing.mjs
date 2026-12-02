import assert from 'node:assert/strict'
import { start } from './harness.mjs'

const h = await start(process.argv[2] ?? 'chromium')
const { kit, page } = h
const ada = { principal: 'ada', name: 'Ada', color: '#bd4776' }
const version = () => page.evaluate(async () => Array.from(new Uint8Array(await window.devHost.connection().replica.version())))
const messages = () => kit.locator('body').evaluate(() => window.motionMessages)
async function peers(selection, caret, scope) {
  await page.evaluate(({ ada, selection, caret, scope }) => window.devHost.setPeers(
    [{ ...ada, selection, caret }], scope ? [{ scope, holder: { principalId: ada.principal, name: ada.name, color: ada.color, self: false } }] : []
  ), { ada, selection, caret, scope })
}
async function picture(kind, theme) {
  const mark = kit.locator('[data-mark="' + kind + '"]').first()
  const target = kind === 'caret' ? mark.locator('.kui-collaborator-flag') : mark
  if (kind === 'caret') assert.equal(await target.textContent(), ada.name)
  const png = await target.screenshot({ path: 'test-results/motion.collab.live/' + h.which + '-' + theme + '-' + kind + '.png' })
  assert(await page.evaluate(async bytes => {
    const img = new Image()
    img.src = 'data:image/png;base64,' + bytes
    await img.decode()
    const canvas = document.createElement('canvas')
    canvas.width = img.width
    canvas.height = img.height
    const ctx = canvas.getContext('2d')
    ctx.drawImage(img, 0, 0)
    const pixels = ctx.getImageData(0, 0, img.width, img.height).data
    let count = 0
    for (let i = 0; i < pixels.length; i += 4) if (pixels[i] === 189 && pixels[i + 1] === 71 && pixels[i + 2] === 118) count++
    return count >= 4
  }, png.toString('base64')), kind + ' paints the assigned colour in ' + theme)
}
try {
  await page.context().addInitScript(() => {
    window.motionMessages = []
    const post = MessagePort.prototype.postMessage
    MessagePort.prototype.postMessage = function(message, ...rest) {
      if (['replica/changed','host/notify','host/leaseAcquire','host/leaseRelease'].includes(message?.method)) window.motionMessages.push(message)
      return post.call(this, message, ...rest)
    }
  })
  await h.open('&replica=1&live=1&leases=1&presence=1')
  assert(await page.evaluate(() => !!window.devHost.connection().live), 'Motion negotiates live editing')
  const layer = (await h.layers()).find(l => l.type.toLowerCase().includes('text')).id
  const row = kit.getByTestId('motion-layer-' + layer)
  await row.locator('.motion-row-name').first().click()
  assert(await h.until(() => page.evaluate(() => window.devHost.presences.at(-1)?.selection.length === 1)), 'timeline selection is shared')
  const [object] = await page.evaluate(() => window.devHost.presences.at(-1).selection)
  await h.query('layer.rename', { layer, name: 'Caption' })
  const scope = (await messages()).filter(m => m.method === 'host/leaseAcquire').map(m => m.params.scope).find(s => JSON.parse(s).id === object)
  assert(scope, 'a rename leases the selected layer')
  const clean = await page.evaluate(async () => (await window.devHost.connection().ai.preview(96)).png)
  for (const scheme of ['light', 'dark']) {
    await page.evaluate(s => window.devHost.setScheme(s), scheme)
    for (const kind of ['caret','selection','lease']) {
      await peers(kind === 'selection' ? [object] : [], kind === 'caret' ? { object, field: 'text', offset: 1 } : null, kind === 'lease' ? scope : null)
      await picture(kind, scheme)
    }
  }
  assert.deepEqual(await page.evaluate(async () => (await window.devHost.connection().ai.preview(96)).png), clean)
  const before = await version()
  const history = await h.details()
  for (const [command, params] of [['layer.rename',{layer,name:'Refused'}],['layer.delete',{layer}],['layer.move',{layer,to:1}]]) {
    await assert.rejects(() => h.query(command,params), /Ada|held|editing/i)
    assert.deepEqual(await version(), before)
  }
  assert.equal((await h.details()).canUndo, history.canUndo)
  assert((await messages()).some(m => m.method === 'host/notify' && m.params.title.includes('Ada') && m.params.color === ada.color))
  await peers([], null, null)
  assert((await messages()).some(m => m.method === 'replica/changed'))
  await page.evaluate(() => window.devHost.connection().save())
  const saved = await version()
  await page.evaluate(() => window.devHost.reload())
  await kit.getByTestId('motion-timeline').waitFor()
  assert.deepEqual(await version(), saved)
  assert.equal((await messages()).filter(m => m.method === 'replica/changed').length, 0)
} catch (error) { h.crashed(error) } finally { await h.finish() }
