import fs from 'node:fs'
import path from 'node:path'
import {getOpenNamiBinDir} from './fetcher.js'

export interface ResolvedEngineCommand {
  command: string
  baseArgs: string[]
}

export function findExecutable(binName: string, pathEnv: string = process.env.PATH || ''): string | null {
  if (!pathEnv) return null
  const delimiter = path.delimiter
  const dirs = pathEnv.split(delimiter).filter(Boolean)
  const isWin = process.platform === 'win32'
  const extensions = isWin ? ['.exe', '.cmd', '.bat', ''] : ['']

  for (const dir of dirs) {
    for (const ext of extensions) {
      const fullPath = path.join(dir, `${binName}${ext}`)
      try {
        if (fs.existsSync(fullPath)) {
          const stat = fs.statSync(fullPath)
          if (stat.isFile()) {
            return fullPath
          }
        }
      } catch {}
    }
  }
  return null
}

export function resolveEngineCommand(
  engine: 'gallery-dl' | 'yt-dlp',
  options: {
    findExe?: (name: string) => string | null
    env?: NodeJS.ProcessEnv
  } = {},
): ResolvedEngineCommand {
  const env = options.env ?? process.env
  const finder = options.findExe ?? (name => findExecutable(name, env.PATH))

  const customOverride =
    engine === 'gallery-dl'
      ? env.GALLERY_DL_PATH || env.GALLERY_DL_BINARY
      : env.YT_DLP_PATH || env.YT_DLP_BINARY

  if (customOverride && customOverride.trim()) {
    return {
      command: customOverride.trim(),
      baseArgs: [],
    }
  }

  const binDir = getOpenNamiBinDir(env)
  const isWin = process.platform === 'win32'
  const localBin = path.join(binDir, `${engine}${isWin ? '.exe' : ''}`)
  try {
    if (fs.existsSync(localBin)) {
      const stat = fs.statSync(localBin)
      if (stat.isFile()) {
        return {
          command: localBin,
          baseArgs: [],
        }
      }
    }
  } catch {}

  const standalone = finder(engine)
  if (standalone) {
    return {
      command: standalone,
      baseArgs: [],
    }
  }

  const moduleName = engine === 'gallery-dl' ? 'gallery_dl' : 'yt_dlp'

  const pythonExe = finder('python')
  if (pythonExe) {
    return {
      command: pythonExe,
      baseArgs: ['-m', moduleName],
    }
  }

  const python3Exe = finder('python3')
  if (python3Exe) {
    return {
      command: python3Exe,
      baseArgs: ['-m', moduleName],
    }
  }

  return {
    command: 'python',
    baseArgs: ['-m', moduleName],
  }
}

export function buildResolvedEngineCommand(
  engine: 'gallery-dl' | 'yt-dlp',
  ensuredCommand: string,
  findExe: (name: string) => string | null = findExecutable,
): ResolvedEngineCommand {
  const trimmed = ensuredCommand.trim()
  if (trimmed === 'python' || trimmed === 'python3') {
    const moduleName = engine === 'gallery-dl' ? 'gallery_dl' : 'yt_dlp'
    return {
      command: findExe(trimmed) || trimmed,
      baseArgs: ['-m', moduleName],
    }
  }
  return {
    command: trimmed,
    baseArgs: [],
  }
}
