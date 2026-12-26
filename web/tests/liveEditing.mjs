import assert from 'node:assert/strict'
import { start, ticks } from './harness.mjs'

const h = await start(process.argv[2] ?? 'chromium')
const { kit, page } = h
const ada = { principal: 'ada', name: 'Ada', color: '#bd4776' }
const version = () => page.evaluate(async () => Array.from(new Uint8Array(await window.devHost.connection().kdmState.version())))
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
      if (['kdmState/changed','host/notify','host/leaseAcquire','host/leaseRelease'].includes(message?.method)) window.motionMessages.push(message)
      return post.call(this, message, ...rest)
    }
  })
  await h.open('&kdm-state=1&live=1&leases=1&presence=1')
  assert(await page.evaluate(() => !!window.devHost.connection().live), 'Motion negotiates live editing')
  const layer = (await h.layers()).find(l => l.kind === 'text').id
  const row = kit.getByTestId('motion-layer-' + layer)
  await row.locator('.motion-row-name').first().click()
  assert(await h.until(() => page.evaluate(() => window.devHost.presences.at(-1)?.selection.length === 1)), 'timeline selection is shared')
  const [object] = await page.evaluate(() => window.devHost.presences.at(-1).selection)
  await h.query('layer.rename', { layer, name: 'Caption' })
  const scope = (await messages()).filter(m => m.method === 'host/leaseAcquire').map(m => m.params.scope).find(s => JSON.parse(s).id === object)
  assert(scope, 'a rename leases the selected layer')
  const outputs = async () => {
    const preview = await page.evaluate(async () => (await window.devHost.connection().ai.preview(96)).png)
    const frame = await h.query('file.export',{format:'png',time:0,width:96,height:54})
    assert(typeof frame.data === 'string' && frame.data.startsWith('iVBOR'), 'the exporter supplies encoded bytes')
    return {preview, frame}
  }
  const clean = await outputs()
  for (const scheme of ['light', 'dark']) {
    await page.evaluate(s => window.devHost.setScheme(s), scheme)
    for (const kind of ['caret','selection','lease']) {
      await peers(kind === 'selection' ? [object] : [], kind === 'caret' ? { object, field: 'text', offset: 1 } : null, kind === 'lease' ? scope : null)
      await picture(kind, scheme)
    }
  }
  assert.deepEqual(await outputs(), clean)
  // Motion prints no PDF itself. Compare the composition under browser print media.
  await page.emulateMedia({ media: 'print' })
  assert(await kit.locator('[data-mark="lease"]').first().isHidden())
  const printWithPeer = await kit.getByTestId('motion-views').screenshot()
  await peers([], null, null)
  assert.deepEqual(await kit.getByTestId('motion-views').screenshot(), printWithPeer)
  await page.emulateMedia({media:'screen'})
  await peers([], null, scope)
  const before = await version()
  const history = await h.details()
  for (const [command, params] of [['layer.rename',{layer,name:'Refused'}],['edit.delete',{layers:[layer]}],['layer.arrange',{layers:[layer],index:2}]]) {
    await assert.rejects(() => h.query(command,params), /Ada|held|editing/i)
    assert.deepEqual(await version(), before)
  }
  const shapeSwitch = kit.getByTestId('motion-switch-video-27')
  const textSwitch = kit.getByTestId('motion-switch-video-' + layer)
  const switchBefore = await shapeSwitch.getAttribute('aria-pressed')
  const fromSwitch = await h.centre(shapeSwitch), toSwitch = await h.centre(textSwitch)
  await page.mouse.move(fromSwitch.x, fromSwitch.y)
  await page.mouse.down()
  await page.mouse.move(toSwitch.x, toSwitch.y, {steps: 5})
  await page.mouse.up()
  await h.query('comp.info', {})
  assert.equal(await shapeSwitch.getAttribute('aria-pressed'), switchBefore)
  assert.deepEqual(await version(), before, 'a refused switch-column sweep leaves all rows alone')
  const beforeBatch = (await h.layer(27)).name
  await assert.rejects(() => h.query('engine.batch', { steps: [
    { command:'layer.rename', params:{layer:27,name:'First step must stay pending'} },
    { command:'layer.rename', params:{layer,name:'Blocked second step'} }
  ] }), /Ada|held|editing/i)
  assert.equal((await h.layer(27)).name, beforeBatch)
  assert.deepEqual(await version(), before)
  assert.equal((await h.details()).canUndo, history.canUndo)
  assert((await messages()).some(m => m.method === 'host/notify' && m.params.title.includes('Ada') && m.params.color === ada.color))
  await peers([], null, null)
  // A timeline edit commits on release, but protects its layer throughout the drag.
  const bar = kit.getByTestId('motion-bar-' + layer)
  const barAt = await h.centre(bar)
  const traceAt = (await messages()).length
  await page.mouse.move(barAt.x, barAt.y)
  await page.mouse.down()
  assert(await h.until(async () => (await messages()).slice(traceAt).some(m => m.method === 'host/leaseAcquire' && m.params.scope === scope)), 'a timeline gesture holds its layer from press')
  assert(!(await messages()).slice(traceAt).some(m => m.method === 'host/leaseRelease' && m.params.scope === scope))
  await page.mouse.up()
  assert(await h.until(async () => (await messages()).slice(traceAt).some(m => m.method === 'host/leaseRelease' && m.params.scope === scope)), 'a timeline gesture releases on pointerup')
  // A held gesture confirms its lease before it commits (L2): the lease lapsed while the gesture
  // held it (the connection was down) and Ada holds the layer now, so the release writes nothing
  // and says who has it.
  const heldVersion = await version()
  const noticesAt = (await messages()).length
  await page.mouse.move(barAt.x, barAt.y)
  await page.mouse.down()
  assert(await h.until(async () => (await messages()).slice(noticesAt).some(m => m.method === 'host/leaseAcquire' && m.params.scope === scope)), 'the second gesture holds its layer')
  // What the kit hears as the document's leases: its own is gone, Ada has the layer.
  await peers([], null, scope)
  await page.evaluate(([scope, ada]) => window.devHost.connection().leasesChanged([{ scope, holder: { principalId: ada.principal, name: ada.name, color: ada.color, self: false } }]), [scope, ada])
  await page.mouse.move(barAt.x + 40, barAt.y, { steps: 4 })
  await page.mouse.up()
  assert(await h.until(async () => (await messages()).slice(noticesAt).some(m => m.method === 'host/notify' && m.params.title.includes('Ada'))), 'a lapsed lease taken by another is not written over, and the person is told')
  await h.query('comp.info', {})
  assert.deepEqual(await version(), heldVersion, 'the refused gesture wrote nothing')
  await peers([], null, null)
  // A writing command whose scopes cannot be told is refused, not run without a lease (L4).
  const unknownAt = (await messages()).length
  await assert.rejects(() => h.query('project.rename', { name: 'Nothing named' }), /无法确定|could not tell/)
  assert.deepEqual(await version(), heldVersion, 'the unknown edit wrote nothing')
  assert((await messages()).slice(unknownAt).some(m => m.method === 'host/notify' && /无法确定|could not tell/.test(m.params.title)), 'the person is told why')
  const parent = 27, child = 4
  await h.query('layer.setParent',{layers:[child], parent, compensate:false})
  await h.query('layer.rename',{layer:child,name:'Child'})
  const childGrant = (await messages()).filter(m=>m.method==='host/leaseAcquire' && JSON.parse(m.params.scope).type==='object').at(-1).params.scope
  await peers([],null,childGrant)
  const nestedVersion=await version()
  await assert.rejects(()=>h.query('layer.rename',{layer:parent,name:'Blocked parent'}),/Ada|held|editing/i)
  assert.deepEqual(await version(),nestedVersion)
  await peers([],null,null)
  await h.query('layer.setParent',{layers:[child],parent:null,compensate:false})
  await h.query('prop.addKey',{layer:parent,path:'transform/opacity',time:ticks(2),value:0.8})
  const propGrant=(await messages()).filter(m=>m.method==='host/leaseAcquire' && JSON.parse(m.params.scope).type==='object').at(-1).params.scope
  await peers([],null,propGrant)
  await h.query('prop.addKey',{layer:parent,path:'transform/rotation',time:ticks(2),value:15})
  await assert.rejects(()=>h.query('prop.addKey',{layer:parent,path:'transform/opacity',time:ticks(3),value:0.6}),/Ada|held|editing/i)
  await peers([],null,null)

  const inner = (await h.query('layer.newNull', {name:'Nested child'})).layer
  const wrapper = await h.query('layer.precompose', {layers:[inner], name:'Nested composition', mode:'move'})
  await h.query('layer.rename', {comp:wrapper.comp,layer:inner,name:'Nested content'})
  const inside = (await messages()).filter(m => m.method === 'host/leaseAcquire' && JSON.parse(m.params.scope).type === 'object').at(-1).params.scope
  await peers([], null, inside)
  const nestedBefore = await version()
  await assert.rejects(() => h.query('edit.delete', {layers:[wrapper.layer]}), /Ada|held|editing/i)
  assert.deepEqual(await version(), nestedBefore)
  await peers([], null, null)
  await h.query('edit.delete', {layers:[wrapper.layer]})

  // An agent's step, and a host's through the tools, is in the form the tools list: its scopes come
  // from what it changes, as the person's do. A layer nobody holds is changed; Ada's is not.
  const compId = 'comp:' + (await h.details()).comp.id
  const listed = (command, params, options = { times: 'seconds' }) => page.evaluate(([step, options]) => window.devHost.connection().ai.run([step], false, options), [{ command, params }, options])
  const leasesSince = async at => (await messages()).slice(at).filter(m => m.method === 'host/leaseAcquire').map(m => m.params.scope)
  let listedAt = (await messages()).length
  const added = (await listed('layer.add', { comp: compId, kind: 'null', name: 'Agent null' })).completed[0].result.id
  assert((await leasesSince(listedAt)).some(scope => JSON.parse(scope).type === 'page'), 'an added layer holds its composition')
  listedAt = (await messages()).length
  await listed('layer.set', { ids: [added], name: 'Agent renamed' })
  assert.equal((await h.layer(Number(added.split(':')[1]))).name, 'Agent renamed')
  const agentsLayer = (await leasesSince(listedAt)).find(scope => JSON.parse(scope).type === 'object')
  assert(agentsLayer, 'a changed layer is held')
  await listed('prop.set', { id: added, property: 'transform/opacity', value: 0.5 })
  await listed('layer.set', { ids: [added], name: 'Host renamed' }, { origin: 'system', originLabel: 'test', form: 'published', times: 'seconds' })
  assert.equal((await h.layer(Number(added.split(':')[1]))).name, 'Host renamed')
  await peers([], null, agentsLayer)
  const listedVersion = await version()
  await assert.rejects(() => listed('layer.set', { ids: [added], name: 'Not written' }), /Ada|held|editing/i)
  assert.deepEqual(await version(), listedVersion, 'the refused step wrote nothing')
  await peers([], null, null)
  // A step the kit refuses says why, not that its scopes cannot be told.
  await assert.rejects(() => listed('layer.set', { ids: ['layer:987654'], name: 'x' }), /987654/)
  // The commands that only move something, each changing what the one before it left.
  const last = async (command, params) => (await listed(command, params)).completed[0].result.id
  const other = await last('layer.add', { comp: compId, kind: 'null', name: 'Agent other' })
  const onTop = async () => `layer:${(await h.layers())[0].id}`
  for (const [command, params, top] of [
    ['layer.move', { ids: [added], before: other }, added],
    ['arrange.sendBackward', { ids: [added] }, other],
    ['arrange.bringForward', { ids: [added] }, added],
    ['arrange.sendToBack', { ids: [added] }, other],
    ['arrange.bringToFront', { ids: [added] }, added],
  ]) {
    await listed(command, params)
    assert.equal(await onTop(), top, command)
  }
  const blur = await last('effect.apply', { id: added, effect: { kind: 'gaussianBlur' } })
  await last('effect.apply', { id: added, effect: { kind: 'gaussianBlur' } })
  await listed('effect.move', { id: blur })
  await listed('edit.delete', { ids: [added, other] })

  // The second engine starts exactly at the host's accepted checkpoint. Its edits arrive
  // through the normal ordered protocol while the editor holds the pointer or the IME.
  await page.evaluate(async () => {
    const c=window.devHost.connection()
    await c.live.start(0)
    const initial=await c.live.export()
    let seq=0
    if (initial.changes.byteLength) await c.live.accept(++seq,initial.changes)
    await c.save()
    const path=[...window.devHost.files.keys()].find(p=>p.endsWith('.kmotion'))
    const checkpoint=window.devHost.history.kdmState(path)
    const mod=await import('/engine/kition_motion_kit.js')
    await mod.default()
    const peer=mod.MotionDocument.openWithKdmState('Shared.kmotion',new Uint8Array(),new Uint8Array(checkpoint.snapshot),new Uint8Array())
    peer.startLive(BigInt(seq))
    window.sendMotionEdit=async(command,params)=>{
      peer.execute(command,JSON.stringify(params))
      const changes=peer.exportLive()
      await c.live.receive(++seq,changes.buffer,new ArrayBuffer(0))
      peer.acceptLive(BigInt(seq),changes)
    }
  })
  const remote=(command,params)=>page.evaluate(([command,params])=>window.sendMotionEdit(command,params),[command,params])
  const position=async()=> (await h.query('prop.get',{layer:parent,path:'transform/position'})).value
  const from=await position()
  const point=await h.at(...from)
  await page.mouse.move(point.x,point.y)
  await page.mouse.down()
  await page.mouse.move(point.x+16,point.y+4,{steps:4})
  assert(await h.until(async()=> (await position())[0]!==from[0]),'the gesture moved the shape')
  const midway=await position()
  await remote('layer.rename',{layer:child,name:'First remote edit'})
  await page.mouse.move(point.x+40,point.y+12,{steps:4})
  await page.mouse.up()
  assert(await h.until(async()=> (await position())[0]>midway[0]),'the same gesture continues after delivery')
  assert.equal((await h.layer(child)).name,'First remote edit')
  await row.locator('.motion-row-name').first().click()
  assert(await h.until(()=>page.evaluate(id=>window.devHost.presences.at(-1)?.selection.includes(id),object)), 'remote delivery keeps the durable identity of the text layer: '+JSON.stringify(await page.evaluate(()=>window.devHost.presences.slice(-3))))
  const field = kit.getByTestId('motion-text-content')
  await field.focus()
  const initialField = await field.inputValue()
  await field.evaluate(el => el.setSelectionRange(el.value.length,el.value.length))
  await page.keyboard.insertText('!')
  const source = async () => {
    const {value} = await h.query('prop.get',{layer,path:'text/sourceText'})
    return typeof value === 'string' ? value : value.text
  }
  assert(await h.until(async () => (await source()) === initialField + '!'))
  await remote('layer.setText', {layer, range:[0,0], text:'P'})
  assert(await h.until(async () => (await field.inputValue()) === 'P' + initialField + '!'), 'focused Source Text follows remote text')
  assert(await field.evaluate(el => el === document.activeElement && el.selectionStart === el.value.length))
  await page.keyboard.insertText('?')
  assert(await h.until(async () => (await source()) === 'P' + initialField + '!?'), 'the next local keystroke preserves the peer text')
  await row.locator('.motion-row-name').first().click()
  const localView=()=>kit.getByTestId('motion-workspace').getAttribute('data-view')
  await peers([object],null,null)
  await kit.locator('[data-mark="selection"]').first().waitFor({state:'visible',timeout:3000})
  const textPoint=await h.centre(kit.locator('[data-mark="selection"]').first())
  assert(textPoint, JSON.stringify({object,layers:(await h.layers()).map(l=>[l.id,l.name,l.selected]), presence:await page.evaluate(()=>window.devHost.presences.at(-1)), marks:await kit.locator('[data-mark]').count()}))
  await peers([],null,null)
  await kit.getByTestId('motion-tool-text').click()
  await page.mouse.click(textPoint.x,textPoint.y)
  const sink=kit.getByTestId('kit-text-sink')
  assert(await h.until(()=>page.evaluate(id=>window.devHost.presences.at(-1)?.caret?.object===id,object)), 'canvas publishes a caret')
  await sink.focus()
  await sink.evaluate(el=>{
    el.dispatchEvent(new CompositionEvent('compositionstart',{bubbles:true,data:''}))
    el.dispatchEvent(new CompositionEvent('compositionupdate',{bubbles:true,data:'ni'}))
  })
  const view=await localView()
  const range=await page.evaluate(()=>window.devHost.presences.at(-1).textRange)
  await remote('layer.rename',{layer:child,name:'Second remote edit'})
  assert.equal(await kit.getByTestId('motion-preedit').textContent(),'ni')
  assert(await sink.evaluate(el=>el===document.activeElement))
  assert.equal(await localView(),view)
  assert.deepEqual(await page.evaluate(()=>window.devHost.presences.at(-1).textRange),range)
  await remote('edit.delete',{layers:[layer]})
  assert(await h.until(()=>kit.getByTestId('motion-preedit').isHidden()), 'deletion closes preedit')
  assert(await h.until(()=>page.evaluate(()=>!window.devHost.presences.at(-1)?.selection.length)), 'deletion clears selection')
  assert((await messages()).some(m=>m.method==='host/notify' && /removed|deleted/i.test(m.params.title)), 'deletion is explained')
  assert((await messages()).some(m => m.method === 'kdmState/changed'))
  await page.evaluate(() => window.devHost.connection().save())
  const saved = await version()
  await page.evaluate(() => window.devHost.reload())
  await kit.getByTestId('motion-timeline').waitFor()
  assert.deepEqual(await version(), saved)
  assert.equal((await messages()).filter(m => m.method === 'kdmState/changed').length, 0)
  await h.open('&kdm-state=1&presence=1&role=viewer')
  const viewerRow = kit.getByTestId('motion-layer-' + layer)
  await viewerRow.locator('.motion-row-name').click()
  assert(await h.until(() => page.evaluate(() => window.devHost.presences.at(-1)?.selection.length > 0)), 'a viewer shares selection')
  const viewerObject = await page.evaluate(() => window.devHost.presences.at(-1).selection[0])
  await page.evaluate(({object, ada}) => window.devHost.connection().historyAuthors.show([{ author: ada, objects: [object] }]), { object: viewerObject, ada })
  await kit.locator('[data-mark="history"]').first().waitFor()
  await page.evaluate(() => window.devHost.connection().historyAuthors.clear())
  assert(await h.until(() => kit.locator('[data-mark="history"]').count().then(count => count === 0)))
} catch (error) { h.crashed(error) } finally { await h.finish() }
