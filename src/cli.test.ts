import { test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import fsPromises from 'node:fs/promises'
import path from 'node:path'
import os from 'node:os'
import { MediaLedger } from './lib/engines/storage/ledger.js'
import {
  formatTrackedProfilesTable,
  handleListCommand,
  handleUntrackCommand,
  handlePullCli,
  parseCliArgs,
  resolveDirectDownloadProfile,
} from './cli.js'

test('formatTrackedProfilesTable renders empty notice when no profiles exist', () => {
  const output = formatTrackedProfilesTable([])
  assert.ok(output.includes('No tracked profiles found'))
})

test('formatTrackedProfilesTable formats tracked profiles in a clean tabular view', () => {
  const output = formatTrackedProfilesTable([
    {
      platform: 'instagram',
      username: 'selenagomez',
      profileUrl: 'https://instagram.com/selenagomez',
      targetDir: '/downloads/instagram/selenagomez',
      choice: 'photos',
      lastPulledAt: '2026-10-30T10:00:00Z',
      mediaCount: 42,
      status: 'ok',
    },
    {
      platform: 'tiktok',
      username: 'charlidamelio',
      profileUrl: 'https://tiktok.com/@charlidamelio',
      targetDir: '/downloads/tiktok/charlidamelio',
      choice: 'videos',
      lastPulledAt: '2026-10-29T18:00:00Z',
      mediaCount: 18,
    },
  ])

  assert.ok(output.includes('selenagomez'))
  assert.ok(output.includes('charlidamelio'))
  assert.ok(output.includes('instagram'))
  assert.ok(output.includes('tiktok'))
  assert.ok(output.includes('42'))
})

test('handleUntrackCommand removes profile from registry and strictly preserves files on disk', async () => {
  const tmpDir = await fsPromises.mkdtemp(path.join(os.tmpdir(), 'nami-cli-untrack-'))
  const dbFile = path.join(tmpDir, 'test-untrack.db')
  const ledger = new MediaLedger(dbFile)

  try {
    const profileDir = path.join(tmpDir, 'instagram', 'creator_to_untrack')
    await fsPromises.mkdir(profileDir, { recursive: true })
    const sampleFile = path.join(profileDir, 'photo_1.jpg')
    await fsPromises.writeFile(sampleFile, 'image bytes', 'utf-8')

    ledger.trackProfile({
      platform: 'instagram',
      username: 'creator_to_untrack',
      profileUrl: 'https://instagram.com/creator_to_untrack',
      targetDir: profileDir,
      choice: 'photos',
      lastPulledAt: '2026-10-30T00:00:00Z',
      mediaCount: 1,
    })

    assert.equal(ledger.getTrackedProfiles().length, 1)

    // Test missing argument
    const emptyRes = handleUntrackCommand(undefined, ledger)
    assert.equal(emptyRes.success, false)
    assert.ok(emptyRes.message.includes('provide a username'))

    // Test non-existent profile
    const nonExistentRes = handleUntrackCommand('nobody', ledger)
    assert.equal(nonExistentRes.success, false)
    assert.ok(nonExistentRes.message.includes('not in the tracked registry'))

    // Test successful untrack
    const okRes = handleUntrackCommand('creator_to_untrack', ledger)
    assert.equal(okRes.success, true)
    assert.ok(okRes.message.includes('Untracked @creator_to_untrack'))
    assert.ok(okRes.message.includes('preserved on disk'))

    // Verify registry is empty
    assert.equal(ledger.getTrackedProfiles().length, 0)

    // Verify file still exists on disk
    assert.ok(fs.existsSync(sampleFile), 'Downloaded media file MUST remain untouched on disk')

    // Test untrack --all
    ledger.trackProfile({
      platform: 'instagram',
      username: 'multi_one',
      profileUrl: 'https://instagram.com/multi_one',
      targetDir: profileDir,
      choice: 'photos',
      lastPulledAt: '2026-10-30T00:00:00Z',
      mediaCount: 5,
    })
    ledger.trackProfile({
      platform: 'tiktok',
      username: 'multi_two',
      profileUrl: 'https://tiktok.com/@multi_two',
      targetDir: profileDir,
      choice: 'videos',
      lastPulledAt: '2026-10-30T00:00:00Z',
      mediaCount: 10,
    })
    assert.equal(ledger.getTrackedProfiles().length, 2)

    const allRes = handleUntrackCommand('--all', ledger)
    assert.equal(allRes.success, true)
    assert.ok(allRes.message.includes('Cleared 2 tracked profiles'))
    assert.equal(ledger.getTrackedProfiles().length, 0)
    assert.ok(fs.existsSync(sampleFile), 'Downloaded media file MUST remain untouched after clear-all')
  } finally {
    ledger.close()
    await fsPromises.rm(tmpDir, { recursive: true, force: true })
  }
})

test('handleListCommand formats tracked profiles from ledger', async () => {
  const tmpDir = await fsPromises.mkdtemp(path.join(os.tmpdir(), 'nami-cli-list-'))
  const dbFile = path.join(tmpDir, 'test-list.db')
  const ledger = new MediaLedger(dbFile)

  try {
    const emptyOut = handleListCommand(ledger)
    assert.ok(emptyOut.includes('No tracked profiles found'))

    ledger.trackProfile({
      platform: 'instagram',
      username: 'samplecreator',
      profileUrl: 'https://instagram.com/samplecreator',
      targetDir: '/tmp/samplecreator',
      choice: 'photos',
      lastPulledAt: '2026-10-30T10:00:00Z',
      mediaCount: 12,
    })

    const populatedOut = handleListCommand(ledger)
    assert.ok(populatedOut.includes('samplecreator'))
    assert.ok(populatedOut.includes('instagram'))
    assert.ok(populatedOut.includes('12'))
  } finally {
    ledger.close()
    await fsPromises.rm(tmpDir, { recursive: true, force: true })
  }
})

test('handlePullCli handles empty registry with code 0', async () => {
  const tmpDir = await fsPromises.mkdtemp(path.join(os.tmpdir(), 'nami-cli-pull-'))
  const dbFile = path.join(tmpDir, 'test-pull.db')
  const ledger = new MediaLedger(dbFile)

  try {
    const code = await handlePullCli([], ledger)
    assert.equal(code, 0)
  } finally {
    ledger.close()
    await fsPromises.rm(tmpDir, { recursive: true, force: true })
  }
})

test('shouldRunDirectDownload returns true when target and choice are passed regardless of TTY', async () => {
  const {shouldRunDirectDownload} = await import('./cli.js')
  assert.equal(shouldRunDirectDownload('photos', 'https://instagram.com/user'), true)
  assert.equal(shouldRunDirectDownload('videos', 'user'), true)
  assert.equal(shouldRunDirectDownload('all', 'user'), true)
  assert.equal(shouldRunDirectDownload(undefined, 'https://instagram.com/user'), false)
  assert.equal(shouldRunDirectDownload('photos', undefined), false)
})

test('parseCliArgs parses flags and leaves writeMetadata and themeMode undefined unless specified', () => {
  const bare = parseCliArgs(['@creator', '--photos', '-o', './out'])
  assert.equal(bare.initialInput, '@creator')
  assert.equal(bare.initialChoice, 'photos')
  assert.equal(bare.outputDir, './out')
  assert.equal(bare.writeMetadata, undefined)
  assert.equal(bare.themeMode, undefined)
  assert.equal(bare.cliPlatform, undefined)

  const explicit = parseCliArgs([
    '@creator',
    '-p', 'tiktok',
    '--videos',
    '--output=/data/archive',
    '--write-metadata',
    '--theme=dark',
    '-l', '25',
  ])
  assert.equal(explicit.cliPlatform, 'tiktok')
  assert.equal(explicit.initialChoice, 'videos')
  assert.equal(explicit.outputDir, '/data/archive')
  assert.equal(explicit.writeMetadata, true)
  assert.equal(explicit.themeMode, 'dark')
  assert.equal(explicit.limit, 25)

  const badPlat = parseCliArgs(['@creator', '-p', 'youtube', '--photos'])
  assert.equal(badPlat.invalidPlatform, 'youtube')
})

test('resolveDirectDownloadProfile resolves @handle with -p override or defaults to instagram', () => {
  const tiktok = resolveDirectDownloadProfile('@creator', 'tiktok')
  assert.equal(tiktok.profile.platform, 'tiktok')
  assert.equal(tiktok.profile.username, 'creator')
  assert.equal(tiktok.profile.cleanUrl, 'https://www.tiktok.com/@creator')
  assert.equal(tiktok.defaultedToInstagram, false)

  const defaulted = resolveDirectDownloadProfile('@creator')
  assert.equal(defaulted.profile.platform, 'instagram')
  assert.equal(defaulted.profile.username, 'creator')
  assert.equal(defaulted.profile.cleanUrl, 'https://www.instagram.com/creator/')
  assert.equal(defaulted.defaultedToInstagram, true)

  const invalid = resolveDirectDownloadProfile('https://unsupported.example.com/creator')
  assert.equal(invalid.profile.platform, 'unknown')
  assert.equal(invalid.profile.cleanUrl, '')
})

