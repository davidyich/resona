import type { Region } from './activity'
import { SAMPLE_RATE } from './types'

// Keep short pauses inside one decoder context: independently decoding each
// VAD fragment makes Parakeet treat unfinished clauses as complete utterances.
// This operates inside the caller's bounded dictation window only.
export function dictationRegions(regions: Region[], model: string): Region[] {
  if (model !== 'parakeet') return regions
  const result: Region[] = []
  for (const region of regions) {
    const previous = result.at(-1)
    if (previous && region.first - previous.end <= SAMPLE_RATE && region.first >= previous.end)
      previous.end = region.end
    else result.push({ ...region })
  }
  return result
}
