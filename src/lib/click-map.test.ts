import test from 'node:test'
import assert from 'node:assert/strict'
import {PassThrough} from 'node:stream'
import {captureFrames, clickTargetAt, findFrameRow, frameRowSpan} from './click-map.js'

test('captureFrames strips ANSI codes and supports hit-testing click targets', () => {
  const stream = new PassThrough()
  const proxied = captureFrames(stream as unknown as NodeJS.WriteStream)
  proxied.write('\x1b[36mHeader\x1b[0m\n  \x1b[1m[o] Open Folder\x1b[0m   [↵] Done\n')

  assert.equal(findFrameRow('Open Folder'), 1)
  assert.deepEqual(frameRowSpan(1), [3, 28])

  let opened = false
  let done = false
  const targets = [
    {match: '[o] Open Folder', padX: 1, action: () => { opened = true }},
    {match: '[↵] Done', padX: 1, action: () => { done = true }},
  ]

  // 1-indexed coordinates inside "[o] Open Folder" on row 2
  const hitOpen = clickTargetAt(5, 2, targets)
  assert.ok(hitOpen)
  hitOpen.action()
  assert.equal(opened, true)
  assert.equal(done, false)

  // Miss on empty row 1 far right
  assert.equal(clickTargetAt(40, 1, targets), undefined)
})
