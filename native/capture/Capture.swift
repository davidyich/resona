import AppKit
import AVFoundation
import AudioToolbox
import CoreAudio
import CoreGraphics
import CoreMedia
import Darwin
import ScreenCaptureKit

private func emit(_ value: [String: Any]) {
    guard var data = try? JSONSerialization.data(withJSONObject: value) else { return }
    data.append(0x0a)
    FileHandle.standardOutput.write(data)
}

private func captureError(_ message: String) -> NSError {
    NSError(domain: "ResonaCapture", code: 1, userInfo: [NSLocalizedDescriptionKey: message])
}

private struct Microphone {
    let device: AudioDeviceID
    let id: String
    let name: String
}

private func deviceString(_ device: AudioDeviceID, property: AudioObjectPropertySelector) -> String? {
    var address = AudioObjectPropertyAddress(
        mSelector: property,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain
    )
    var result: Unmanaged<CFString>?
    var size = UInt32(MemoryLayout.size(ofValue: result))
    let status = AudioObjectGetPropertyData(device, &address, 0, nil, &size, &result)
    guard status == noErr, let result else { return nil }
    return result.takeRetainedValue() as String
}

private func microphones() throws -> [Microphone] {
    let system = AudioObjectID(kAudioObjectSystemObject)
    var address = AudioObjectPropertyAddress(
        mSelector: kAudioHardwarePropertyDevices,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain
    )
    var size: UInt32 = 0
    var status = AudioObjectGetPropertyDataSize(system, &address, 0, nil, &size)
    guard status == noErr else { throw captureError("Could not enumerate microphones (OSStatus \(status)).") }
    guard size > 0 else { return [] }
    let stride = MemoryLayout<AudioDeviceID>.stride
    var devices = [AudioDeviceID](repeating: 0, count: Int(size) / stride)
    status = devices.withUnsafeMutableBytes {
        AudioObjectGetPropertyData(system, &address, 0, nil, &size, $0.baseAddress!)
    }
    guard status == noErr else { throw captureError("Could not enumerate microphones (OSStatus \(status)).") }

    return devices.prefix(Int(size) / stride).compactMap { device in
        var inputStreams = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyStreams,
            mScope: kAudioDevicePropertyScopeInput,
            mElement: kAudioObjectPropertyElementMain
        )
        var streamSize: UInt32 = 0
        guard AudioObjectGetPropertyDataSize(device, &inputStreams, 0, nil, &streamSize) == noErr,
              streamSize > 0,
              let id = deviceString(device, property: kAudioDevicePropertyDeviceUID), !id.isEmpty else { return nil }
        return Microphone(device: device, id: id, name: deviceString(device, property: kAudioObjectPropertyName) ?? id)
    }
}

private final class PCMEncoder {
    private let target = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 16_000, channels: 1, interleaved: true)!
    private var converter: AVAudioConverter?

    func encode(_ input: AVAudioPCMBuffer) -> Data? {
        if converter?.inputFormat != input.format {
            converter = AVAudioConverter(from: input.format, to: target)
        }
        let capacity = AVAudioFrameCount(ceil(Double(input.frameLength) * target.sampleRate / input.format.sampleRate)) + 32
        guard let converter, let output = AVAudioPCMBuffer(pcmFormat: target, frameCapacity: capacity) else { return nil }
        var sent = false
        var error: NSError?
        let status = converter.convert(to: output, error: &error) { _, flag in
            if sent {
                flag.pointee = .noDataNow
                return nil
            }
            sent = true
            flag.pointee = .haveData
            return input
        }
        guard status != .error, let samples = output.int16ChannelData, output.frameLength > 0 else { return nil }
        return Data(bytes: samples[0], count: Int(output.frameLength) * MemoryLayout<Int16>.size)
    }
}

// A stream can deliver PCM buffers even when the device is muted. Require
// 25 ms worth of samples above the noise floor during the three-second probe.
private struct SignalProbe {
    var received = false
    private var audibleSamples = 0
    var hasSignal: Bool { audibleSamples >= 400 }

    mutating func observe(_ data: Data) {
        received = true
        guard !hasSignal else { return }
        data.withUnsafeBytes { bytes in
            for offset in stride(from: 0, to: bytes.count - 1, by: 2) {
                let sample = bytes.loadUnaligned(fromByteOffset: offset, as: Int16.self)
                if abs(Int(sample)) >= 200 { audibleSamples += 1 }
            }
        }
    }
}

private final class Capture: NSObject, SCStreamOutput, SCStreamDelegate {
    private let queue = DispatchQueue(label: "resona.capture.audio")
    private let engine = AVAudioEngine()
    private let micEncoder = PCMEncoder()
    private let systemEncoder = PCMEncoder()
    private let probe: Bool
    private var stream: SCStream?
    private var micStarted = false
    private var ready = false
    private var finished = false
    private var micProbe = SignalProbe()
    private var systemProbe = SignalProbe()
    private var start: Double?

    init(probe: Bool) {
        self.probe = probe
    }

    private func consume(_ data: Data?, channel: String, time: Double) {
        guard !finished, let data else { return }
        if probe {
            if channel == "mic" { micProbe.observe(data) } else { systemProbe.observe(data) }
            return
        }
        guard ready else { return }
        let timestamp = time.isFinite ? time : CMTimeGetSeconds(CMClockGetTime(CMClockGetHostTimeClock()))
        if start == nil { start = timestamp }
        let elapsed = max(0, (timestamp - (start ?? timestamp)) * 1000)
        emit(["type": "audio", "channel": channel, "at": elapsed, "data": data.base64EncodedString()])
    }

    func openMic(deviceID: String) throws {
        let selected: Microphone?
        if deviceID.isEmpty {
            selected = nil
        } else {
            guard let microphone = try microphones().first(where: { $0.id == deviceID }) else {
                throw captureError("The chosen microphone is unavailable.")
            }
            selected = microphone
        }

        guard AVCaptureDevice.authorizationStatus(for: .audio) == .authorized else {
            throw captureError("Microphone access is required. Grant it to Resona in System Settings.")
        }
        let input = engine.inputNode
        if let selected {
            guard let unit = input.audioUnit else { throw captureError("The chosen microphone is unavailable.") }
            var device = selected.device
            let status = AudioUnitSetProperty(
                unit, kAudioOutputUnitProperty_CurrentDevice, kAudioUnitScope_Global, 0,
                &device, UInt32(MemoryLayout.size(ofValue: device))
            )
            guard status == noErr else {
                throw captureError("Could not open the chosen microphone (OSStatus \(status)).")
            }
        }
        let format = input.outputFormat(forBus: 0)
        guard format.channelCount > 0, format.sampleRate > 0 else {
            throw captureError("No usable microphone input.")
        }
        input.installTap(onBus: 0, bufferSize: 1024, format: format) { [weak self] buffer, time in
            guard let self else { return }
            self.queue.sync {
                autoreleasepool {
                    guard !self.finished else { return }
                    let timestamp = time.isHostTimeValid ? AVAudioTime.seconds(forHostTime: time.hostTime) : .nan
                    self.consume(self.micEncoder.encode(buffer), channel: "mic", time: timestamp)
                }
            }
        }
        do {
            try engine.start()
            micStarted = true
        } catch {
            input.removeTap(onBus: 0)
            throw error
        }
    }

    func openSystem(pids: [pid_t]) async throws {
        guard CGPreflightScreenCaptureAccess() else {
            throw captureError("Screen & System Audio Recording access is required. Grant it to Resona in System Settings.")
        }
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
        guard let display = content.displays.first else { throw captureError("No display available for ScreenCaptureKit.") }
        let filter: SCContentFilter
        if pids == [0] {
            filter = SCContentFilter(display: display, excludingApplications: [], exceptingWindows: [])
        } else {
            let apps = try pids.map { pid in
                guard let app = content.applications.first(where: { $0.processID == pid }) else {
                    throw captureError("The chosen app (PID \(pid)) is unavailable to ScreenCaptureKit.")
                }
                return app
            }
            filter = SCContentFilter(display: display, including: apps, exceptingWindows: [])
        }

        let configuration = SCStreamConfiguration()
        configuration.width = 16
        configuration.height = 16
        configuration.minimumFrameInterval = CMTime(value: 1, timescale: 1)
        configuration.capturesAudio = true
        configuration.excludesCurrentProcessAudio = false
        configuration.sampleRate = 48_000
        configuration.channelCount = 1

        let stream = SCStream(filter: filter, configuration: configuration, delegate: self)
        try stream.addStreamOutput(self, type: .audio, sampleHandlerQueue: queue)
        do {
            try await stream.startCapture()
        } catch {
            try? stream.removeStreamOutput(self, type: .audio)
            throw error
        }
        self.stream = stream
    }

    func stream(_ stream: SCStream, didOutputSampleBuffer sample: CMSampleBuffer, of type: SCStreamOutputType) {
        autoreleasepool {
            consumeSystemSample(stream, sample: sample, type: type)
        }
    }

    private func consumeSystemSample(_ stream: SCStream, sample: CMSampleBuffer, type: SCStreamOutputType) {
        guard !finished, type == .audio, sample.isValid, sample.numSamples > 0,
              let description = sample.formatDescription,
              let asbd = CMAudioFormatDescriptionGetStreamBasicDescription(description),
              let format = AVAudioFormat(streamDescription: asbd),
              let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(sample.numSamples)) else { return }
        buffer.frameLength = AVAudioFrameCount(sample.numSamples)
        let status = CMSampleBufferCopyPCMDataIntoAudioBufferList(
            sample, at: 0, frameCount: Int32(sample.numSamples), into: buffer.mutableAudioBufferList
        )
        guard status == noErr else { return }
        let presentation = sample.presentationTimeStamp
        let hostTime = stream.synchronizationClock.map {
            CMSyncConvertTime(presentation, from: $0, to: CMClockGetHostTimeClock())
        } ?? presentation
        consume(systemEncoder.encode(buffer), channel: "system", time: hostTime.seconds)
    }

    func stream(_ stream: SCStream, didStopWithError error: any Error) {
        queue.async {
            guard !self.finished else { return }
            emit(["type": "error", "message": error.localizedDescription])
            if !self.probe { exit(1) }
        }
    }

    func report(error: Error) {
        queue.sync { emit(["type": "error", "message": error.localizedDescription]) }
    }

    func reportReady() {
        queue.sync {
            emit(["type": "ready"])
            ready = true
        }
    }

    func hasSignal(mic: Bool, system: Bool) -> Bool {
        queue.sync { (!mic || micProbe.hasSignal) && (!system || systemProbe.hasSignal) }
    }

    func stop() async {
        queue.sync { finished = true }
        if micStarted {
            engine.stop()
            engine.inputNode.removeTap(onBus: 0)
            micStarted = false
        }
        if let stream {
            self.stream = nil
            try? await stream.stopCapture()
            try? stream.removeStreamOutput(self, type: .audio)
        }
    }

    func reportProbe() {
        queue.sync {
            emit(["type": "probe", "mic": micProbe.received, "system": systemProbe.received,
                  "micSignal": micProbe.hasSignal, "systemSignal": systemProbe.hasSignal])
        }
    }
}

@main
private struct Command {
    @MainActor
    static func main() async {
        let arguments = Array(CommandLine.arguments.dropFirst())
        let command = arguments.first ?? "list"
        if command == "list", arguments.count <= 1 {
            let apps = NSWorkspace.shared.runningApplications
                .filter { $0.activationPolicy == .regular && $0.processIdentifier > 0 }
                .map { ["pid": $0.processIdentifier, "name": $0.localizedName ?? "PID \($0.processIdentifier)"] as [String: Any] }
            emit(["type": "apps", "apps": apps])
            return
        }

        if arguments == ["microphones"] {
            do {
                let devices = try microphones().map { ["id": $0.id, "name": $0.name] }
                emit(["type": "microphones", "devices": devices])
            } catch {
                emit(["type": "error", "message": error.localizedDescription])
                exit(1)
            }
            return
        }

        if arguments == ["access"] {
            // Use the same process and APIs as openMic/openSystem. Neither opens a stream or prompts.
            let microphone: String
            switch AVCaptureDevice.authorizationStatus(for: .audio) {
            case .authorized: microphone = "granted"
            case .notDetermined: microphone = "not-determined"
            case .restricted: microphone = "restricted"
            default: microphone = "denied"
            }
            emit(["type": "access", "mic": microphone, "system": CGPreflightScreenCaptureAccess()])
            return
        }

        if arguments == ["request", "system", "0"] {
            let allowed = CGPreflightScreenCaptureAccess() || CGRequestScreenCaptureAccess()
            emit(["type": "probe", "mic": false, "system": allowed])
            return
        }

        let mode = arguments.count > 1 ? arguments[1] : "both"
        let pidFields = (arguments.count > 2 ? arguments[2] : "0").split(separator: ",", omittingEmptySubsequences: false)
        let pids = pidFields.compactMap { field -> pid_t? in
            guard !field.isEmpty, field.utf8.allSatisfy({ (48...57).contains($0) }) else { return nil }
            return pid_t(field)
        }
        let deviceID = arguments.count > 3 ? arguments[3] : ""
        guard ["probe", "record"].contains(command), ["mic", "system", "both"].contains(mode),
              arguments.count <= 4, !pids.isEmpty, pids.count == pidFields.count,
              pids == [0] || pids.allSatisfy({ $0 > 0 }) else {
            emit(["type": "error", "message": "Usage: capture list | microphones | [probe|record] [system|mic|both] [pid[,pid...]] [deviceID] | request system 0"])
            exit(2)
        }

        let probing = command == "probe"
        let mic = mode != "system"
        let system = mode != "mic"
        let capture = Capture(probe: probing)
        let stop = DispatchSemaphore(value: 0)
        let startupTimeout = DispatchWorkItem {
            capture.report(error: captureError("Timed out opening an audio source."))
            if probing { capture.reportProbe() }
            exit(probing ? 0 : 1)
        }
        DispatchQueue.global().asyncAfter(deadline: .now() + .seconds(5), execute: startupTimeout)
        if !probing {
            DispatchQueue.global().async {
                while let line = readLine(), line.trimmingCharacters(in: .whitespacesAndNewlines) != "stop" {}
                stop.signal()
            }
        }
        var micOpened = false
        var systemOpened = false
        if mic {
            do {
                try capture.openMic(deviceID: deviceID)
                micOpened = true
            } catch {
                capture.report(error: error)
            }
        }
        if system && (!mic || micOpened || probing) {
            do {
                try await capture.openSystem(pids: Set(pids).sorted())
                systemOpened = true
            } catch {
                capture.report(error: error)
            }
        }
        startupTimeout.cancel()

        let opened = (!mic || micOpened) && (!system || systemOpened)
        if opened { capture.reportReady() }
        if probing {
            let deadline = ContinuousClock.now.advanced(by: .seconds(3))
            while !capture.hasSignal(mic: micOpened, system: systemOpened) && ContinuousClock.now < deadline {
                try? await Task.sleep(for: .milliseconds(50))
            }
            await capture.stop()
            capture.reportProbe()
        } else {
            if opened {
                await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
                    DispatchQueue.global().async {
                        stop.wait()
                        continuation.resume()
                    }
                }
            }
            await capture.stop()
            if !opened { exit(1) }
        }
    }
}
