// Which exports write several files, so that Export…'s Choose… asks the host for a folder
// (`exportOptions.multipleFiles`): a PNG or JPEG sequence over a span of more than one frame; a
// single frame, a one-frame span and every movie, sound or Lottie export keep the file picker.
// Runs on its own: `node --test web/tests/exportFiles.test.mjs` (Node strips the types of the .ts).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spanFrames, writesSeveralFiles } from '../src/exportJob.ts'

test('a span renders the frames that start inside it, at least one', () => {
  assert.equal(spanFrames(0, 2, 30), 60)
  assert.equal(spanFrames(1, 2, 30), 30)
  assert.equal(spanFrames(0, 1 / 30, 30), 1)
  assert.equal(spanFrames(0, 0.05, 30), 2)
  assert.equal(spanFrames(0, 0, 30), 1)
  assert.equal(spanFrames(0.5, 1, 24), 12)
})

test('a picture sequence of more than one frame writes several files', () => {
  assert.equal(writesSeveralFiles('png', [0, 2], 30), true)
  assert.equal(writesSeveralFiles('jpg', [1, 2], 12), true)
})

test('a single frame, a one-frame span and other formats write one file', () => {
  assert.equal(writesSeveralFiles('png', null, 30), false)
  assert.equal(writesSeveralFiles('jpg', [0, 1 / 30], 30), false)
  for (const format of ['mp4', 'webm', 'gif', 'wav', 'json', 'lottie']) assert.equal(writesSeveralFiles(format, [0, 2], 30), false, format)
})
