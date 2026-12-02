import { test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs/promises'
import path from 'node:path'
import os from 'node:os'
import { TaskManager, cleanupEmptyCategoryDirs } from './task-manager.js'
import { EngineEventBus } from './event-bus.js'
import { MediaLedger } from '../storage/ledger.js'

test('TaskManager lazily initializes MediaLedger only when accessed', () => {
  const manager = new TaskManager()
  assert.ok(manager.events instanceof EngineEventBus)
  assert.equal(manager.hasInitializedLedger(), false)

  assert.ok(manager.ledger instanceof MediaLedger)
  assert.equal(manager.hasInitializedLedger(), true)
  manager.close()
  assert.equal(manager.hasInitializedLedger(), false)
})

test('TaskManager uses injected EventBus and MediaLedger without creating defaults', () => {
  const bus = new EngineEventBus()
  const ledger = new MediaLedger(':memory:')
  const manager = new TaskManager(bus, ledger)

  assert.equal(manager.events, bus)
  assert.equal(manager.ledger, ledger)
  assert.equal(manager.hasInitializedLedger(), true)
  manager.close()
})

test('cleanupEmptyCategoryDirs removes empty folders and preserves folders with media', async () => {
  const tmpDir = await fs.mkdtemp(path.join(os.tmpdir(), 'nami-tm-cleanup-'))
  try {
    const emptyPhotos = path.join(tmpDir, 'Photos')
    const populatedVideos = path.join(tmpDir, 'Videos')
    await fs.mkdir(emptyPhotos, { recursive: true })
    await fs.mkdir(populatedVideos, { recursive: true })
    await fs.writeFile(path.join(emptyPhotos, '.open-nami-archive.json'), '[]')
    await fs.writeFile(path.join(populatedVideos, 'clip.mp4'), 'video')

    await cleanupEmptyCategoryDirs(tmpDir)

    await assert.rejects(fs.stat(emptyPhotos))
    const videoStat = await fs.stat(populatedVideos)
    assert.ok(videoStat.isDirectory())
  } finally {
    await fs.rm(tmpDir, { recursive: true, force: true })
  }
})
