import { test } from 'node:test'
import assert from 'node:assert/strict'
import { EngineEventBus } from './event-bus.js'

test('EngineEventBus emits and receives typed events', () => {
  const bus = new EngineEventBus()
  let received = false
  const unsubscribe = bus.on('job:progress', payload => {
    assert.equal(payload.job, 'instagram Photos')
    assert.equal(payload.downloadedCount, 3)
    received = true
  })

  bus.emit('job:progress', { job: 'instagram Photos', downloadedCount: 3, skippedCount: 0, statusText: 'Saved: 1.jpg' })
  assert.equal(received, true)

  received = false
  unsubscribe()
  bus.emit('job:progress', { job: 'instagram Photos', downloadedCount: 4, skippedCount: 0, statusText: 'Saved: 2.jpg' })
  assert.equal(received, false)
})

test('EngineEventBus once listener fires only once', () => {
  const bus = new EngineEventBus()
  let count = 0

  bus.once('job:error', payload => {
    assert.equal(payload.error, 'Network timeout')
    count++
  })

  bus.emit('job:error', { error: 'Network timeout' })
  bus.emit('job:error', { error: 'Network timeout' })

  assert.equal(count, 1)
})

test('EngineEventBus removeAllListeners removes listeners for specific event', () => {
  const bus = new EngineEventBus()
  let calledA = 0
  let calledB = 0

  bus.on('job:error', () => {
    calledA++
  })
  bus.on('job:progress', () => {
    calledB++
  })

  bus.removeAllListeners('job:error')

  bus.emit('job:error', { error: 'err' })
  bus.emit('job:progress', { job: 'Photos', downloadedCount: 1, skippedCount: 0, statusText: 'Saved: 1.jpg' })

  assert.equal(calledA, 0)
  assert.equal(calledB, 1)
})

test('EngineEventBus removeAllListeners removes all listeners when no event specified', () => {
  const bus = new EngineEventBus()
  let calledA = 0
  let calledB = 0

  bus.on('job:error', () => {
    calledA++
  })
  bus.on('job:progress', () => {
    calledB++
  })

  bus.removeAllListeners()

  bus.emit('job:error', { error: 'err' })
  bus.emit('job:progress', { job: 'Photos', downloadedCount: 1, skippedCount: 0, statusText: 'Saved: 1.jpg' })

  assert.equal(calledA, 0)
  assert.equal(calledB, 0)
})
