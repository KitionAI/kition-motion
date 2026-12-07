// The project reports the footage files it links (KitLinks LK4), through the development host:
// node tests/links.mjs [chromium|webkit]. The sample links nothing; a picture imported into the
// project is reported by the path the project stores; a solid is no link.
// Prints PASS or FAIL per step.
import { png, start } from './harness.mjs'

const h = await start(process.argv[2] ?? 'chromium')
const { page, step, until } = h
const links = () => page.evaluate(() => window.devHost.links())

try {
  await h.open()
  step('the sample reports no links', await until(async () => JSON.stringify(await links()) === '[]'), JSON.stringify(await links()))
  await h.putFile('art/logo.png', png(16, 16, [0, 200, 0]))
  await h.setUp([{ command: 'file.import', params: { paths: ['art/logo.png'] } }])
  const item = (await h.items()).find((entry) => entry.name === 'logo.png')
  const logo = { id: `item:${item?.id}`, kind: 'media', target: { path: 'art/logo.png' }, text: 'logo.png' }
  step('an imported picture is reported by the path the project stores', await until(async () => JSON.stringify(await links()) === JSON.stringify([logo]), 60), JSON.stringify(await links()))
  await h.setUp([{ command: 'layer.newSolid', params: { name: 'Red', color: { rgb: '#ff0000' } } }])
  await page.waitForTimeout(1500)
  step('a solid is no link', JSON.stringify(await links()) === JSON.stringify([logo]), JSON.stringify(await links()))
} catch (error) {
  h.crashed(error)
} finally {
  await h.finish()
}
