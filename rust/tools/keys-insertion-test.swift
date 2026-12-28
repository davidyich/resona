// xcrun swiftc native/keys/Insertion.swift rust/tools/keys-insertion-test.swift -o "$TMPDIR/keys-test"
// This module substitutes in-memory AX objects, keyboard events and clipboard.
// It never installs an event tap or touches a running app.
import AppKit
import ApplicationServices

var interaction = 0, heldMask = 16, fnKey = 63
var held = false, fnDown = false, swallowed = Set<Int>()
struct Shortcut { let code = 63 }
let shortcut: Shortcut? = Shortcut()
var misses = 0
func send(_ message: String) {
    precondition(message == "miss")
    misses += 1
}

enum NSWorkspace {
    static var shared = Workspace()
    struct Workspace {
        var frontmostApplication: (processIdentifier: pid_t, bundleIdentifier: String)? = (1, "com.openai.chat")
    }
}

typealias AXUIElement = NSString
func AXUIElementCreateSystemWide() -> AXUIElement { "system" }
func AXUIElementCreateApplication(_ pid: pid_t) -> AXUIElement { "app" }
func AXUIElementGetTypeID() -> CFTypeID { CFStringGetTypeID() }
var fieldPID: pid_t = 1
func AXUIElementGetPid(_ element: AXUIElement, _ pid: inout pid_t) -> AXError {
    pid = fieldPID
    return .success
}
var focused: NSString? = "A"
var window: NSString = "main", parent: NSString = "scroll", editorID: NSString? = "composer"
var electron = false, manualAX = false
func AXUIElementSetAttributeValue(_ element: AXUIElement, _ key: CFString, _ value: CFTypeRef) -> AXError {
    precondition(electron && element == "app" && key as String == "AXManualAccessibility")
    manualAX = true
    return .success
}
var removed = Set<NSString>()
func AXUIElementCopyAttributeValue(_ element: AXUIElement, _ key: CFString, _ value: inout CFTypeRef?) -> AXError {
    if removed.contains(element) { return .invalidUIElement }
    switch key as String {
    case kAXFocusedUIElementAttribute:
        if electron && element == "system" { return .noValue }
        value = electron && !manualAX ? "group" as NSString : focused
    case kAXRoleAttribute:
        if element == "group" { value = kAXGroupRole as NSString }
        else if electron { value = kAXTextFieldRole as NSString }
        else { value = (element == parent ? kAXScrollAreaRole : kAXTextAreaRole) as NSString }
    case kAXSubroleAttribute: return .noValue
    case kAXParentAttribute: value = parent
    case kAXWindowAttribute, kAXFocusedWindowAttribute: value = window
    case kAXIdentifierAttribute: value = editorID
    case "AXDOMIdentifier": value = electron ? "prompt" as NSString : nil
    case kAXContentsAttribute: value = [focused!] as NSArray
    default: preconditionFailure("Unexpected AX request")
    }
    return value == nil ? .noValue : .success
}

final class NSPasteboard {
    static let general = NSPasteboard()
    var changeCount = 0
    var pasteboardItems: [NSPasteboardItem]?
    var text: String? { pasteboardItems?.first?.string(forType: .string) }
    func clearContents() { changeCount += 1; pasteboardItems = nil }
    func writeObjects(_ items: [NSPasteboardItem]) { changeCount += 1; pasteboardItems = items }
    @discardableResult
    func setString(_ string: String, forType type: AppKit.NSPasteboard.PasteboardType) -> Bool {
        let item = NSPasteboardItem()
        guard item.setString(string, forType: type) else { return false }
        writeObjects([item])
        return true
    }
}

enum CGEventSource {
    static func flagsState(_ state: CGEventSourceStateID) -> CGEventFlags { fnDown ? .maskSecondaryFn : [] }
}
final class CGEvent {
    static var pasted = [String]()
    var flags: CGEventFlags = []
    let down: Bool
    init?(keyboardEventSource: CGEventSource?, virtualKey: CGKeyCode, keyDown: Bool) {
        precondition(virtualKey == 9, "Unexpected keystroke, only paste is allowed")
        down = keyDown
    }
    func keyboardSetUnicodeString(stringLength: Int, unicodeString: UnsafePointer<UInt16>) { preconditionFailure() }
    func postToPid(_ pid: pid_t) {
        precondition(flags == .maskCommand && pid == 1)
        if down { Self.pasted.append(NSPasteboard.general.text!) }
    }
}

@main
struct TestInsertion {
    static func main() {
        focused = nil
        let switched = InsertionTarget.capture(1, interaction: interaction)!
        window = "other"
        focused = "A"
        RunLoop.main.run(until: Date().addingTimeInterval(0.08))
        window = "main"
        precondition(switched.focus(interaction: interaction) == .changed)
        focused = nil
        let clicked = InsertionTarget.capture(1, interaction: interaction)!
        interaction += 1
        focused = "A"
        RunLoop.main.run(until: Date().addingTimeInterval(0.08))
        precondition(clicked.focus(interaction: interaction) == .changed)
        focused = nil
        let expired = InsertionTarget.capture(1, interaction: interaction)!
        RunLoop.main.run(until: Date().addingTimeInterval(0.35))
        let first = InsertionTarget.capture(1, interaction: interaction)!
        precondition(first.focus(interaction: interaction) == .unavailable)
        focused = "A"
        RunLoop.main.run(until: Date().addingTimeInterval(0.08))
        precondition(expired.focus(interaction: interaction) == .changed)
        precondition(first.focus(interaction: interaction) == .same)
        window = "other"
        precondition(first.focus(interaction: interaction) == .changed)
        window = "main"
        let insertion = TextInsertion()
        let board = NSPasteboard.general
        board.setString("original", forType: .string)
        held = true
        fnDown = true
        swallowed.insert(fnKey)
        insertion.insert("one", target: first, animated: false)
        precondition(CGEvent.pasted == ["one"])
        held = false
        fnDown = false
        swallowed.removeAll()
        focused = "B"
        precondition(first.focus(interaction: interaction) == .changed) // A is still alive
        removed.insert("A")
        precondition(first.focus(interaction: interaction) == .same)
        precondition(first.focus(interaction: interaction + 1) == .changed)
        parent = "other"
        precondition(first.focus(interaction: interaction) == .changed)
        parent = "scroll"
        window = "other"
        precondition(first.focus(interaction: interaction) == .changed)
        window = "main"
        editorID = "search"
        precondition(first.focus(interaction: interaction) == .changed)
        editorID = nil
        let second = InsertionTarget.capture(1, interaction: interaction)!
        removed.insert("B")
        focused = "C"
        insertion.insert("two\nlines", target: second, animated: true)
        precondition(CGEvent.pasted == ["one"])
        RunLoop.main.run(until: Date().addingTimeInterval(0.9))
        precondition(CGEvent.pasted == ["one", "two\nlines"])
        RunLoop.main.run(until: Date().addingTimeInterval(0.75))
        precondition(board.text == "original")

        let third = InsertionTarget.capture(1, interaction: interaction)!
        focused = nil
        insertion.insert("three", target: third, animated: false)
        focused = "C"
        RunLoop.main.run(until: Date().addingTimeInterval(0.15))
        precondition(CGEvent.pasted == ["one", "two\nlines", "three"])
        board.setString("new copy", forType: .string)
        insertion.shutdown()
        precondition(board.text == "new copy" && misses == 0)
        RunLoop.main.run(until: Date().addingTimeInterval(0.2))
        insertion.insert("four", target: third, animated: false)
        RunLoop.main.run(until: Date().addingTimeInterval(0.45))
        precondition(board.text == "four") // the old timer must not restore over a newer paste
        insertion.shutdown()
        precondition(board.text == "new copy")
        NSWorkspace.shared.frontmostApplication = (2, "com.openai.chat")
        insertion.insert("must not paste", target: third, animated: false)
        precondition(misses == 1 && CGEvent.pasted.count == 4)
        NSWorkspace.shared.frontmostApplication = (1, "com.openai.codex")
        electron = true
        let web = InsertionTarget.capture(1, interaction: interaction)!
        precondition(manualAX && web.focus(interaction: interaction) == .unavailable)
        RunLoop.main.run(until: Date().addingTimeInterval(0.08))
        precondition(web.focus(interaction: interaction) == .same)
        focused = "D"
        removed.insert("C")
        precondition(web.focus(interaction: interaction) == .same)
        fieldPID = 2
        insertion.insert("wrong owner", target: web, animated: false)
        RunLoop.main.run(until: Date().addingTimeInterval(0.5))
        precondition(misses == 2 && CGEvent.pasted.count == 4 && board.text == "new copy")
        print("PASS: consecutive Fn, target identity, stale and transient AX, multiline paste, conditional restore")
    }
}
