import test from 'node:test'
import assert from 'node:assert/strict'
import React from 'react'
import {PassThrough} from 'node:stream'
import {render} from 'ink'
import {WatcherView} from './watcher-view.js'
import type {Theme} from '../../theme.js'

const testTheme: Theme = {
  mode: 'dark',
  primary: '#ffffff',
  gray: '#a1a1aa',
  dark: '#18181b',
  background: '#18181b',
  dimSecondary: false,
  inverseButton: false,
}

test('WatcherView is exported as a function component', () => {
  assert.equal(typeof WatcherView, 'function')
})

test('WatcherView renders radar status and control buttons', async () => {
  let output = ''
  const stream = new PassThrough()
  stream.on('data', chunk => {
    output += chunk.toString()
  })
  const instance = render(
    React.createElement(WatcherView, {
      onBack: () => {},
      theme: testTheme,
      gapComponent: () => null,
      defaultChoice: 'photos',
      defaultWriteMetadata: true,
      readClipboardFn: () => '',
    }),
    {stdout: Object.assign(stream, {columns: 100, rows: 40}) as any, debug: true},
  )

  try {
    await instance.waitUntilRenderFlush()
    const normalized = output.replace(/\s+/g, ' ')
    assert.ok(normalized.includes('RADAR ACTIVE'))
    assert.ok(normalized.includes('PHOTOS'))
    assert.ok(normalized.includes('ON'))
    assert.ok(normalized.includes('Open Folder'))
  } finally {
    instance.unmount()
  }
})
