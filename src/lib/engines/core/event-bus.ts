import { EventEmitter } from 'node:events'
import type { ParsedProfile } from '../../parser.js'
import type { MediaTarget, EngineProgress, EngineResult } from '../types.js'

export interface EngineEventMap {
  'job:start': { profile: ParsedProfile; choice: MediaTarget; outputDir: string }
  'job:progress': EngineProgress
  'job:complete': { result: EngineResult }
  'job:error': { error: string }
}

export class EngineEventBus {
  private emitter = new EventEmitter()

  constructor() {
    this.emitter.setMaxListeners(50)
  }

  on<K extends keyof EngineEventMap>(event: K, listener: (payload: EngineEventMap[K]) => void): () => void {
    this.emitter.on(event, listener as (...args: any[]) => void)
    return () => this.emitter.off(event, listener as (...args: any[]) => void)
  }

  off<K extends keyof EngineEventMap>(event: K, listener: (payload: EngineEventMap[K]) => void): void {
    this.emitter.off(event, listener as (...args: any[]) => void)
  }

  once<K extends keyof EngineEventMap>(event: K, listener: (payload: EngineEventMap[K]) => void): void {
    this.emitter.once(event, listener as (...args: any[]) => void)
  }

  emit<K extends keyof EngineEventMap>(event: K, payload: EngineEventMap[K]): boolean {
    return this.emitter.emit(event, payload)
  }

  removeAllListeners(event?: keyof EngineEventMap): void {
    if (event !== undefined) {
      this.emitter.removeAllListeners(event)
    } else {
      this.emitter.removeAllListeners()
    }
  }
}
