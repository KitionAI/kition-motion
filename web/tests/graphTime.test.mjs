import { test } from 'node:test'
import assert from 'node:assert/strict'
import { graphKeys, graphTargetsKey, layerEase } from '../src/timeline/graphTime.ts'

const ease = { speed: 24, influence: 0.4 }
const start = { layerTime: 0, compTime: 3, in: 'linear', out: 'bezier', inEase: [], outEase: [ease], value: [0] }

test('the same graph selection refreshes on stretch and reversal', () => {
  const layer = { id: 1, name: 'Box', selected: true, switches: { threeD: false }, animated: [{ path: 'transform/rotation', name: 'Rotation' }] }
  const target = (stretch) => graphTargetsKey([{ ...layer, stretch }])
  assert.notEqual(target(1), target(2))
  assert.notEqual(target(2), target(-2))
  const other = { ...layer, id: 2, selected: false, stretch: 1 }
  assert.equal(target(-2), graphTargetsKey([{ ...layer, stretch: -2 }, other]))
})

test('a stretched graph shows and edits speed per composition second', () => {
  const [key] = graphKeys([start], 2, false)
  assert.deepEqual(key.outEase, [{ speed: 12, influence: 0.4 }])
  assert.deepEqual(layerEase('out', { speed: 15, influence: 0.2 }, 2, false), { side: 'out', speed: 30, influence: 0.2 })
})

test('reversed handles change sides and only signed speeds change sign', () => {
  const end = { ...start, layerTime: 1, compTime: 1, value: [24] }
  for (const spatial of [false, true]) {
    const [first, last] = graphKeys([start, end], -2, spatial)
    assert.equal(first.compTime, 1)
    assert.equal(last.layerTime, 0)
    assert.equal(last.in, 'bezier')
    assert.equal(last.out, 'linear')
    assert.equal(last.inEase[0].speed, spatial ? 12 : -12)
    assert.deepEqual(layerEase('in', last.inEase[0], -2, spatial), { side: 'out', ...ease })
  }
})
