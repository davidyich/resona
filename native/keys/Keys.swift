import AppKit
import ApplicationServices

// Keep editing targets in this process. Every stop shortcut gets its own ID.
struct Shortcut: Equatable {
    let code: Int
    let mask: Int
    let handsFree: Int
    let handsFreeMask: Int
}
let fnKey = 63
let escapeKey = 53
var tap: CFMachPort?
var shortcut: Shortcut?
var held = false, fnDown = false, serial = 0
var heldMask = 0
var swallowed = Set<Int>()
struct Capture {
    let session: Int
    let pid: pid_t
    var fnCandidate = false
}
var capture: Capture?
var captureKeys = Set<Int>()
var functionKeys = Set<Int>()
var typingKeys = Set<Int>()
var targets = [Int: InsertionTarget]()
var interaction = 0
private var panelClick: (owner: pid_t, field: InsertionTarget)?
let insertion = TextInsertion()

// A click or a non-shortcut key can switch logical editors even when the
// host reuses the same accessibility element. Invalidate in-flight speech
// as well as a paste that has already reached the helper.
func cancelTargets() {
    interaction += 1
    panelClick = nil
    targets.removeAll(keepingCapacity: true)
    insertion.cancel()
}

func send(_ message: String) {
    FileHandle.standardOutput.write(Data((message + "\n").utf8))
}
func remember(_ event: String) {
    panelClick = nil
    serial += 1
    let id = serial
    let pid = NSWorkspace.shared.frontmostApplication?.processIdentifier ?? -1
    let atPress = interaction
    DispatchQueue.main.async {
        send("\(event) \(id)")
        targets = targets.filter { $0.key > id - 16 }
        if atPress == interaction {
            targets[id] = InsertionTarget.capture(pid, interaction: atPress)
        }
    }
}

func modifiers(_ flags: CGEventFlags) -> Int {
    var mask = fnDown ? 16 : 0
    if flags.contains(.maskAlternate) { mask |= 1 }
    if flags.contains(.maskControl) { mask |= 2 }
    if flags.contains(.maskCommand) { mask |= 4 }
    if flags.contains(.maskShift) { mask |= 8 }
    return mask
}
func emit(_ message: String) {
    DispatchQueue.main.async { send(message) }
}
func cancelHold() {
    if held { emit("cancel") }
    held = false
}
func finishCapture(_ result: String, _ session: Int) {
    capture = nil
    emit("shortcut \(session) \(result)")
}
func handle(
    _ proxy: CGEventTapProxy,
    _ type: CGEventType,
    _ event: CGEvent,
    _ info: UnsafeMutableRawPointer?
) -> Unmanaged<CGEvent>? {
    let passed = Unmanaged.passUnretained(event)
    if type == .tapDisabledByTimeout || type == .tapDisabledByUserInput {
        cancelTargets()
        if let port = tap { CGEvent.tapEnable(tap: port, enable: true) }
        held = false
        swallowed.removeAll()
        fnDown = false
        if let edit = capture { finishCapture("cancel", edit.session) }
        emit("cancel")
        return passed
    }
    // The paste posted after dictation must not trigger the configured shortcut.
    if event.getIntegerValueField(.eventSourceUnixProcessID) == Int64(getpid()) { return passed }

    if type == .leftMouseDown || type == .rightMouseDown || type == .otherMouseDown {
        cancelTargets()
        if type == .leftMouseDown, serial > 0 {
            let owner = getppid()
            let recipient = event.getIntegerValueField(.eventTargetUnixProcessID)
            // A session tap may run before macOS assigns the event's target.
            // Resolve the nonactivating panel outside the tap in that case.
            if recipient == Int64(owner) || recipient == 0 {
                let atClick = interaction
                let atShortcut = serial
                let pid = NSWorkspace.shared.frontmostApplication?.processIdentifier ?? -1
                DispatchQueue.main.async {
                    guard pid > 0, pid != owner, atClick == interaction, atShortcut == serial else { return }
                    if recipient == 0 {
                        let number = NSWindow.windowNumber(at: NSEvent.mouseLocation, belowWindowWithWindowNumber: 0)
                        guard number > 0, let windows = CGWindowListCopyWindowInfo(.optionIncludingWindow, CGWindowID(number)) as? [[String: Any]],
                              windows.first?[kCGWindowOwnerPID as String] as? pid_t == owner else { return }
                    }
                    if let field = InsertionTarget.capture(pid, interaction: atClick) {
                        panelClick = (owner, field)
                    }
                }
            }
        }
        return passed
    }
    let code = Int(event.getIntegerValueField(.keyboardEventKeycode))
    defer {
        if type == .keyDown && !swallowed.contains(code) {
            cancelTargets()
        }
    }
    let isFn = type == .flagsChanged && code == fnKey
    if code == fnKey && !isFn { return passed }
    if isFn { fnDown = event.flags.contains(.maskSecondaryFn) }
    let key = type == .keyDown || type == .keyUp || isFn
    let down = type == .keyDown || (isFn && fnDown)
    let mask = modifiers(event.flags)

    if let trigger = shortcut, held && (
        (key && !down && code == trigger.code) || (mask & heldMask) != heldMask
    ) {
        held = false
        remember("up")
    }
    let wasSwallowed = key && swallowed.contains(code)
    if wasSwallowed && !down { swallowed.remove(code) }

    if let edit = capture {
        guard NSWorkspace.shared.frontmostApplication?.processIdentifier == edit.pid else {
            finishCapture("cancel", edit.session)
            return wasSwallowed ? nil : passed
        }
        if isFn {
            if down && mask == 16 {
                capture?.fnCandidate = true
                swallowed.insert(code)
                return nil
            }
            if !down && edit.fnCandidate { finishCapture("\(fnKey) 0", edit.session) }
        } else if type == .flagsChanged && mask & ~16 != 0 {
            capture?.fnCandidate = false
        } else if type == .keyDown, event.getIntegerValueField(.keyboardEventAutorepeat) == 0 {
            capture?.fnCandidate = false
            if code == escapeKey && mask == 0 {
                finishCapture("cancel", edit.session)
            } else if captureKeys.contains(code) && (mask != 0 || functionKeys.contains(code))
                && (mask != 8 || !typingKeys.contains(code)) {
                finishCapture("\(code) \(mask)", edit.session)
            } else {
                return wasSwallowed ? nil : passed
            }
            swallowed.insert(code)
            return nil
        }
        return wasSwallowed ? nil : passed
    }

    if wasSwallowed { return nil }
    guard let trigger = shortcut, key && down, event.getIntegerValueField(.keyboardEventAutorepeat) == 0 else {
        return passed
    }
    // On keyboards configured to show media controls, Fn also exposes F1–F20.
    let standardFunctionKey = functionKeys.contains(code) && trigger.mask & 16 == 0
    let actualMask = isFn || standardFunctionKey ? mask & ~16 : mask
    let toggleFunctionKey = functionKeys.contains(code) && trigger.handsFreeMask & 16 == 0
    let toggleMask = isFn || toggleFunctionKey ? mask & ~16 : mask
    if code == trigger.handsFree && toggleMask == trigger.handsFreeMask {
        swallowed.insert(code)
        remember("toggle")
        return nil
    }
    if code == trigger.code && actualMask == trigger.mask {
        held = true
        heldMask = mask
        swallowed.insert(code)
        remember("down")
        return nil
    }
    return passed
}

func insert(_ line: String) {
    let parts = line.split(separator: " ")
    guard (parts.count == 2 || parts.count == 3), let id = Int(parts[0]),
          let target = targets.removeValue(forKey: id) else { send("miss"); return }
    let mode = parts.count == 3 ? String(parts[1]) : "instant"
    guard mode == "instant" || mode == "animated", let data = Data(base64Encoded: String(parts.last!)),
          let text = String(data: data, encoding: .utf8), !text.isEmpty else { send("miss"); return }
    insertion.insert(text, target: target, animated: mode == "animated")
}
func command(_ line: String) {
    let parts = line.split(separator: " ")
    if parts.first == "listen" {
        let next: Shortcut?
        if parts.count == 5, let code = Int(parts[1]), let mask = Int(parts[2]), let handsFree = Int(parts[3]), let handsFreeMask = Int(parts[4]) {
            next = Shortcut(code: code, mask: mask, handsFree: handsFree, handsFreeMask: handsFreeMask)
        } else {
            next = nil
        }
        if shortcut != next { cancelTargets(); cancelHold(); shortcut = next }
    } else if parts.first == "overlay" {
        defer { panelClick = nil }
        guard parts.count == 3, let id = Int(parts[1]), id > 0, id <= serial else { return }
        targets[id] = nil
        if let click = panelClick, pid_t(parts[2]) == click.owner {
            targets[id] = click.field
        }
    } else if parts.first == "capture" {
        cancelTargets()
        cancelHold()
        if parts.count == 3, let session = Int(parts[1]), let pid = pid_t(parts[2]) {
            capture = Capture(session: session, pid: pid)
        } else {
            capture = nil
        }
    } else {
        insert(line)
    }
}

@main
struct KeysProgram {
    static func main() {
        let args = Array(CommandLine.arguments.dropFirst())
        let requesting = args.first == "--request"
        let probing = requesting || args.first == "--probe"
        guard AXIsProcessTrusted() else {
            if requesting {
                let key = kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String
                _ = AXIsProcessTrustedWithOptions([key: true] as CFDictionary)
            }
            send("denied accessibility")
            exit(2)
        }
        let mask: CGEventMask = (1 << CGEventType.keyDown.rawValue)
            | (1 << CGEventType.keyUp.rawValue)
            | (1 << CGEventType.flagsChanged.rawValue)
            | (1 << CGEventType.leftMouseDown.rawValue)
            | (1 << CGEventType.rightMouseDown.rawValue)
            | (1 << CGEventType.otherMouseDown.rawValue)
        tap = CGEvent.tapCreate(
            tap: .cgSessionEventTap,
            place: .headInsertEventTap,
            options: .defaultTap,
            eventsOfInterest: mask,
            callback: handle,
            userInfo: nil
        )
        guard let port = tap else {
            let inputDenied = !CGPreflightListenEventAccess()
            if requesting && inputDenied { _ = CGRequestListenEventAccess() }
            send(inputDenied ? "denied input" : "denied failed")
            exit(2)
        }
        if probing { send("ready"); exit(0) }
        if args.count == 3 {
            captureKeys = Set(args[0].split(separator: ",").compactMap { Int($0) })
            functionKeys = Set(args[1].split(separator: ",").compactMap { Int($0) })
            typingKeys = Set(args[2].split(separator: ",").compactMap { Int($0) })
        }
        CFRunLoopAddSource(CFRunLoopGetMain(), CFMachPortCreateRunLoopSource(kCFAllocatorDefault,port,0), .commonModes)
        CGEvent.tapEnable(tap:port,enable:true)
        DispatchQueue.global().async {
            while let line = autoreleasepool(invoking: { readLine() }) {
                // Keep at most one pending insertion and let the pipe apply backpressure.
                DispatchQueue.main.sync {
                    autoreleasepool { command(line) }
                }
            }
            DispatchQueue.main.sync { insertion.shutdown() }
            exit(0)
        }
        send("ready")
        CFRunLoopRun()

    }
}
