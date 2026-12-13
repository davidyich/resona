import AppKit
import ApplicationServices

// Keep the original editing target in this process.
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
var targets = [Int: (pid_t, AXUIElement?)]()

func send(_ message: String) {
    FileHandle.standardOutput.write(Data((message + "\n").utf8))
}
func focused() -> AXUIElement? {
    var value: CFTypeRef?
    guard AXUIElementCopyAttributeValue(AXUIElementCreateSystemWide(), kAXFocusedUIElementAttribute as CFString, &value) == .success,
          let v = value, CFGetTypeID(v) == AXUIElementGetTypeID() else { return nil }
    return (v as! AXUIElement)
}
func remember(_ id: Int, _ pid: pid_t, _ event: String = "down") {
    targets = targets.filter { $0.key > id - 16 }
    targets[id] = (pid, focused())
    send("\(event) \(id)")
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

    let code = Int(event.getIntegerValueField(.keyboardEventKeycode))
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
        emit("up")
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
        serial += 1
        let id = serial
        let pid = NSWorkspace.shared.frontmostApplication?.processIdentifier ?? -1
        DispatchQueue.main.async { remember(id, pid, "toggle") }
        return nil
    }
    if code == trigger.code && actualMask == trigger.mask {
        held = true
        heldMask = mask
        swallowed.insert(code)
        serial += 1
        let id = serial
        let pid = NSWorkspace.shared.frontmostApplication?.processIdentifier ?? -1
        DispatchQueue.main.async { remember(id, pid) }
        return nil
    }
    return passed
}

func insert(_ line: String) {
    let parts = line.split(separator: " ", maxSplits: 1)
    guard parts.count == 2, let id = Int(parts[0]), let data = Data(base64Encoded:String(parts[1])),
          let text = String(data:data, encoding:.utf8),
          let (pid,element) = targets.removeValue(forKey:id), pid > 0,
          NSWorkspace.shared.frontmostApplication?.processIdentifier == pid,
          element == nil || element == focused(),
          let down = CGEvent(keyboardEventSource:nil,virtualKey:9,keyDown:true),
          let up = CGEvent(keyboardEventSource:nil,virtualKey:9,keyDown:false) else {
        send("miss"); return
    }
    let board = NSPasteboard.general
    let previous = (board.pasteboardItems ?? []).map { item -> NSPasteboardItem in
        let copy = NSPasteboardItem()
        for type in item.types {
            if let bytes = item.data(forType:type) { copy.setData(bytes,forType:type) }
        }
        return copy
    }
    board.clearContents()
    board.setString(text, forType:.string)
    let change = board.changeCount
    down.flags = .maskCommand
    up.flags = .maskCommand
    down.post(tap:.cghidEventTap)
    up.post(tap:.cghidEventTap)
    DispatchQueue.main.asyncAfter(deadline:.now()+0.65) {
        if board.changeCount == change {
            board.clearContents()
            if !previous.isEmpty { board.writeObjects(previous) }
        }
    }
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
        if shortcut != next { cancelHold(); shortcut = next }
    } else if parts.first == "capture" {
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
    exit(0)
}
send("ready")
CFRunLoopRun()
