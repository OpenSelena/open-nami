import React, {useState, useCallback, useRef, useEffect, useMemo} from 'react'
import {Box, Text, useApp, useInput, useStdout} from 'ink'
import Spinner from 'ink-spinner'
import {FullScreen} from './components/fullscreen.js'
import {Logo} from './components/logo.js'
import {Shortcuts} from './components/shortcuts.js'
import {InputView} from './components/views/input-view.js'
import {PlatformView, PLATFORM_OPTIONS} from './components/views/platform-view.js'
import {ProbingView} from './components/views/probing-view.js'
import {PickingView, getPickingOptions, type PickingOptions} from './components/views/picking-view.js'
import {DownloadingView} from './components/views/downloading-view.js'
import {CompletionView} from './components/views/completion-view.js'
import {ErrorView} from './components/views/error-view.js'
import {SettingsView, type SettingsField} from './components/views/settings-view.js'
import {WatcherView} from './components/views/watcher-view.js'
import {BatchView} from './components/views/batch-view.js'
import {PullView} from './components/views/pull-view.js'
import {ThemeProvider, useTheme, nextThemeMode, isThemeMode, type ThemeMode} from './theme.js'
import {
  parseProfileInput,
  buildCanonicalProfile,
  type ParsedProfile,
  type SupportedPlatform,
} from './lib/parser.js'
import {dispatchDownload, resolveDefaultDownloadDir, defaultTaskManager} from './lib/engines/dispatcher.js'
import {readClipboard} from './lib/clipboard.js'
import {revealInFileManager, openBrowser} from './lib/reveal.js'
import {clickTargetAt, findFrameRow, frameRowSpan, type ClickTarget} from './lib/click-map.js'
import {useMouseClick} from './lib/use-mouse-click.js'
import {formatEngineError} from './lib/format.js'
import {loadConfig, type AppConfig} from './lib/config.js'
import {getCachedUpdateInfo, checkForUpdate, type UpdateCheckResult} from './lib/update-check.js'
import {getCachedAnnouncement, fetchAnnouncement, dismissAnnouncement, type Announcement} from './lib/announcements.js'
import {useEngineEvents} from './lib/engines/core/use-engine-events.js'
import type {MediaTarget, EngineProgress, EngineResult} from './lib/engines/types.js'

export const TAGLINE = 'grab any profile. paste. download. done.'
const DOWNLOAD_BUTTON = 'download'

const Gap = ({lines = 1}: {lines?: number}) => (
  <Box flexDirection="column" flexShrink={0}>
    {Array.from({length: lines}, (_, i) => (
      <Text key={i}> </Text>
    ))}
  </Box>
)

type AppPhase =
  | {name: 'input'; warning?: string}
  | {name: 'platform'; username: string; rawInput?: string}
  | {name: 'probing'; target: string; status: string}
  | {name: 'picking'; profile: ParsedProfile}
  | {
      name: 'downloading'
      profile: ParsedProfile
      choice?: MediaTarget
      progress?: EngineProgress
    }
  | {name: 'done'; profile: ParsedProfile; result: EngineResult}
  | {name: 'error'; message: string; hint?: string}
  | {name: 'settings'}
  | {name: 'watcher'}
  | {name: 'batch'}
  | {name: 'pull'}

export const HINTS: Record<AppPhase['name'], Array<[string, string]>> = {
  input: [
    ['↵', 'download'],
    ['^w', 'watcher'],
    ['^b', 'batch'],
    ['^s', 'settings'],
    ['^p', 'history'],
    ['^c', 'quit'],
  ],
  pull: [
    ['↑↓', 'navigate'],
    ['space', 'toggle'],
    ['a', 'all'],
    ['d', 'untrack'],
    ['c', 'clear all'],
    ['↵', 'pull'],
    ['esc', 'back'],
    ['^c', 'quit'],
  ],
  platform: [
    ['↑↓', 'choose'],
    ['↵', 'select'],
    ['esc', 'back'],
    ['^c', 'quit'],
  ],
  probing: [
    ['esc', 'cancel'],
    ['^c', 'quit'],
  ],
  picking: [
    ['↑↓', 'choose'],
    ['↵', 'download'],
    ['esc', 'back'],
    ['^c', 'quit'],
  ],
  downloading: [
    ['esc', 'cancel'],
    ['^c', 'quit'],
  ],
  done: [
    ['o', 'reveal'],
    ['↵', 'download another'],
    ['^c', 'quit'],
  ],
  error: [
    ['↵', 'try again'],
    ['^c', 'quit'],
  ],
  settings: [
    ['tab', 'switch field'],
    ['^s', 'save'],
    ['esc', 'back'],
    ['^c', 'quit'],
  ],
  watcher: [
    ['c', 'target'],
    ['m', 'sidecar'],
    ['o', 'open dir'],
    ['esc', 'back'],
    ['^c', 'quit'],
  ],
  batch: [
    ['tab', 'switch field'],
    ['c', 'target'],
    ['m', 'sidecar'],
    ['l', 'limit'],
    ['d', 'date'],
    ['r', 'resume'],
    ['↵', 'start'],
    ['esc', 'back'],
    ['^c', 'quit'],
  ],
}

export function App({
  initialInput,
  initialChoice,
  initialThemeMode,
  outputDir,
  since,
  until,
  limit,
  resume,
  writeMetadata,
  version = '1.0.0',
}: {
  initialInput?: string
  initialChoice?: MediaTarget
  initialThemeMode?: ThemeMode
  outputDir?: string
  since?: string | number | Date
  until?: string | number | Date
  limit?: number
  resume?: boolean
  writeMetadata?: boolean
  version?: string
}) {
  const [themeMode, setThemeMode] = useState<ThemeMode>(() => {
    if (initialThemeMode && isThemeMode(initialThemeMode)) return initialThemeMode
    const cfgTheme = loadConfig().theme
    return isThemeMode(cfgTheme) ? cfgTheme : 'auto'
  })
  const cycleTheme = useCallback(() => {
    setThemeMode(nextThemeMode)
  }, [])

  return (
    <ThemeProvider mode={themeMode}>
      <InnerApp
        initialInput={initialInput}
        initialChoice={initialChoice}
        outputDir={outputDir}
        since={since}
        until={until}
        limit={limit}
        resume={resume}
        writeMetadata={writeMetadata}
        version={version}
        cycleTheme={cycleTheme}
      />
    </ThemeProvider>
  )
}

function InnerApp({
  initialInput,
  initialChoice,
  outputDir,
  since,
  until,
  limit,
  resume,
  writeMetadata,
  version = '1.0.0',
  cycleTheme,
}: {
  initialInput?: string
  initialChoice?: MediaTarget
  outputDir?: string
  since?: string | number | Date
  until?: string | number | Date
  limit?: number
  resume?: boolean
  writeMetadata?: boolean
  version?: string
  cycleTheme: () => void
}) {
  const theme = useTheme()
  const {exit} = useApp()
  const {stdout} = useStdout()
  const engineEvents = useEngineEvents()

  const [config, setConfig] = useState<AppConfig>(() => loadConfig())
  const reloadConfig = useCallback(() => {
    setConfig(loadConfig())
  }, [])
  const settingsSaveRef = useRef<(() => void) | null>(null)
  const effectiveLimit = limit ?? config.defaultLimit
  const effectiveWriteMetadata = writeMetadata ?? Boolean(config.writeMetadata)

  const [urlInput, setUrlInput] = useState(initialInput ?? '')
  const [clipboardUrl, setClipboardUrl] = useState<string | undefined>(undefined)
  const [settingsFocus, setSettingsFocus] = useState<SettingsField>('cookies')
  const [batchClickTargets, setBatchClickTargets] = useState<ClickTarget[]>([])
  const [watcherClickTargets, setWatcherClickTargets] = useState<ClickTarget[]>([])
  const [pullClickTargets, setPullClickTargets] = useState<ClickTarget[]>([])
  const [trackedCount, setTrackedCount] = useState<number>(() => {
    try {
      return defaultTaskManager.ledger.getTrackedProfiles().length
    } catch {
      return 0
    }
  })

  const refreshTrackedCount = useCallback(() => {
    try {
      setTrackedCount(defaultTaskManager.ledger.getTrackedProfiles().length)
    } catch {
      setTrackedCount(0)
    }
  }, [])

  const columns = stdout?.columns && stdout.columns > 0 ? stdout.columns : 80
  const boxWidth = Math.max(14, Math.min(64, columns - 6))
  const contentWidth = Math.max(10, Math.min(columns - 4, 78))

  const [phase, setPhase] = useState<AppPhase>(() => {
    if (initialInput) {
      const parsed = parseProfileInput(initialInput)
      if (parsed.platform !== 'unknown' && parsed.cleanUrl) {
        return {name: 'picking', profile: parsed}
      }
      if (parsed.platform === 'unknown' && parsed.username) {
        return {name: 'platform', username: parsed.username, rawInput: initialInput}
      }
    }
    return {name: 'input'}
  })

  useEffect(() => {
    try {
      const clip = readClipboard()
      if (clip && (clip.startsWith('http://') || clip.startsWith('https://') || clip.startsWith('@'))) {
        setClipboardUrl(clip.trim())
      }
    } catch {}
  }, [])

  const [updateInfo, setUpdateInfo] = useState<UpdateCheckResult | null>(() => getCachedUpdateInfo(version))
  const [announcement, setAnnouncement] = useState<Announcement | null>(() => {
    const cached = getCachedAnnouncement(version)
    if (cached) {
      dismissAnnouncement(cached.id)
    }
    return cached
  })

  useEffect(() => {
    let cancelled = false
    checkForUpdate({currentVersion: version}).then(info => {
      if (!cancelled && info.updateAvailable) {
        setUpdateInfo(info)
      }
    })
    fetchAnnouncement({currentVersion: version}).then(active => {
      if (!cancelled && active) {
        setAnnouncement(active)
        dismissAnnouncement(active.id)
      }
    })
    return () => {
      cancelled = true
    }
  }, [version])

  const clipboardOffered = Boolean(clipboardUrl) && urlInput === ''
  const clipboardAccepted = Boolean(clipboardUrl) && urlInput === clipboardUrl

  const abortControllerRef = useRef<AbortController | null>(null)
  const probingTimeoutRef = useRef<NodeJS.Timeout | null>(null)

  useEffect(() => {
    return () => {
      abortControllerRef.current?.abort()
      if (probingTimeoutRef.current) {
        clearTimeout(probingTimeoutRef.current)
      }
    }
  }, [])

  const resetToInput = useCallback(() => {
    if (probingTimeoutRef.current) {
      clearTimeout(probingTimeoutRef.current)
      probingTimeoutRef.current = null
    }
    abortControllerRef.current?.abort()
    abortControllerRef.current = null
    setUrlInput('')
    refreshTrackedCount()
    setPhase({name: 'input'})
  }, [refreshTrackedCount])

  const handleModeSelect = useCallback(async (
    choiceOrOptions: MediaTarget | PickingOptions,
    profile: ParsedProfile,
  ) => {
    abortControllerRef.current?.abort()
    const controller = new AbortController()
    abortControllerRef.current = controller

    const targetChoice = typeof choiceOrOptions === 'string' ? choiceOrOptions : choiceOrOptions.choice
    const targetLimit = typeof choiceOrOptions === 'string' ? effectiveLimit : (choiceOrOptions.limit ?? effectiveLimit)
    const targetSince = typeof choiceOrOptions === 'string' ? since : (choiceOrOptions.since ?? since)
    const targetUntil = typeof choiceOrOptions === 'string' ? until : (choiceOrOptions.until ?? until)
    const targetResume = typeof choiceOrOptions === 'string' ? resume : (choiceOrOptions.resume ?? resume)
    const targetWriteMetadata = typeof choiceOrOptions === 'string' ? effectiveWriteMetadata : (choiceOrOptions.writeMetadata ?? effectiveWriteMetadata)

    setPhase({name: 'downloading', profile, choice: targetChoice})

    try {
      const targetDir = resolveDefaultDownloadDir(profile.platform, profile.username, outputDir)
      const result = await dispatchDownload({
        profile,
        choice: targetChoice,
        outputDir: targetDir,
        since: targetSince,
        until: targetUntil,
        limit: targetLimit,
        resume: targetResume,
        writeMetadata: targetWriteMetadata,
        signal: controller.signal,
        onProgress: (progress) => {
          if (!controller.signal.aborted) {
            setPhase({name: 'downloading', profile, choice: targetChoice, progress})
          }
        },
      })

      if (controller.signal.aborted) return

      if (!result.success && result.downloadedCount === 0 && result.skippedCount === 0) {
        const rawErr = result.errors[0] || 'no media items could be found or downloaded.'
        const formatted = formatEngineError(rawErr)
        setPhase({
          name: 'error',
          message: formatted.message,
          hint: formatted.hint,
        })
      } else {
        setPhase({name: 'done', profile, result})
      }
    } catch (err: any) {
      if (controller.signal.aborted) return
      setPhase({
        name: 'error',
        message: err.message || 'An error occurred during download.',
        hint: 'Check your internet connection or verify the profile exists.',
      })
    }
  }, [outputDir, since, until, effectiveLimit, resume, effectiveWriteMetadata])

  const handlePlatformSelect = useCallback((platform: SupportedPlatform, username: string, rawInput?: string) => {
    const canonical = buildCanonicalProfile(platform, username, rawInput)
    setPhase({name: 'probing', target: canonical.cleanUrl, status: 'probing profile…'})

    if (probingTimeoutRef.current) clearTimeout(probingTimeoutRef.current)
    probingTimeoutRef.current = setTimeout(() => {
      probingTimeoutRef.current = null
      if (initialChoice) {
        handleModeSelect(initialChoice, canonical)
      } else {
        setPhase({name: 'picking', profile: canonical})
      }
    }, 450)
  }, [initialChoice, handleModeSelect])

  const handleInputSubmit = useCallback((input: string) => {
    const trimmed = input.trim()
    if (!trimmed) return
    const parsed = parseProfileInput(trimmed)

    if (parsed.platform !== 'unknown' && parsed.cleanUrl) {
      setPhase({name: 'probing', target: trimmed, status: 'probing profile…'})

      if (probingTimeoutRef.current) clearTimeout(probingTimeoutRef.current)
      probingTimeoutRef.current = setTimeout(() => {
        probingTimeoutRef.current = null
        if (initialChoice) {
          handleModeSelect(initialChoice, parsed)
        } else {
          setPhase({name: 'picking', profile: parsed})
        }
      }, 450)
      return
    }

    if (parsed.platform === 'unknown' && parsed.username) {
      setPhase({name: 'platform', username: parsed.username, rawInput: trimmed})
      return
    }

    setPhase({
      name: 'input',
      warning: 'paste a full profile url (e.g. instagram.com/profile) or @profile',
    })
  }, [initialChoice, handleModeSelect])

  useInput((input, key) => {
    if (key.ctrl && input === 't') {
      cycleTheme()
      return
    }

    if (key.ctrl && (input === 's' || input === 'S')) {
      if (phase.name === 'input') {
        setPhase({name: 'settings'})
      }
      return
    }

    if (key.ctrl && (input === 'w' || input === 'W')) {
      if (phase.name === 'watcher') {
        setPhase({name: 'input'})
        return
      }
      if (phase.name === 'input' && urlInput.length === 0) {
        setPhase({name: 'watcher'})
        return
      }
      return
    }

    if (key.ctrl && (input === 'b' || input === 'B')) {
      if (phase.name === 'batch') {
        setPhase({name: 'input'})
      } else if (phase.name === 'input') {
        setPhase({name: 'batch'})
      }
      return
    }

    if (key.ctrl && (input === 'h' || input === 'H' || input === 'p' || input === 'P')) {
      if (phase.name === 'pull') {
        setPhase({name: 'input'})
        refreshTrackedCount()
        return
      }
      if (phase.name === 'input') {
        setPhase({name: 'pull'})
        return
      }
      return
    }

    if (key.ctrl && input === 'c') {
      exit()
      return
    }

    if (key.escape) {
      if (phase.name === 'watcher') {
        setPhase({name: 'input'})
        refreshTrackedCount()
        return
      }
      if (phase.name === 'batch' || phase.name === 'pull' || phase.name === 'settings') {
        return
      }
      if (phase.name === 'platform') {
        setPhase({name: 'input'})
        return
      }
      if (phase.name === 'probing' || phase.name === 'downloading') {
        resetToInput()
        return
      }
      if (phase.name === 'picking' || phase.name === 'done' || phase.name === 'error') {
        resetToInput()
        return
      }
      exit()
      return
    }

    if (key.return) {
      if (phase.name === 'done' || phase.name === 'error') {
        resetToInput()
        return
      }
    }

    if ((input === 'o' || input === 'O') && !key.ctrl) {
      if (phase.name === 'done') {
        revealInFileManager(phase.result.outputDir)
        return
      }
    }
  }, {isActive: Boolean(process.stdin.isTTY)})

  const hints: Array<[string, string]> = [...HINTS[phase.name], ['^t', `theme:${theme.mode}`]]
  const releaseUrl = `https://github.com/OpenSelena/open-nami/releases/tag/v${version}`

  const clickTargets = useMemo<ClickTarget[]>(() => {
    const hintAction = (key: string): (() => void) | undefined => {
      if (key === '^c') return () => exit()
      if (key === '^t') return cycleTheme
      if (key === '^s') {
        return () => {
          if (phase.name === 'settings') {
            settingsSaveRef.current?.()
          } else {
            setPhase({name: 'settings'})
          }
        }
      }
      if (key === '^w') return () => setPhase(prev => (prev.name === 'watcher' ? {name: 'input'} : {name: 'watcher'}))
      if (key === '^b') return () => setPhase(prev => (prev.name === 'batch' ? {name: 'input'} : {name: 'batch'}))
      if (key === '^h' || key === '^p') {
        return () => {
          setPhase(prev => {
            if (prev.name === 'pull') {
              refreshTrackedCount()
              return {name: 'input'}
            }
            return {name: 'pull'}
          })
        }
      }
      if (key === 'esc') {
        if (phase.name === 'settings' || phase.name === 'platform' || phase.name === 'watcher' || phase.name === 'batch' || phase.name === 'pull') {
          return () => {
            refreshTrackedCount()
            setPhase({name: 'input'})
          }
        }
        return resetToInput
      }
      if (key === '↵') {
        if (phase.name === 'input') return () => handleInputSubmit(urlInput)
        if (phase.name === 'done' || phase.name === 'error') return resetToInput
      }
      if (key === 'o') {
        if (phase.name === 'done') return () => revealInFileManager(phase.result.outputDir)
      }
      return undefined
    }

    const targets: ClickTarget[] = []

    if (phase.name === 'input') {
      targets.push({match: `v${version}`, padX: 1, action: () => openBrowser(releaseUrl)})
      if (updateInfo?.latestVersion && updateInfo.updateAvailable) {
        const latestTag = `v${updateInfo.latestVersion}`
        const latestUrl = `https://github.com/OpenSelena/open-nami/releases/tag/${latestTag}`
        targets.push({match: latestTag, padX: 1, action: () => openBrowser(latestUrl)})
      }
      if (announcement?.url && announcement.title) {
        targets.push({match: announcement.title, padX: 1, action: () => openBrowser(announcement.url!)})
      }
      targets.push({match: `  ${DOWNLOAD_BUTTON}  `, padY: 1, action: () => handleInputSubmit(urlInput)})
      if (clipboardOffered && clipboardUrl) {
        targets.push({match: 'Tab to paste it', action: () => setUrlInput(clipboardUrl)})
        targets.push({match: 'link in your clipboard', action: () => setUrlInput(clipboardUrl)})
      }
      if (clipboardAccepted) {
        targets.push({match: 'to download it', action: () => handleInputSubmit(urlInput)})
      }
      if (trackedCount > 0 && !urlInput) {
        targets.push({match: 'Pull Updates', action: () => setPhase({name: 'pull'})})
        targets.push({match: '[p]', action: () => setPhase({name: 'pull'})})
      }
      targets.push({match: 'OpenSelena', padX: 1, action: () => openBrowser('https://github.com/OpenSelena/open-nami')})
    }

    if (phase.name === 'platform') {
      for (const item of PLATFORM_OPTIONS) {
        targets.push({
          match: item.label,
          padX: 2,
          action: () => handlePlatformSelect(item.value, phase.username, phase.rawInput),
        })
      }
    }

    if (phase.name === 'picking') {
      const items = getPickingOptions(phase.profile.platform)
      for (const item of items) {
        targets.push({
          match: item.label,
          action: () => handleModeSelect(item.value, phase.profile),
        })
        const tag = `[${item.value === 'all' ? 'EVERYTHING' : item.value.toUpperCase()}]`
        targets.push({
          match: tag,
          action: () => handleModeSelect(item.value, phase.profile),
        })
        if (item.description) {
          targets.push({
            match: item.description,
            action: () => handleModeSelect(item.value, phase.profile),
          })
        }
      }
    }

    if (phase.name === 'done') {
      targets.push({match: '↵ download another', padX: 4, padY: 1, action: resetToInput})
      targets.push({match: '[o] reveal in folder', padX: 1, action: () => revealInFileManager(phase.result.outputDir)})
    }

    if (phase.name === 'settings') {
      targets.push({match: 'Cookies Folder', padX: 2, padY: 1, action: () => setSettingsFocus('cookies')})
      targets.push({match: 'Download Directory', padX: 2, padY: 1, action: () => setSettingsFocus('download')})
    }

    if (phase.name === 'batch') {
      targets.push(...batchClickTargets)
    }

    if (phase.name === 'watcher') {
      targets.push(...watcherClickTargets)
    }

    if (phase.name === 'pull') {
      targets.push(...pullClickTargets)
    }

    for (const [key, label] of hints) {
      const action = hintAction(key)
      if (action) {
        targets.push({match: `${key} ${label}`, padX: 1, action})
        targets.push({match: label, padX: 1, action})
      }
    }

    return targets
  }, [
    phase,
    version,
    releaseUrl,
    urlInput,
    clipboardOffered,
    clipboardUrl,
    clipboardAccepted,
    hints,
    cycleTheme,
    exit,
    handleInputSubmit,
    handlePlatformSelect,
    handleModeSelect,
    resetToInput,
    batchClickTargets,
    watcherClickTargets,
    pullClickTargets,
    trackedCount,
    refreshTrackedCount,
  ])

  useMouseClick(
    (x, y) => {
      const taglineRow = findFrameRow(TAGLINE)
      if (taglineRow > 3 && y - 1 >= taglineRow - 4 && y - 1 <= taglineRow - 2) {
        const span = frameRowSpan(y - 1)
        if (span && x >= span[0] - 1 && x <= span[1] + 1) {
          if (phase.name !== 'input') resetToInput()
          return
        }
      }
      clickTargetAt(x, y, clickTargets)?.action()
    },
    Boolean(process.stdin.isTTY),
  )

  return (
    <FullScreen>
      <Logo />
      <Gap />
      <Text color={theme.primary}>{TAGLINE}</Text>
      <Text color={theme.gray} dimColor={theme.dimSecondary}>
        instagram · tiktok · facebook · x · +more
      </Text>
      <Gap />

      {phase.name === 'input' && (
        <InputView
          urlInput={urlInput}
          setUrlInput={setUrlInput}
          onSubmit={handleInputSubmit}
          boxWidth={boxWidth}
          clipboardOffered={clipboardOffered}
          clipboardAccepted={clipboardAccepted}
          clipboardUrl={clipboardUrl}
          warning={phase.warning}
          version={version}
          latestVersion={updateInfo?.updateAvailable ? updateInfo.latestVersion : undefined}
          releaseUrl={releaseUrl}
          theme={theme}
          buttonText={DOWNLOAD_BUTTON}
          gapComponent={Gap}
          announcement={announcement}
          trackedCount={trackedCount}
          onPullClick={() => setPhase({name: 'pull'})}
        />
      )}

      {phase.name === 'platform' && (
        <PlatformView
          contentWidth={contentWidth}
          username={phase.username}
          onSelect={(platform) => handlePlatformSelect(platform, phase.username, phase.rawInput)}
          theme={theme}
          gapComponent={Gap}
        />
      )}

      {phase.name === 'probing' && (
        <ProbingView
          target={phase.target}
          boxWidth={boxWidth}
          theme={theme}
          buttonText={DOWNLOAD_BUTTON}
        />
      )}

      {phase.name === 'picking' && (
        <PickingView
          contentWidth={contentWidth}
          profile={phase.profile}
          outputDir={outputDir}
          initialLimit={effectiveLimit}
          initialSince={since}
          initialUntil={until}
          initialWriteMetadata={effectiveWriteMetadata}
          initialResume={resume}
          onSelect={(choiceOrOptions) => handleModeSelect(choiceOrOptions, phase.profile)}
          theme={theme}
          gapComponent={Gap}
        />
      )}

      {phase.name === 'downloading' && (
        <DownloadingView
          profile={phase.profile}
          choice={phase.choice}
          progress={engineEvents.progress ?? phase.progress}
          outputDir={resolveDefaultDownloadDir(phase.profile.platform, phase.profile.username, outputDir)}
          writeMetadata={effectiveWriteMetadata}
          limit={effectiveLimit}
          since={since}
          theme={theme}
          gapComponent={Gap}
        />
      )}

      {phase.name === 'done' && (
        <CompletionView
          profile={phase.profile}
          result={phase.result}
          theme={theme}
          gapComponent={Gap}
        />
      )}

      {phase.name === 'error' && (
        <ErrorView
          message={phase.message}
          hint={phase.hint}
          columns={columns}
          theme={theme}
        />
      )}

      {phase.name === 'settings' && (
        <SettingsView
          boxWidth={boxWidth}
          theme={theme}
          gapComponent={Gap}
          focusedField={settingsFocus}
          onFocusChange={setSettingsFocus}
          onSave={() => {
            reloadConfig()
            setPhase({name: 'input'})
          }}
          onCancel={() => setPhase({name: 'input'})}
          onRegisterSave={(saveFn) => {
            settingsSaveRef.current = saveFn
          }}
          updateAvailable={updateInfo?.updateAvailable}
          latestVersion={updateInfo?.latestVersion}
        />
      )}

      {phase.name === 'watcher' && (
        <WatcherView
          onBack={resetToInput}
          outputDir={outputDir}
          theme={theme}
          gapComponent={Gap}
          defaultChoice={initialChoice}
          defaultWriteMetadata={effectiveWriteMetadata}
          onRegisterClickTargets={setWatcherClickTargets}
        />
      )}

      {phase.name === 'batch' && (
        <BatchView
          onBack={resetToInput}
          outputDir={outputDir}
          boxWidth={boxWidth}
          contentWidth={contentWidth}
          theme={theme}
          gapComponent={Gap}
          defaultChoice={initialChoice}
          defaultLimit={effectiveLimit}
          defaultWriteMetadata={effectiveWriteMetadata}
          onRegisterClickTargets={setBatchClickTargets}
        />
      )}

      {phase.name === 'pull' && (
        <PullView
          onBack={() => {
            refreshTrackedCount()
            setPhase({name: 'input'})
          }}
          outputDir={outputDir}
          contentWidth={contentWidth}
          theme={theme}
          gapComponent={Gap}
          onRegisterClickTargets={setPullClickTargets}
        />
      )}

      {hints.length > 0 ? (
        <>
          <Gap lines={2} />
          <Shortcuts
            items={hints}
            leading={
              phase.name === 'probing' ? (
                <Text>
                  <Text color={theme.primary}>
                    <Spinner type="dots" />
                  </Text>
                  <Text color={theme.gray} dimColor={theme.dimSecondary}> {phase.status}</Text>
                </Text>
              ) : undefined
            }
          />
        </>
      ) : null}
    </FullScreen>
  )
}
