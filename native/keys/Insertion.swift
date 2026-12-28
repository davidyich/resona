import AppKit
import ApplicationServices

private func attribute(_ element: AXUIElement, _ key: String) -> CFTypeRef? {
    var value: CFTypeRef?
    guard AXUIElementCopyAttributeValue(element, key as CFString, &value) == .success else { return nil }
    return value
}

private func elementAttribute(_ element: AXUIElement, _ key: String) -> AXUIElement? {
    guard let value = attribute(element, key), CFGetTypeID(value) == AXUIElementGetTypeID() else { return nil }
    return (value as! AXUIElement)
}

// Keep only accessibility identities, never the draft or selection. A new
// text view in another window or another scroll area is a different target.
struct ChatEditor: Equatable {
    let parent: AXUIElement
    let role: String
    let identifier: String?

    static func capture(_ field: AXUIElement) -> Self? {
        guard let role = attribute(field, kAXRoleAttribute) as? String,
              let parent = elementAttribute(field, kAXParentAttribute) else { return nil }
        let nativeID = attribute(field, kAXIdentifierAttribute) as? String
        let id = nativeID?.isEmpty == false ? nativeID : attribute(field, "AXDOMIdentifier") as? String
        let identifier = id?.isEmpty == false ? id : nil
        // An anonymous text area must be the content of its own scroll view.
        if identifier == nil {
            guard role == kAXTextAreaRole, attribute(parent, kAXRoleAttribute) as? String == kAXScrollAreaRole,
                  let contents = attribute(parent, kAXContentsAttribute) as? [AXUIElement],
                  contents == [field] else { return nil }
        }
        return Self(parent: parent, role: role, identifier: identifier)
    }
}

final class InsertionTarget {
    let pid: pid_t
    private var field: AXUIElement?
    private let window: AXUIElement?
    let chatGPT: Bool
    private var editor: ChatEditor?
    private let atPress: Int
    private var pending = false

    private init(pid: pid_t, window: AXUIElement?, chatGPT: Bool, interaction: Int) {
        self.pid = pid
        self.window = window
        self.chatGPT = chatGPT
        self.atPress = interaction
    }

    static func capture(_ pid: pid_t, interaction: Int) -> Self? {
        guard pid > 0, let app = NSWorkspace.shared.frontmostApplication,
              app.processIdentifier == pid else { return nil }
        let electron = app.bundleIdentifier == "com.openai.codex"
        let chatGPT = electron || app.bundleIdentifier == "com.openai.chat"
        let application: AXUIElement = AXUIElementCreateApplication(pid)
        let window = elementAttribute(application, kAXFocusedWindowAttribute)
        if chatGPT && window == nil { return nil }
        let target = Self(pid: pid, window: window, chatGPT: chatGPT, interaction: interaction)
        if let field = target.focused() {
            target.field = field
            if chatGPT { target.editor = ChatEditor.capture(field) }
        } else {
            guard let window else { return nil }
            // Electron can expose only a window or an AXGroup until an assistive
            // app requests the web accessibility tree.
            if electron {
                _ = AXUIElementSetAttributeValue(application, "AXManualAccessibility" as CFString, true as CFTypeRef)
            }
            target.pending = true
            target.retryCapture(window, until: .now() + 0.25)
        }
        return target
    }

    // Fn-down may coincide with the previous paste rebuilding the composer.
    // Don't wait in the event tap or bind a later, unrelated focus change.
    private func retryCapture(_ window: AXUIElement, until deadline: DispatchTime) {
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.02) { [weak self] in
            guard let self else { return }
            self.pending = false
            guard DispatchTime.now() < deadline, self.atPress == interaction,
                  NSWorkspace.shared.frontmostApplication?.processIdentifier == self.pid,
                  elementAttribute(AXUIElementCreateApplication(self.pid), kAXFocusedWindowAttribute) == window
                else { return }
            guard let field = self.focused() else {
                self.pending = true
                self.retryCapture(window, until: deadline)
                return
            }
            self.field = field
            if self.chatGPT { self.editor = ChatEditor.capture(field) }
        }
    }

    private func focused() -> AXUIElement? {
        let system = elementAttribute(AXUIElementCreateSystemWide(), kAXFocusedUIElementAttribute)
        guard let field = system ?? elementAttribute(AXUIElementCreateApplication(pid), kAXFocusedUIElementAttribute)
            else { return nil }
        var owner: pid_t = 0
        guard AXUIElementGetPid(field, &owner) == .success, owner == pid else { return nil }
        if let window, let containing = elementAttribute(field, kAXWindowAttribute), containing != window { return nil }
        if chatGPT {
            guard let role = attribute(field, kAXRoleAttribute) as? String,
                  role == kAXTextAreaRole || (role == kAXTextFieldRole
                      && attribute(field, kAXSubroleAttribute) as? String != kAXSecureTextFieldSubrole)
                else { return nil }
        }
        return field
    }

    enum Focus { case same, unavailable, changed }
    func focus(interaction: Int) -> Focus {
        guard NSWorkspace.shared.frontmostApplication?.processIdentifier == pid else { return .changed }
        if let window {
            guard let active = elementAttribute(AXUIElementCreateApplication(pid), kAXFocusedWindowAttribute)
                else { return .unavailable }
            if active != window { return .changed }
        }
        if pending { return .unavailable }
        guard let field else { return .changed }
        guard let current = focused() else { return .unavailable }
        if current == field { return .same }
        // ChatGPT can rebuild its composer between Fn-down and insertion.
        // Never follow focus to another live field, even with a matching ID.
        var role: CFTypeRef?
        guard let editor, interaction == atPress,
              AXUIElementCopyAttributeValue(field, kAXRoleAttribute as CFString, &role) == .invalidUIElement,
              ChatEditor.capture(current) == editor else { return .changed }
        return .same
    }
}

final class TextInsertion {
    private var generation = 0
    private var restoreSerial = 0
    private var restoreClipboard: (() -> Void)?

    func cancel() { generation += 1 }
    func shutdown() {
        cancel()
        restoreClipboard?()
        restoreClipboard = nil
    }
    func insert(_ text: String, target: InsertionTarget, animated: Bool) {
        cancel()
        let token = generation
        func valid() -> Bool {
            token == self.generation && target.focus(interaction: interaction) == .same
        }
        func modifiersHeld() -> Bool {
            var flags = CGEventSource.flagsState(.combinedSessionState)
            // A second dictation can start before the first result is ready.
            // Only ignore Fn when our tap swallowed it as the hold shortcut.
            if held && fnDown && swallowed.contains(fnKey) && shortcut?.code == fnKey && heldMask == 16 {
                flags.remove(.maskSecondaryFn)
            }
            return !flags.intersection([.maskShift, .maskControl, .maskAlternate, .maskCommand, .maskSecondaryFn]).isEmpty
        }
        func letter(_ index: String.Index) {
            guard index < text.endIndex else { return }
            guard valid(), !modifiersHeld() else { send("miss"); return }
            let end = text.index(after: index)
            let character = String(text[index..<end])
            let newline = character == "\n" || character == "\r" || character == "\r\n"
            guard let down = CGEvent(keyboardEventSource: nil, virtualKey: newline ? 36 : 0, keyDown: true),
                  let up = CGEvent(keyboardEventSource: nil, virtualKey: newline ? 36 : 0, keyDown: false) else {
                send("miss"); return
            }
            down.flags = []
            up.flags = []
            if !newline {
                let units = Array(character.utf16)
                units.withUnsafeBufferPointer { buffer in
                    if let address = buffer.baseAddress {
                        down.keyboardSetUnicodeString(stringLength: buffer.count, unicodeString: address)
                        up.keyboardSetUnicodeString(stringLength: buffer.count, unicodeString: address)
                    }
                }
            }
            down.postToPid(target.pid)
            up.postToPid(target.pid)
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.012) { letter(end) }
        }
        func paste() {
            guard let down = CGEvent(keyboardEventSource: nil, virtualKey: 9, keyDown: true),
                  let up = CGEvent(keyboardEventSource: nil, virtualKey: 9, keyDown: false) else {
                send("miss"); return
            }
            let board = NSPasteboard.general
            let before = board.changeCount
            var previous = [NSPasteboardItem]()
            for item in board.pasteboardItems ?? [] {
                let copy = NSPasteboardItem()
                for type in item.types {
                    guard let bytes = item.data(forType: type) else { send("miss"); return }
                    copy.setData(bytes, forType: type)
                }
                previous.append(copy)
            }
            guard valid(), !modifiersHeld(), before == board.changeCount else { send("miss"); return }
            board.clearContents()
            guard board.setString(text, forType: .string) else {
                if !previous.isEmpty { board.writeObjects(previous) }
                send("miss"); return
            }
            let change = board.changeCount
            self.restoreClipboard = {
                if board.changeCount == change {
                    board.clearContents()
                    if !previous.isEmpty { board.writeObjects(previous) }
                }
            }
            guard valid(), !modifiersHeld(), board.changeCount == change else { self.shutdown(); send("miss"); return }
            down.flags = .maskCommand
            up.flags = .maskCommand
            down.postToPid(target.pid)
            up.postToPid(target.pid)
            self.restoreSerial += 1
            let serial = self.restoreSerial
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.65) {
                guard serial == self.restoreSerial else { return }
                self.restoreClipboard?()
                self.restoreClipboard = nil
            }
        }
        func begin(_ waits: Int = 0) {
            guard token == self.generation else { send("miss"); return }
            // Wait for the previous restore callback, even after sleep or a clock change.
            if self.restoreClipboard != nil {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.03) { begin() }
                return
            }
            let focus = target.focus(interaction: interaction)
            guard focus != .changed else { send("miss"); return }
            if focus == .unavailable || modifiersHeld() {
                guard waits < 15 else { send("miss"); return }
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.02) { begin(waits + 1) }
            } else if animated && !(target.chatGPT && text.contains(where: { $0.isNewline })) {
                letter(text.startIndex)
            } else {
                // Return can submit a message. Paste a multiline chat draft as a whole.
                paste()
            }
        }
        begin()
    }
}
