import type { BackendInfo } from 'transcribe-cpp'
import type { TranscriptionModelId } from './types'

export type BackendPolicy = 'auto' | 'cpu' | 'vulkan' | 'cuda'
export type SpeechDevice = {
  backend: string
  device: string
  gpu: boolean
  stage?: 'preparing' | 'speech' | 'speakers'
  fallback?: 'cuda' | 'vulkan' | 'unavailable'
  measured?: { encodeMs: number; decodeMs: number; rss: number; parallel: number }
}

// Dictation has its own resident session: avoid the Vulkan startup cost for
// short utterances, while letting the meeting worker amortize it over a file.
export function backendForModel(
  model: TranscriptionModelId,
  meeting: boolean,
  platform: NodeJS.Platform,
  override?: string,
  cuda = false,
): BackendPolicy {
  if (model !== 'gigaam4') return 'auto'
  if (override === 'cpu' || override === 'auto') return override
  if (platform !== 'win32') return 'auto'
  if (!meeting) return 'cpu'
  return cuda && override !== 'vulkan' ? 'cuda' : 'vulkan'
}

// Return the actual registry object. libtranscribe keeps native device handles
// in a WeakMap, so a copy or an index cannot select the accelerator.
export function accelerator(devices: BackendInfo[], backend: 'vulkan' | 'cuda') {
  return devices
    .filter(
      (d) => d.kind.toLowerCase() === backend && (d.deviceType === 'gpu' || d.deviceType === 'igpu'),
    )
    .sort(
      (a, b) =>
        Number(b.deviceType === 'gpu') - Number(a.deviceType === 'gpu') ||
        b.memoryFree - a.memoryFree ||
        b.memoryTotal - a.memoryTotal,
    )[0]
}

export const vulkanDevice = (devices: BackendInfo[]) => accelerator(devices, 'vulkan')

export type MeetingPerformance = {
  durationMs: number
  elapsedMs: number
  encodeMs: number
  decodeMs: number
  peakWorkerRss: number
  parallel: number
  recognizeMs: number
  separationMs: number
  separationBackend?: string
  vadMs: number
  devices: string[]
  fallback?: SpeechDevice['fallback']
}
export function engineLabel(device: SpeechDevice) {
  if (!device.gpu) return 'CPU'
  switch (device.backend.toLowerCase()) {
    case 'vulkan':
      return 'Vulkan'
    case 'cuda':
      return 'CUDA'
    case 'metal':
      return 'Metal'
    default:
      return device.backend
  }
}
