// The recorder clock already excludes user pauses. Missing packets count as silence too.
// Ignore isolated clicks and a quiet microphone noise floor on either track.
export class SilenceReminder {
  private lastSound = 0
  private windowStart = -1
  private loudSamples = 0
  private prompted = false

  observe(elapsed: number, pcm: Buffer, peak: number) {
    if (peak < 340 || this.prompted) return
    if (this.windowStart < 0 || elapsed - this.windowStart >= 1000) {
      this.windowStart = elapsed
      this.loudSamples = 0
    }
    let energy = 0
    let count = 0
    for (let i = 0; i + 1 < pcm.length; i += 16) {
      energy += pcm.readInt16LE(i) ** 2
      count++
    }
    if (count && energy / count > 145 ** 2) this.loudSamples += pcm.length / 2
    if (this.loudSamples >= 1600) this.lastSound = elapsed
  }

  due(elapsed: number, minutes: number) {
    if (!minutes || this.prompted || elapsed - this.lastSound < minutes * 60_000) return false
    this.prompted = true
    return true
  }

  reset(elapsed: number) {
    this.lastSound = elapsed
    this.windowStart = -1
    this.loudSamples = 0
    this.prompted = false
  }
}
