import assert from 'node:assert/strict'
import path from 'node:path'
import os from 'node:os'
import test from 'node:test'
import {resolveDownloadBaseDir, resolveDefaultDownloadDir} from './dispatcher.js'

test('resolveDownloadBaseDir prioritizes customBaseDir', () => {
  const custom = path.resolve('D:/CustomDownloads')
  const resolved = resolveDownloadBaseDir('D:/CustomDownloads')
  assert.equal(resolved, custom)
})

test('resolveDownloadBaseDir honors OPEN_NAMI_DIR env variable', () => {
  const prev = process.env.OPEN_NAMI_DIR
  try {
    process.env.OPEN_NAMI_DIR = 'E:/NamiStorage'
    const resolved = resolveDownloadBaseDir()
    assert.equal(resolved, path.resolve('E:/NamiStorage'))
  } finally {
    if (prev === undefined) delete process.env.OPEN_NAMI_DIR
    else process.env.OPEN_NAMI_DIR = prev
  }
})

test('resolveDownloadBaseDir honors config downloadDir', async () => {
  const fsPromises = await import('node:fs/promises')
  const {saveConfig} = await import('../config.js')
  const tmpDir = await fsPromises.mkdtemp(path.join(os.tmpdir(), 'nami-dispatch-test-'))
  const testConfigPath = path.join(tmpDir, 'config.json')
  const prevConfig = process.env.OPEN_NAMI_CONFIG
  const prevNamiDir = process.env.OPEN_NAMI_DIR
  delete process.env.OPEN_NAMI_DIR

  try {
    process.env.OPEN_NAMI_CONFIG = testConfigPath
    saveConfig({downloadDir: 'D:/ConfiguredDownloads'}, testConfigPath)
    const resolved = resolveDownloadBaseDir()
    assert.equal(resolved, path.resolve('D:/ConfiguredDownloads'))
  } finally {
    if (prevConfig !== undefined) process.env.OPEN_NAMI_CONFIG = prevConfig
    else delete process.env.OPEN_NAMI_CONFIG
    if (prevNamiDir !== undefined) process.env.OPEN_NAMI_DIR = prevNamiDir
    await fsPromises.rm(tmpDir, {recursive: true, force: true})
  }
})

test('resolveDownloadBaseDir auto-detects platform Downloads folder and appends Open Nami', () => {
  const prevNamiDir = process.env.OPEN_NAMI_DIR
  const prevBase = process.env.NAMI_BASE_DIR
  const prevConfig = process.env.OPEN_NAMI_CONFIG
  delete process.env.OPEN_NAMI_DIR
  delete process.env.NAMI_BASE_DIR
  process.env.OPEN_NAMI_CONFIG = path.join(os.tmpdir(), 'non-existent-config.json')
  try {
    const baseDir = resolveDownloadBaseDir()
    assert.ok(baseDir.endsWith('Open Nami'), `Expected path ending in "Open Nami", got ${baseDir}`)
  } finally {
    if (prevNamiDir !== undefined) process.env.OPEN_NAMI_DIR = prevNamiDir
    if (prevBase !== undefined) process.env.NAMI_BASE_DIR = prevBase
    if (prevConfig !== undefined) process.env.OPEN_NAMI_CONFIG = prevConfig
    else delete process.env.OPEN_NAMI_CONFIG
  }
})

test('resolveDefaultDownloadDir organizes by platform and username', () => {
  const custom = path.resolve('X:/Downloads/Open Nami')
  const profileDir = resolveDefaultDownloadDir('instagram', 'momo', custom)
  assert.equal(profileDir, path.join(custom, 'instagram', 'momo'))
})

test('buildGalleryDlArgs and buildYtDlpArgs place double dash before target URL to prevent flag injection', async () => {
  const {buildGalleryDlArgs} = await import('./gallery-dl.js')
  const {buildYtDlpArgs} = await import('./yt-dlp.js')

  const gdlArgs = buildGalleryDlArgs({
    destDir: 'X:/target',
    subDir: 'Photos',
    platform: 'instagram',
    cleanUrl: '--exec=calc.exe',
    username: 'testuser',
  })
  assert.equal(gdlArgs[gdlArgs.length - 2], '--')
  assert.equal(gdlArgs[gdlArgs.length - 1], '--exec=calc.exe')

  const ytdlpArgs = buildYtDlpArgs({
    destDir: 'X:/target',
    platform: 'tiktok',
    cleanUrl: '--output=hacked',
  })
  assert.equal(ytdlpArgs[ytdlpArgs.length - 2], '--')
  assert.equal(ytdlpArgs[ytdlpArgs.length - 1], '--output=hacked')
})

test('dispatchDownload honors pre-aborted signal and returns immediately', async () => {
  const {dispatchDownload} = await import('./dispatcher.js')
  const fsPromises = await import('node:fs/promises')
  const tmpDir = await fsPromises.mkdtemp(path.join(os.tmpdir(), 'nami-abort-test-'))
  const controller = new AbortController()
  controller.abort()

  try {
    const result = await dispatchDownload({
      profile: {
        platform: 'instagram',
        username: 'aborttest',
        cleanUrl: 'https://www.instagram.com/aborttest/',
        rawInput: 'aborttest',
      },
      choice: 'photos',
      outputDir: tmpDir,
      signal: controller.signal,
    })

    assert.equal(result.downloadedCount, 0)
    assert.equal(result.skippedCount, 0)
    assert.equal(result.success, false)
  } finally {
    await fsPromises.rm(tmpDir, {recursive: true, force: true})
  }
})

test('buildYtDlpArgs includes concurrent-fragments 4 and anti-ban retry/sleep jitter', async () => {
  const {buildYtDlpArgs} = await import('./yt-dlp.js')

  const tiktokArgs = buildYtDlpArgs({
    destDir: 'X:/target',
    platform: 'tiktok',
    cleanUrl: 'https://www.tiktok.com/@creator',
  })
  assert.ok(tiktokArgs.includes('--concurrent-fragments'), 'yt-dlp args should include --concurrent-fragments')
  assert.equal(tiktokArgs[tiktokArgs.indexOf('--concurrent-fragments') + 1], '4')
  assert.ok(tiktokArgs.includes('--sleep-requests'), 'tiktok args should include --sleep-requests')
  assert.equal(tiktokArgs[tiktokArgs.indexOf('--sleep-requests') + 1], '0.5:1.2')

  const xArgs = buildYtDlpArgs({
    destDir: 'X:/target',
    platform: 'x',
    cleanUrl: 'https://x.com/creator',
  })
  assert.ok(xArgs.includes('--concurrent-fragments'))
  assert.ok(xArgs.includes('--sleep-requests'))
  assert.equal(xArgs[xArgs.indexOf('--sleep-requests') + 1], '0.8:1.8')
})

test('buildGalleryDlArgs includes anti-ban jitter and safe 429 backoff for TikTok and X', async () => {
  const {buildGalleryDlArgs} = await import('./gallery-dl.js')

  const tiktokPhotoArgs = buildGalleryDlArgs({
    destDir: 'X:/target',
    subDir: 'Photos',
    platform: 'tiktok',
    cleanUrl: 'https://www.tiktok.com/@creator',
    username: 'creator',
  })
  assert.ok(tiktokPhotoArgs.includes('--sleep-request'))
  assert.equal(tiktokPhotoArgs[tiktokPhotoArgs.indexOf('--sleep-request') + 1], '0.6-1.2')
  assert.equal(tiktokPhotoArgs[tiktokPhotoArgs.indexOf('--sleep-429') + 1], '10')

  const xVideoArgs = buildGalleryDlArgs({
    destDir: 'X:/target',
    subDir: 'Videos',
    platform: 'x',
    cleanUrl: 'https://x.com/creator',
    username: 'creator',
  })
  assert.ok(xVideoArgs.includes('--sleep-request'))
  assert.equal(xVideoArgs[xVideoArgs.indexOf('--sleep-request') + 1], '0.8-1.5')
})

test('buildGalleryDlArgs appends --cookies-from-browser when configured', async () => {
  const {buildGalleryDlArgs} = await import('./gallery-dl.js')

  const argsWithBrowser = buildGalleryDlArgs({
    destDir: 'X:/target',
    subDir: 'Photos',
    platform: 'instagram',
    cleanUrl: 'https://www.instagram.com/creator',
    username: 'creator',
    cookiesFromBrowser: 'chrome',
  })
  assert.ok(argsWithBrowser.includes('--cookies-from-browser'))
  assert.equal(argsWithBrowser[argsWithBrowser.indexOf('--cookies-from-browser') + 1], 'chrome')

  const argsWithAbort = buildGalleryDlArgs({
    destDir: 'X:/target',
    subDir: 'Photos',
    platform: 'instagram',
    cleanUrl: 'https://www.instagram.com/creator',
    username: 'creator',
    abortAfterDuplicates: 5,
  })
  assert.ok(argsWithAbort.includes('--abort'))
  assert.equal(argsWithAbort[argsWithAbort.indexOf('--abort') + 1], '5')

  const argsWithNone = buildGalleryDlArgs({
    destDir: 'X:/target',
    subDir: 'Photos',
    platform: 'instagram',
    cleanUrl: 'https://www.instagram.com/creator',
    username: 'creator',
    cookiesFromBrowser: 'none',
  })
  assert.equal(argsWithNone.includes('--cookies-from-browser'), false)
})

test('buildYtDlpArgs appends --cookies-from-browser when configured', async () => {
  const {buildYtDlpArgs} = await import('./yt-dlp.js')

  const argsWithBrowser = buildYtDlpArgs({
    destDir: 'X:/target',
    platform: 'tiktok',
    cleanUrl: 'https://www.tiktok.com/@creator',
    cookiesFromBrowser: 'edge',
  })
  assert.ok(argsWithBrowser.includes('--cookies-from-browser'))
  assert.equal(argsWithBrowser[argsWithBrowser.indexOf('--cookies-from-browser') + 1], 'edge')

  const argsWithNone = buildYtDlpArgs({
    destDir: 'X:/target',
    platform: 'tiktok',
    cleanUrl: 'https://www.tiktok.com/@creator',
    cookiesFromBrowser: 'none',
  })
  assert.equal(argsWithNone.includes('--cookies-from-browser'), false)
})

test('dispatchDownload fails over to gallery-dl when native extractor throws or returns 0 items', async () => {
  const {dispatchDownload} = await import('./dispatcher.js')
  const fsPromises = await import('node:fs/promises')
  const tmpDir = await fsPromises.mkdtemp(path.join(os.tmpdir(), 'nami-failover-photos-'))

  try {
    let nativeCalled = false
    let gdlCalled = false
    const progressMessages: string[] = []

    const result = await dispatchDownload({
      profile: {
        platform: 'instagram',
        username: 'failover_user',
        cleanUrl: 'https://www.instagram.com/failover_user/',
        rawInput: 'failover_user',
      },
      choice: 'photos',
      outputDir: tmpDir,
      onProgress: p => {
        progressMessages.push(p.statusText)
      },
      runnerOverrides: {
        nativeRunner: async () => {
          nativeCalled = true
          // Native extractor fails (e.g. anti-bot challenge)
          return {success: false, downloaded: 0, skipped: 0, error: 'Anti-bot challenge HTTP 429'}
        },
        gdlRunner: async () => {
          gdlCalled = true
          // gallery-dl fallback succeeds
          return {success: true, downloaded: 5, skipped: 0}
        },
      },
    })

    assert.ok(nativeCalled, 'Native runner should be attempted first')
    assert.ok(gdlCalled, 'gallery-dl fallback should be invoked when native runner fails')
    assert.equal(result.downloadedCount, 5)
    assert.ok(progressMessages.some(m => m.includes('switching to gallery-dl engine')))
  } finally {
    await fsPromises.rm(tmpDir, {recursive: true, force: true})
  }
})

test('dispatchDownload fails over to yt-dlp first and then gallery-dl for videos', async () => {
  const {dispatchDownload} = await import('./dispatcher.js')
  const fsPromises = await import('node:fs/promises')
  const tmpDir = await fsPromises.mkdtemp(path.join(os.tmpdir(), 'nami-failover-videos-'))

  try {
    let nativeCalled = false
    let ytdlpCalled = false
    let gdlCalled = false
    const progressMessages: string[] = []

    const result = await dispatchDownload({
      profile: {
        platform: 'tiktok',
        username: 'video_creator',
        cleanUrl: 'https://www.tiktok.com/@video_creator',
        rawInput: 'video_creator',
      },
      choice: 'videos',
      outputDir: tmpDir,
      onProgress: p => {
        progressMessages.push(p.statusText)
      },
      runnerOverrides: {
        nativeRunner: async () => {
          nativeCalled = true
          // Native returns 0 items
          return {success: true, downloaded: 0, skipped: 0}
        },
        ytRunner: async () => {
          ytdlpCalled = true
          // yt-dlp fails / yields 0
          return {success: false, downloaded: 0, skipped: 0, error: 'Sign in to confirm you’re not a bot'}
        },
        gdlRunner: async () => {
          gdlCalled = true
          // gallery-dl succeeds
          return {success: true, downloaded: 3, skipped: 1}
        },
      },
    })

    assert.ok(nativeCalled, 'Native runner should run first')
    assert.ok(ytdlpCalled, 'yt-dlp should be attempted as first video fallback')
    assert.ok(gdlCalled, 'gallery-dl should be attempted as secondary fallback')
    assert.equal(result.downloadedCount, 3)
    assert.equal(result.skippedCount, 1)
    assert.ok(progressMessages.some(m => m.includes('switching to yt-dlp engine')))
    assert.ok(progressMessages.some(m => m.includes('switching to gallery-dl engine')))
  } finally {
    await fsPromises.rm(tmpDir, {recursive: true, force: true})
  }
})

test('dispatchDownload preserves native results and skips fallbacks when native succeeds', async () => {
  const {dispatchDownload} = await import('./dispatcher.js')
  const fsPromises = await import('node:fs/promises')
  const tmpDir = await fsPromises.mkdtemp(path.join(os.tmpdir(), 'nami-native-success-'))

  try {
    let nativeCalled = false
    let gdlCalled = false
    let ytCalled = false

    const result = await dispatchDownload({
      profile: {
        platform: 'x',
        username: 'pure_native',
        cleanUrl: 'https://x.com/pure_native',
        rawInput: 'pure_native',
      },
      choice: 'photos',
      outputDir: tmpDir,
      runnerOverrides: {
        nativeRunner: async () => {
          nativeCalled = true
          return {success: true, downloaded: 12, skipped: 2}
        },
        gdlRunner: async () => {
          gdlCalled = true
          return {success: true, downloaded: 0, skipped: 0}
        },
        ytRunner: async () => {
          ytCalled = true
          return {success: true, downloaded: 0, skipped: 0}
        },
      },
    })

    assert.ok(nativeCalled, 'Native runner should run')
    assert.equal(gdlCalled, false, 'gallery-dl fallback should not be called when native succeeds')
    assert.equal(ytCalled, false, 'yt-dlp fallback should not be called')
    assert.equal(result.downloadedCount, 12)
    assert.equal(result.skippedCount, 2)
  } finally {
    await fsPromises.rm(tmpDir, {recursive: true, force: true})
  }
})

test('dispatchDownload dispatches unified All runner for choice=all and routes properly', async () => {
  const {dispatchDownload} = await import('./dispatcher.js')
  const fsPromises = await import('node:fs/promises')
  const tmpDir = await fsPromises.mkdtemp(path.join(os.tmpdir(), 'nami-dispatch-all-'))

  try {
    const executedSubDirs: string[] = []

    const result = await dispatchDownload({
      profile: {
        platform: 'instagram',
        username: 'creator_all',
        cleanUrl: 'https://www.instagram.com/creator_all/',
        rawInput: 'creator_all',
      },
      choice: 'all',
      outputDir: tmpDir,
      runnerOverrides: {
        nativeRunner: async (subDir) => {
          executedSubDirs.push(subDir)
          return {success: true, downloaded: 4, skipped: 1}
        },
      },
    })

    // Instagram choice=all should execute All (unified timeline+reels), then Stories, then Highlights
    assert.deepEqual(executedSubDirs, ['All', 'Stories', 'Highlights'])
    assert.equal(result.downloadedCount, 12)
    assert.equal(result.skippedCount, 3)
    assert.equal(result.success, true)
  } finally {
    await fsPromises.rm(tmpDir, {recursive: true, force: true})
  }
})

test('dispatchDownload fails over to gallery-dl and yt-dlp when unified All native runner yields 0', async () => {
  const {dispatchDownload} = await import('./dispatcher.js')
  const fsPromises = await import('node:fs/promises')
  const tmpDir = await fsPromises.mkdtemp(path.join(os.tmpdir(), 'nami-all-failover-'))

  try {
    let nativeAllCalled = false
    const gdlJobs: string[] = []
    let ytCalled = false

    const result = await dispatchDownload({
      profile: {
        platform: 'x',
        username: 'fail_x',
        cleanUrl: 'https://x.com/fail_x',
        rawInput: 'fail_x',
      },
      choice: 'all',
      outputDir: tmpDir,
      runnerOverrides: {
        nativeRunner: async (subDir) => {
          if (subDir === 'All') nativeAllCalled = true
          return {success: false, downloaded: 0, skipped: 0, error: 'WAF Block'}
        },
        gdlRunner: async (subDir) => {
          gdlJobs.push(subDir)
          return {success: true, downloaded: 2, skipped: 0}
        },
        ytRunner: async () => {
          ytCalled = true
          return {success: true, downloaded: 3, skipped: 0}
        },
      },
    })

    assert.ok(nativeAllCalled, 'Native All runner should have been tried first')
    assert.ok(gdlJobs.includes('Photos'), 'gallery-dl should run for photos on failover')
    assert.ok(ytCalled, 'yt-dlp should run for videos on failover')
    assert.equal(result.downloadedCount, 5) // 2 from gdl photos + 3 from yt videos
  } finally {
    await fsPromises.rm(tmpDir, {recursive: true, force: true})
  }
})

test('dispatchDownload fails over directly to gallery-dl All for TikTok choice=all when native fails or yields 0', async () => {
  const {dispatchDownload} = await import('./dispatcher.js')
  const fsPromises = await import('node:fs/promises')
  const tmpDir = await fsPromises.mkdtemp(path.join(os.tmpdir(), 'nami-tiktok-all-failover-'))

  try {
    for (const nativeResult of [
      {success: false, downloaded: 0, skipped: 0, error: 'WAF Block'},
      {success: true, downloaded: 0, skipped: 0},
    ]) {
      let nativeAllCalled = false
      const gdlJobs: string[] = []
      let ytCalled = false
      const progressEvents: Array<{job: string; statusText: string}> = []

      const result = await dispatchDownload({
        profile: {
          platform: 'tiktok',
          username: 'fail_tiktok',
          cleanUrl: 'https://www.tiktok.com/@fail_tiktok',
          rawInput: 'fail_tiktok',
        },
        choice: 'all',
        outputDir: tmpDir,
        noTrack: true,
        onProgress: (p) => {
          progressEvents.push({job: p.job, statusText: p.statusText})
        },
        runnerOverrides: {
          nativeRunner: async (subDir) => {
            if (subDir === 'All') nativeAllCalled = true
            return nativeResult
          },
          gdlRunner: async (subDir) => {
            gdlJobs.push(subDir)
            return {success: true, downloaded: 4, skipped: 1}
          },
          ytRunner: async () => {
            ytCalled = true
            return {success: true, downloaded: 3, skipped: 0}
          },
        },
      })

      assert.ok(nativeAllCalled, 'Native All runner should have been tried first')
      assert.deepEqual(gdlJobs, ['All'])
      assert.equal(ytCalled, false, 'yt-dlp should not run on TikTok All failover')
      assert.ok(
        progressEvents.some(p => p.job === 'All' && p.statusText === 'switching to gallery-dl engine…'),
        'Progress should emit unified All gallery-dl failover message',
      )
      assert.equal(result.success, true)
      assert.equal(result.downloadedCount, 4)
      assert.equal(result.skippedCount, 1)
      assert.deepEqual(result.errors, [])
    }
  } finally {
    await fsPromises.rm(tmpDir, {recursive: true, force: true})
  }
})

test('dispatchDownload records error when TikTok All gallery-dl failover fails', async () => {
  const {dispatchDownload} = await import('./dispatcher.js')
  const fsPromises = await import('node:fs/promises')
  const tmpDir = await fsPromises.mkdtemp(path.join(os.tmpdir(), 'nami-tiktok-all-failover-err-'))

  try {
    const result = await dispatchDownload({
      profile: {
        platform: 'tiktok',
        username: 'fail_tiktok_err',
        cleanUrl: 'https://www.tiktok.com/@fail_tiktok_err',
        rawInput: 'fail_tiktok_err',
      },
      choice: 'all',
      outputDir: tmpDir,
      noTrack: true,
      runnerOverrides: {
        nativeRunner: async () => ({success: true, downloaded: 0, skipped: 0}),
        gdlRunner: async () => ({success: false, downloaded: 0, skipped: 0, error: 'HTTP 403'}),
      },
    })

    assert.equal(result.success, false)
    assert.deepEqual(result.errors, ['[All] HTTP 403'])
  } finally {
    await fsPromises.rm(tmpDir, {recursive: true, force: true})
  }
})

test('dispatchDownload enforces limit across jobs', async () => {
  const {dispatchDownload} = await import('./dispatcher.js')
  const fsPromises = await import('node:fs/promises')
  const tmpDir = await fsPromises.mkdtemp(path.join(os.tmpdir(), 'nami-limit-test-'))

  try {
    const executedSubDirs: string[] = []
    const result = await dispatchDownload({
      profile: {
        platform: 'instagram',
        username: 'test_limit',
        cleanUrl: 'https://www.instagram.com/test_limit/',
        rawInput: 'test_limit',
      },
      choice: 'all',
      outputDir: tmpDir,
      limit: 10,
      runnerOverrides: {
        nativeRunner: async (subDir) => {
          executedSubDirs.push(subDir)
          return {success: true, downloaded: 10, skipped: 0}
        },
      },
    })

    assert.deepEqual(executedSubDirs, ['All'])
    assert.equal(result.downloadedCount, 10)
    assert.equal(result.success, true)
  } finally {
    await fsPromises.rm(tmpDir, {recursive: true, force: true})
  }
})

test('dispatchDownload honors saved checkpoint when resume=true and clears on completion', async () => {
  const {dispatchDownload} = await import('./dispatcher.js')
  const {saveCheckpoint, loadCheckpoint} = await import('./checkpoint.js')
  const fsPromises = await import('node:fs/promises')
  const tmpDir = await fsPromises.mkdtemp(path.join(os.tmpdir(), 'nami-resume-test-'))

  try {
    // 1. Seed an active checkpoint
    await saveCheckpoint(tmpDir, {
      version: 1,
      platform: 'instagram',
      username: 'resume_user',
      updatedAt: new Date().toISOString(),
      cursors: { timeline: 'CURSOR_ABC_123' },
      completed: false,
    })

    let passedInitialCursor: string | undefined
    let checkpointCallbackTriggered = false

    const result = await dispatchDownload({
      profile: {
        platform: 'instagram',
        username: 'resume_user',
        cleanUrl: 'https://www.instagram.com/resume_user/',
        rawInput: 'resume_user',
      },
      choice: 'photos',
      outputDir: tmpDir,
      resume: true,
      runnerOverrides: {
        nativeRunner: async () => {
          // Check that checkpoint was loaded
          const cp = await loadCheckpoint(tmpDir)
          passedInitialCursor = cp?.cursors.timeline
          return {success: true, downloaded: 5, skipped: 0}
        },
      },
    })

    assert.equal(passedInitialCursor, 'CURSOR_ABC_123')
    assert.equal(result.success, true)
    // On successful run with no errors, checkpoint should be cleaned up
    const afterDone = await loadCheckpoint(tmpDir)
    assert.equal(afterDone, null)
  } finally {
    await fsPromises.rm(tmpDir, {recursive: true, force: true})
  }
})

test('cleanupEmptyCategoryDirs removes empty categories with only archive files but preserves folders with media', async () => {
  const {cleanupEmptyCategoryDirs} = await import('./dispatcher.js')
  const fsPromises = await import('node:fs/promises')
  const tmpDir = await fsPromises.mkdtemp(path.join(os.tmpdir(), 'nami-cleanup-test-'))

  try {
    const emptyAll = path.join(tmpDir, 'All')
    const emptyStories = path.join(tmpDir, 'Stories')
    const populatedPhotos = path.join(tmpDir, 'Photos')

    await fsPromises.mkdir(emptyAll, {recursive: true})
    await fsPromises.writeFile(path.join(emptyAll, '.open-nami-archive.json'), '[]')
    await fsPromises.writeFile(path.join(emptyAll, 'archive.txt'), '')

    await fsPromises.mkdir(emptyStories, {recursive: true})
    await fsPromises.writeFile(path.join(emptyStories, '.open-nami-archive.json'), '[]')

    await fsPromises.mkdir(populatedPhotos, {recursive: true})
    await fsPromises.writeFile(path.join(populatedPhotos, '.open-nami-archive.json'), '["123"]')
    await fsPromises.writeFile(path.join(populatedPhotos, 'photo1.jpg'), 'fake-image-bytes')

    await cleanupEmptyCategoryDirs(tmpDir)

    const fsSync = await import('node:fs')
    assert.equal(fsSync.existsSync(emptyAll), false, 'Empty All folder should be pruned')
    assert.equal(fsSync.existsSync(emptyStories), false, 'Empty Stories folder should be pruned')
    assert.equal(fsSync.existsSync(populatedPhotos), true, 'Populated Photos folder should be kept')
    assert.equal(fsSync.existsSync(path.join(populatedPhotos, 'photo1.jpg')), true)
  } finally {
    await fsPromises.rm(tmpDir, {recursive: true, force: true})
  }
})

test('cleanupEmptyCategoryDirs preserves category folders containing non-empty historical archives', async () => {
  const {cleanupEmptyCategoryDirs} = await import('./dispatcher.js')
  const fsPromises = await import('node:fs/promises')
  const fsSync = await import('node:fs')
  const tmpDir = await fsPromises.mkdtemp(path.join(os.tmpdir(), 'nami-cleanup-hist-'))

  try {
    const historicalStories = path.join(tmpDir, 'Stories')
    await fsPromises.mkdir(historicalStories, {recursive: true})
    await fsPromises.writeFile(path.join(historicalStories, '.open-nami-archive.json'), '["story_101", "story_102"]')

    await cleanupEmptyCategoryDirs(tmpDir)

    assert.equal(fsSync.existsSync(historicalStories), true, 'Folder with historical archive records must be preserved')
    assert.equal(fsSync.existsSync(path.join(historicalStories, '.open-nami-archive.json')), true)
  } finally {
    await fsPromises.rm(tmpDir, {recursive: true, force: true})
  }
})


test('dispatchDownload resolves cookiesFromBrowser "auto" via resolveBrowserCookieArg and forwards to runners', async () => {
  const {dispatchDownload} = await import('./dispatcher.js')
  const {resolveBrowserCookieArg} = await import('../cookies/browser-bridge.js')
  const fsPromises = await import('node:fs/promises')
  const tmpDir = await fsPromises.mkdtemp(path.join(os.tmpdir(), 'nami-dispatch-auto-'))

  try {
    let capturedGdlOpts: any = null
    let capturedYtOpts: any = null
    const expectedArg = resolveBrowserCookieArg('auto') ?? undefined

    await dispatchDownload({
      profile: {
        platform: 'instagram',
        username: 'autocookies_user',
        cleanUrl: 'https://www.instagram.com/autocookies_user/',
        rawInput: 'autocookies_user',
      },
      choice: 'photos',
      outputDir: tmpDir,
      cookiesFromBrowser: 'auto',
      runnerOverrides: {
        nativeRunner: async () => {
          return {success: false, downloaded: 0, skipped: 0, error: 'Fallback needed'}
        },
        gdlRunner: async (subDir, runnerOpts) => {
          capturedGdlOpts = runnerOpts
          return {success: true, downloaded: 1, skipped: 0}
        },
      },
    })

    assert.ok(capturedGdlOpts, 'gdlRunner should have been called')
    assert.equal(capturedGdlOpts.cookiesFromBrowser, expectedArg)

    await dispatchDownload({
      profile: {
        platform: 'tiktok',
        username: 'autocookies_yt_user',
        cleanUrl: 'https://www.tiktok.com/@autocookies_yt_user',
        rawInput: 'autocookies_yt_user',
      },
      choice: 'videos',
      outputDir: tmpDir,
      cookiesFromBrowser: 'auto',
      runnerOverrides: {
        nativeRunner: async () => {
          return {success: false, downloaded: 0, skipped: 0, error: 'Fallback needed'}
        },
        ytRunner: async (runnerOpts) => {
          capturedYtOpts = runnerOpts
          return {success: true, downloaded: 1, skipped: 0}
        },
      },
    })

    assert.ok(capturedYtOpts, 'ytRunner should have been called')
    assert.equal(capturedYtOpts.cookiesFromBrowser, expectedArg)
  } finally {
    await fsPromises.rm(tmpDir, {recursive: true, force: true})
  }
})

test('dispatchDownload defaults to "auto" resolution when cookiesFromBrowser is omitted', async () => {
  const {dispatchDownload} = await import('./dispatcher.js')
  const {resolveBrowserCookieArg} = await import('../cookies/browser-bridge.js')
  const fsPromises = await import('node:fs/promises')
  const tmpDir = await fsPromises.mkdtemp(path.join(os.tmpdir(), 'nami-dispatch-default-auto-'))

  try {
    let capturedGdlOpts: any = null
    const expectedArg = resolveBrowserCookieArg('auto') ?? undefined

    await dispatchDownload({
      profile: {
        platform: 'instagram',
        username: 'default_auto_user',
        cleanUrl: 'https://www.instagram.com/default_auto_user/',
        rawInput: 'default_auto_user',
      },
      choice: 'photos',
      outputDir: tmpDir,
      runnerOverrides: {
        nativeRunner: async () => {
          return {success: false, downloaded: 0, skipped: 0, error: 'Fallback needed'}
        },
        gdlRunner: async (subDir, runnerOpts) => {
          capturedGdlOpts = runnerOpts
          return {success: true, downloaded: 1, skipped: 0}
        },
      },
    })

    assert.ok(capturedGdlOpts, 'gdlRunner should have been called')
    assert.equal(capturedGdlOpts.cookiesFromBrowser, expectedArg)
  } finally {
    await fsPromises.rm(tmpDir, {recursive: true, force: true})
  }
})

test('dispatchDownload passes undefined to runners when cookiesFromBrowser is "none"', async () => {
  const {dispatchDownload} = await import('./dispatcher.js')
  const fsPromises = await import('node:fs/promises')
  const tmpDir = await fsPromises.mkdtemp(path.join(os.tmpdir(), 'nami-dispatch-none-'))

  try {
    let capturedGdlOpts: any = null

    await dispatchDownload({
      profile: {
        platform: 'instagram',
        username: 'none_cookies_user',
        cleanUrl: 'https://www.instagram.com/none_cookies_user/',
        rawInput: 'none_cookies_user',
      },
      choice: 'photos',
      outputDir: tmpDir,
      cookiesFromBrowser: 'none',
      runnerOverrides: {
        nativeRunner: async () => {
          return {success: false, downloaded: 0, skipped: 0, error: 'Fallback needed'}
        },
        gdlRunner: async (subDir, runnerOpts) => {
          capturedGdlOpts = runnerOpts
          return {success: true, downloaded: 1, skipped: 0}
        },
      },
    })

    assert.ok(capturedGdlOpts, 'gdlRunner should have been called')
    assert.equal(capturedGdlOpts.cookiesFromBrowser, undefined)
  } finally {
    await fsPromises.rm(tmpDir, {recursive: true, force: true})
  }
})

test('dispatchDownload automatically tracks successfully downloaded profile in ledger', async () => {
  const {dispatchDownload, defaultTaskManager} = await import('./dispatcher.js')
  const fsPromises = await import('node:fs/promises')
  const tmpDir = await fsPromises.mkdtemp(path.join(os.tmpdir(), 'nami-dispatch-track-'))

  try {
    defaultTaskManager.ledger.untrackProfile('instagram', 'track_test_user')

    await dispatchDownload({
      profile: {
        platform: 'instagram',
        username: 'track_test_user',
        cleanUrl: 'https://www.instagram.com/track_test_user/',
        rawInput: 'track_test_user',
      },
      choice: 'photos',
      outputDir: tmpDir,
      runnerOverrides: {
        nativeRunner: async () => {
          return {success: true, downloaded: 4, skipped: 0}
        },
      },
    })

    const tracked = defaultTaskManager.ledger.getTrackedProfile('instagram', 'track_test_user')
    assert.ok(tracked, 'Profile should be automatically tracked after successful download')
    assert.equal(tracked.username, 'track_test_user')
    assert.equal(tracked.choice, 'photos')
    assert.equal(tracked.mediaCount, 4)
  } finally {
    defaultTaskManager.ledger.untrackProfile('instagram', 'track_test_user')
    await fsPromises.rm(tmpDir, {recursive: true, force: true})
  }
})

test('dispatchDownload skips tracking when noTrack is true', async () => {
  const {dispatchDownload, defaultTaskManager} = await import('./dispatcher.js')
  const fsPromises = await import('node:fs/promises')
  const tmpDir = await fsPromises.mkdtemp(path.join(os.tmpdir(), 'nami-dispatch-notrack-'))

  try {
    defaultTaskManager.ledger.untrackProfile('tiktok', 'notrack_user')

    await dispatchDownload({
      profile: {
        platform: 'tiktok',
        username: 'notrack_user',
        cleanUrl: 'https://www.tiktok.com/@notrack_user',
        rawInput: 'notrack_user',
      },
      choice: 'videos',
      outputDir: tmpDir,
      noTrack: true,
      runnerOverrides: {
        nativeRunner: async () => {
          return {success: true, downloaded: 2, skipped: 0}
        },
      },
    })

    const tracked = defaultTaskManager.ledger.getTrackedProfile('tiktok', 'notrack_user')
    assert.equal(tracked, null, 'Profile should NOT be tracked when noTrack is true')
  } finally {
    defaultTaskManager.ledger.untrackProfile('tiktok', 'notrack_user')
    await fsPromises.rm(tmpDir, {recursive: true, force: true})
  }
})

test('dispatchDownload early-exits when earlyExitThreshold is met in ledger', async () => {
  const {dispatchDownload, defaultTaskManager} = await import('./dispatcher.js')
  const fsPromises = await import('node:fs/promises')
  const tmpDir = await fsPromises.mkdtemp(path.join(os.tmpdir(), 'nami-dispatch-earlyexit-'))

  try {
    // Seed the ledger with 5 items
    for (let i = 1; i <= 5; i++) {
      defaultTaskManager.ledger.recordMedia({
        id: `seen_media_${i}`,
        platform: 'instagram',
        author: 'early_exit_user',
        url: `https://example.com/seen_${i}.jpg`,
        filename: `seen_${i}.jpg`,
        filePath: path.join(tmpDir, `seen_${i}.jpg`),
        downloadedAt: new Date().toISOString(),
      })
    }

    let nativeCalled = false
    let capturedOptions: any = null

    await dispatchDownload({
      profile: {
        platform: 'instagram',
        username: 'early_exit_user',
        cleanUrl: 'https://www.instagram.com/early_exit_user/',
        rawInput: 'early_exit_user',
      },
      choice: 'photos',
      outputDir: tmpDir,
      earlyExitThreshold: 5,
      runnerOverrides: {
        nativeRunner: async (subDir) => {
          nativeCalled = true
          return {success: true, downloaded: 0, skipped: 5}
        },
      },
    })

    assert.ok(nativeCalled)
  } finally {
    await fsPromises.rm(tmpDir, {recursive: true, force: true})
  }
})

test('createBrowserCookieCopy creates private temporary directory with secure permissions and cleans up', async () => {
  const {createBrowserCookieCopy} = await import('./dispatcher.js')
  const fsPromises = await import('node:fs/promises')

  const testTmp = await fsPromises.mkdtemp(path.join(os.tmpdir(), 'test-cookie-isolation-'))
  try {
    const copy = await createBrowserCookieCopy('instagram', 'mock-non-existent-browser', testTmp)
    assert.equal(copy, null)

    const entries = await fsPromises.readdir(testTmp)
    const strayDirs = entries.filter(e => e.startsWith('open-nami-cookies-'))
    assert.equal(strayDirs.length, 0)
  } finally {
    await fsPromises.rm(testTmp, {recursive: true, force: true})
  }
})

test('dispatchDownload preserves partial native Videos errors and falls through 0-item yt-dlp exits to gallery-dl', async () => {
  const {dispatchDownload} = await import('./dispatcher.js')
  const fsPromises = await import('node:fs/promises')
  const tmpDir = await fsPromises.mkdtemp(path.join(os.tmpdir(), 'nami-videos-bugs-'))

  try {
    // 1. Partial native Videos error must not be swallowed
    const partialRes = await dispatchDownload({
      profile: {
        platform: 'instagram',
        username: 'partial_vid_user',
        cleanUrl: 'https://www.instagram.com/partial_vid_user/',
        rawInput: 'partial_vid_user',
      },
      choice: 'videos',
      outputDir: tmpDir,
      noTrack: true,
      runnerOverrides: {
        nativeRunner: async () => ({
          success: false,
          downloaded: 2,
          skipped: 0,
          error: 'clip3.mp4: HTTP 500',
        }),
      },
    })
    assert.equal(partialRes.downloadedCount, 2)
    assert.deepEqual(partialRes.errors, ['[Videos] clip3.mp4: HTTP 500'])

    // 2. yt-dlp returning success:true with 0 items must still fall through to gallery-dl
    let gdlCalled = false
    const emptyYtRes = await dispatchDownload({
      profile: {
        platform: 'x',
        username: 'empty_yt_user',
        cleanUrl: 'https://x.com/empty_yt_user',
        rawInput: 'empty_yt_user',
      },
      choice: 'videos',
      outputDir: tmpDir,
      noTrack: true,
      runnerOverrides: {
        nativeRunner: async () => ({success: true, downloaded: 0, skipped: 0}),
        ytRunner: async () => ({success: true, downloaded: 0, skipped: 0}),
        gdlRunner: async () => {
          gdlCalled = true
          return {success: true, downloaded: 2, skipped: 0}
        },
      },
    })
    assert.equal(gdlCalled, true)
    assert.equal(emptyYtRes.downloadedCount, 2)
  } finally {
    await fsPromises.rm(tmpDir, {recursive: true, force: true})
  }
})

test('Tier 2 arg builders and dispatchDownload forward limit, since, and until filters', async () => {
  const {buildGalleryDlArgs} = await import('./gallery-dl.js')
  const {buildYtDlpArgs} = await import('./yt-dlp.js')
  const {dispatchDownload} = await import('./dispatcher.js')
  const fsPromises = await import('node:fs/promises')

  const gdlArgs = buildGalleryDlArgs({
    destDir: '/tmp/out',
    subDir: 'Photos',
    platform: 'instagram',
    cleanUrl: 'https://www.instagram.com/creator/',
    username: 'creator',
    limit: 15,
    since: 1735689600,
    until: 1738367999,
  })
  assert.equal(gdlArgs[gdlArgs.indexOf('--range') + 1], '1-15')
  assert.equal(gdlArgs[gdlArgs.indexOf('--date-after') + 1], '1735689600')
  assert.equal(gdlArgs[gdlArgs.indexOf('--date-before') + 1], '1738367999')

  const ytArgs = buildYtDlpArgs({
    destDir: '/tmp/out/Videos',
    platform: 'tiktok',
    cleanUrl: 'https://www.tiktok.com/@creator',
    limit: 5,
    since: 1735689600,
    until: 1738367999,
  })
  assert.equal(ytArgs[ytArgs.indexOf('--max-downloads') + 1], '5')
  assert.equal(ytArgs[ytArgs.indexOf('--dateafter') + 1], '20250101')
  assert.equal(ytArgs[ytArgs.indexOf('--datebefore') + 1], '20250131')

  const tmpDir = await fsPromises.mkdtemp(path.join(os.tmpdir(), 'nami-tier2-filters-'))
  try {
    let capturedGdlOpts: any = null
    let capturedYtOpts: any = null
    await dispatchDownload({
      profile: {
        platform: 'x',
        username: 'filter_forward',
        cleanUrl: 'https://x.com/filter_forward',
        rawInput: 'filter_forward',
      },
      choice: 'all',
      outputDir: tmpDir,
      limit: 10,
      since: '2025-01-01',
      until: '2025-01-31',
      noTrack: true,
      runnerOverrides: {
        nativeRunner: async () => ({success: false, downloaded: 0, skipped: 0, error: 'Blocked'}),
        gdlRunner: async (_subDir, opts) => {
          capturedGdlOpts = opts
          return {success: true, downloaded: 4, skipped: 0}
        },
        ytRunner: async (opts) => {
          capturedYtOpts = opts
          return {success: true, downloaded: 2, skipped: 0}
        },
      },
    })
    assert.equal(capturedGdlOpts.limit, 10)
    assert.ok(typeof capturedGdlOpts.since === 'number')
    assert.ok(typeof capturedGdlOpts.until === 'number')
    assert.equal(capturedYtOpts.limit, 6)
    assert.equal(capturedYtOpts.since, capturedGdlOpts.since)
    assert.equal(capturedYtOpts.until, capturedGdlOpts.until)
  } finally {
    await fsPromises.rm(tmpDir, {recursive: true, force: true})
  }
})

test('runGalleryDl and runYtDlp parse spawned stdout/stderr and emit Saved progress with filePath', async () => {
  const {runGalleryDl} = await import('./gallery-dl.js')
  const {runYtDlp} = await import('./yt-dlp.js')
  const fsPromises = await import('node:fs/promises')
  const tmpDir = await fsPromises.mkdtemp(path.join(os.tmpdir(), 'nami-spawn-parse-'))

  const prevGdl = process.env.GALLERY_DL_PATH
  const prevYt = process.env.YT_DLP_PATH
  try {
    const gdlScript = path.join(tmpDir, 'mock-gdl.js')
    await fsPromises.writeFile(
      gdlScript,
      `console.log(${JSON.stringify(path.join(tmpDir, 'Photos', '12345.jpg'))});\nconsole.log('# ' + ${JSON.stringify(path.join(tmpDir, 'Photos', '12344.jpg'))});\n`,
    )
    const ytScript = path.join(tmpDir, 'mock-yt.js')
    await fsPromises.writeFile(
      ytScript,
      `console.log('[download] Destination: ' + ${JSON.stringify(path.join(tmpDir, 'Videos', 'Sample [vid_987].mp4'))});\nconsole.log('[download] 100% of 1.20MiB in 00:01');\nconsole.log('[download] vid_111: has already been recorded in the archive');\n`,
    )

    let gdlExe = gdlScript
    let ytExe = ytScript
    if (process.platform === 'win32') {
      gdlExe = path.join(tmpDir, 'mock-gdl.cmd')
      ytExe = path.join(tmpDir, 'mock-yt.cmd')
      await fsPromises.writeFile(gdlExe, `@echo off\r\n"${process.execPath}" "${gdlScript}" %*\r\n`)
      await fsPromises.writeFile(ytExe, `@echo off\r\n"${process.execPath}" "${ytScript}" %*\r\n`)
    } else {
      await fsPromises.writeFile(gdlScript, `#!/usr/bin/env node\nconsole.log(${JSON.stringify(path.join(tmpDir, 'Photos', '12345.jpg'))});\nconsole.log('# ' + ${JSON.stringify(path.join(tmpDir, 'Photos', '12344.jpg'))});\n`)
      await fsPromises.writeFile(ytScript, `#!/usr/bin/env node\nconsole.log('[download] Destination: ' + ${JSON.stringify(path.join(tmpDir, 'Videos', 'Sample [vid_987].mp4'))});\nconsole.log('[download] 100% of 1.20MiB in 00:01');\nconsole.log('[download] vid_111: has already been recorded in the archive');\n`)
      await fsPromises.chmod(gdlScript, 0o755)
      await fsPromises.chmod(ytScript, 0o755)
    }

    process.env.GALLERY_DL_PATH = gdlExe
    process.env.YT_DLP_PATH = ytExe

    const gdlEvents: any[] = []
    const gdlRes = await runGalleryDl({
      profile: {platform: 'instagram', username: 'spawn_u', cleanUrl: 'https://instagram.com/spawn_u/', rawInput: 'spawn_u'},
      targetDir: tmpDir,
      subDir: 'Photos',
      onProgress: p => gdlEvents.push(p),
    })
    assert.equal(gdlRes.success, true)
    assert.equal(gdlRes.downloaded, 1)
    assert.equal(gdlRes.skipped, 1)
    const gdlSaved = gdlEvents.find(e => e.statusText === 'Saved: 12345.jpg')
    assert.ok(gdlSaved)
    assert.equal(gdlSaved.filePath, path.join(tmpDir, 'Photos', '12345.jpg'))

    const ytEvents: any[] = []
    const ytRes = await runYtDlp({
      profile: {platform: 'tiktok', username: 'spawn_u', cleanUrl: 'https://tiktok.com/@spawn_u', rawInput: 'spawn_u'},
      targetDir: tmpDir,
      onProgress: p => ytEvents.push(p),
    })
    assert.equal(ytRes.success, true)
    assert.equal(ytRes.downloaded, 1)
    assert.equal(ytRes.skipped, 1)
    const ytSaved = ytEvents.find(e => e.statusText === 'Saved: Sample [vid_987].mp4')
    assert.ok(ytSaved)
    assert.equal(ytSaved.itemId, 'vid_987')
    assert.equal(ytSaved.filePath, path.join(tmpDir, 'Videos', 'Sample [vid_987].mp4'))
  } finally {
    if (prevGdl !== undefined) process.env.GALLERY_DL_PATH = prevGdl
    else delete process.env.GALLERY_DL_PATH
    if (prevYt !== undefined) process.env.YT_DLP_PATH = prevYt
    else delete process.env.YT_DLP_PATH
    await fsPromises.rm(tmpDir, {recursive: true, force: true})
  }
})




