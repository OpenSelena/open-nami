import test from 'node:test'
import assert from 'node:assert/strict'
import {BatchView} from './batch-view.js'

test('BatchView is exported as a function component', () => {
  assert.equal(typeof BatchView, 'function')
})

test('extractBatchLinesFromInput ignores comments and trailing comment tags', async () => {
  const {extractBatchLinesFromInput} = await import('./batch-view.js')
  const input = `
    # Recommended creators
    https://instagram.com/alice # fashion model
    https://tiktok.com/@bob // comedy
    charlidamelio
  `
  const lines = extractBatchLinesFromInput(input)
  assert.deepEqual(lines, [
    'https://instagram.com/alice',
    'https://tiktok.com/@bob',
    'charlidamelio',
  ])
})

test('formatBatchDoneBanner distinguishes full failure, partial failure, and success', async () => {
  const {formatBatchDoneBanner} = await import('./batch-view.js')
  const allFailed = formatBatchDoneBanner({total: 3, succeeded: 0, failed: 3})
  assert.equal(allFailed.color, 'red')
  assert.ok(allFailed.text.includes('Failed'))

  const partial = formatBatchDoneBanner({total: 3, succeeded: 2, failed: 1})
  assert.equal(partial.color, 'yellow')
  assert.ok(partial.text.includes('1 failed'))

  const ok = formatBatchDoneBanner({total: 3, succeeded: 3, failed: 0})
  assert.equal(ok.color, undefined)
  assert.ok(ok.text.includes('Successfully processed'))
})

