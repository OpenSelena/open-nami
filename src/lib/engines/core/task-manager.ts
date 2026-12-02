import path from 'node:path'
import fs from 'node:fs/promises'
import fsSync from 'node:fs'
import { EngineEventBus } from './event-bus.js'
import { MediaLedger } from '../storage/ledger.js'
import { extractArchiveItemIds } from '../storage/disk-sync.js'
import {
  expandPath,
  resolveDownloadBaseDir,
  resolveDefaultDownloadDir,
} from './download-dirs.js'

export {
  expandPath,
  resolveDownloadBaseDir,
  resolveDefaultDownloadDir,
}

export async function cleanupEmptyCategoryDirs(targetDir: string): Promise<void> {
  const candidateDirs = ['All', 'Stories', 'Highlights', 'Photos', 'Videos']
  for (const dirName of candidateDirs) {
    const fullPath = path.join(targetDir, dirName)
    try {
      if (!fsSync.existsSync(fullPath)) continue
      const entries = await fs.readdir(fullPath)
      const nonArchiveEntries = entries.filter(
        e =>
          e !== '.open-nami-archive.json' &&
          e !== 'archive.txt' &&
          e !== 'archive_yt-dlp.txt' &&
          e !== 'archive_gallery-dl.sqlite3',
      )
      if (nonArchiveEntries.length === 0) {
        let hasArchiveIds = false
        for (const entry of entries) {
          const entryPath = path.join(fullPath, entry)
          if (entry === '.open-nami-archive.json') {
            try {
              const raw = await fs.readFile(entryPath, 'utf-8')
              const parsed = JSON.parse(raw)
              if (Array.isArray(parsed) && parsed.length > 0) {
                hasArchiveIds = true
                break
              }
            } catch {}
          } else if (entry === 'archive.txt' || entry === 'archive_yt-dlp.txt') {
            try {
              const raw = await fs.readFile(entryPath, 'utf-8')
              if (raw.trim().length > 0) {
                hasArchiveIds = true
                break
              }
            } catch {}
          } else if (entry === 'archive_gallery-dl.sqlite3') {
            if (extractArchiveItemIds(fullPath).length > 0) {
              hasArchiveIds = true
              break
            }
          }
        }

        if (!hasArchiveIds) {
          for (const entry of entries) {
            try {
              await fs.unlink(path.join(fullPath, entry))
            } catch {}
          }
          await fs.rmdir(fullPath).catch(() => {})
        }
      }
    } catch {}
  }
}

export class TaskManager {
  readonly events: EngineEventBus
  private _ledger?: MediaLedger

  constructor(eventBus?: EngineEventBus, ledger?: MediaLedger) {
    this.events = eventBus || new EngineEventBus()
    this._ledger = ledger
  }

  get ledger(): MediaLedger {
    if (!this._ledger) {
      this._ledger = new MediaLedger()
    }
    return this._ledger
  }

  hasInitializedLedger(): boolean {
    return Boolean(this._ledger)
  }

  close(): void {
    if (this._ledger) {
      this._ledger.close()
      this._ledger = undefined
    }
  }
}

export const defaultTaskManager = new TaskManager()
