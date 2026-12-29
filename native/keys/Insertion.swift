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
private struct EditorIdentity: Equatable {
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
    private let window: AXUIElement
    private var requestedFocus: AXUIElement?
    private var editor: EditorIdentity?
    private var replacement: AXUIElement?
    private let atPress: Int
    private var pending = false
    private var rejectedFocus = false

    private init(pid: pid_t, window: AXUIElement, interaction: Int) {
        self.pid = pid
        self.window = window
        self.atPress = interaction
    }

    static func capture(_ pid: pid_t, interaction: Int) -> Self? {
        guard pid > 0, let app = NSWorkspace.shared.frontmostApplication,
              app.processIdentifier == pid else { return nil }
        let application: AXUIElement = AXUIElementCreateApplication(pid)
        guard let window = elementAttribute(application, kAXFocusedWindowAttribute) else { return nil }
        let target = Self(pid: pid, window: window, interaction: interaction)
        if !target.bindEditor() {
            guard !target.rejectedFocus else { return nil }
            if target.requestedFocus == nil {
                requestAccessibility(application, pid: pid)
            }
            target.pending = true
            target.retryCapture(window, until: .now() + 0.65)
        }
        return target
    }

    private func bindEditor() -> Bool {
        guard let node = focused() else { return false }
        field = node
        editor = EditorIdentity.capture(node)
        // The focus request pins only the initial confirmation. After that
        // apply the same replacement checks as for a directly focused field.
        requestedFocus = nil
        return true
    }

    // A cold renderer can take seconds. Keep the focus deadline bounded.
    private static let enhanced = "AXEnhancedUserInterface"
    private static var requestedApp: AXUIElement?

    private static func requestAccessibility(_ app: AXUIElement, pid: pid_t) {
        guard requestedApp != app,
              AXUIElementSetAttributeValue(app, "AXManualAccessibility" as CFString, kCFBooleanTrue) == .attributeUnsupported,
              attribute(app, enhanced) as? Bool == false,
              NSWorkspace.shared.frontmostApplication?.processIdentifier == pid else { return }
        releaseAccessibility()
        // Chromium can consume the request even when AppKit reports notImplemented.
        _ = AXUIElementSetAttributeValue(app, enhanced as CFString, kCFBooleanTrue)
        requestedApp = app
        func checkFrontmost() {
            guard requestedApp == app else { return }
            guard NSWorkspace.shared.frontmostApplication?.processIdentifier == pid else {
                releaseAccessibility()
                return
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { checkFrontmost() }
        }
        checkFrontmost()
    }

    static func releaseAccessibility() {
        guard let app = requestedApp else { return }
        requestedApp = nil
        _ = AXUIElementSetAttributeValue(app, enhanced as CFString, kCFBooleanFalse)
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
            if !self.bindEditor() && !self.rejectedFocus {
                self.pending = true
                self.retryCapture(window, until: deadline)
            }
        }
    }

    private func owns(_ node: AXUIElement) -> Bool {
        var owner: pid_t = 0
        return AXUIElementGetPid(node, &owner) == .success && owner == pid
            && elementAttribute(node, kAXWindowAttribute) == window
    }

    private func editable(_ node: AXUIElement) -> Bool {
        // Never retry a protected or disabled field against a later focus.
        if attribute(node, kAXSubroleAttribute) as? String == kAXSecureTextFieldSubrole
            || attribute(node, kAXEnabledAttribute) as? Bool == false {
            rejectedFocus = true
            return false
        }
        guard let role = attribute(node, kAXRoleAttribute) as? String else { return false }
        if role == kAXTextAreaRole || role == kAXTextFieldRole { return true }
        // A custom editor can expose a writable selection instead of a text
        // role. Check its capability without reading or changing the text.
        var writable: DarwinBoolean = false
        return AXUIElementIsAttributeSettable(node, kAXSelectedTextAttribute as CFString, &writable) == .success
            && writable.boolValue
    }

    // Only during capture. Never use a tree match alone to authorize input.
    private func markedEditor() -> AXUIElement? {
        var stack = [window], seen = Set<AXUIElement>()
        var match: AXUIElement?
        let deadline = DispatchTime.now() + 0.075
        while let node = stack.popLast() {
            guard seen.count < 600, DispatchTime.now() < deadline else { return nil }
            guard seen.insert(node).inserted else { continue }
            switch attribute(node, kAXRoleAttribute) as? String {
            case kAXTextAreaRole, kAXTextFieldRole:
                guard attribute(node, kAXFocusedAttribute) as? Bool == true else { continue }
                guard match == nil, owns(node), editable(node),
                      attribute(node, kAXEnabledAttribute) as? Bool == true,
                      attribute(node, kAXSelectedTextRangeAttribute) != nil else { return nil }
                match = node
            case kAXWindowRole, kAXGroupRole, kAXScrollAreaRole, "AXWebArea",
                 kAXSplitGroupRole, kAXTabGroupRole, kAXSheetRole, kAXToolbarRole:
                let children = attribute(node, kAXChildrenAttribute) as? [AXUIElement] ?? []
                guard stack.count + children.count <= 600 else { return nil }
                stack += children
            default: break
            }
        }
        return match
    }

    private func focused() -> AXUIElement? {
        let app: AXUIElement = AXUIElementCreateApplication(pid)
        let system: AXUIElement = AXUIElementCreateSystemWide()
        let key = kAXFocusedUIElementAttribute
        var requireMarked = false
        for source in [system, app] {
            var value: CFTypeRef?
            let status = AXUIElementCopyAttributeValue(source, key as CFString, &value)
            if status == .noValue || status == .attributeUnsupported { continue }
            if source == system && status == .cannotComplete {
                requireMarked = true
                continue
            }
            guard status == .success, let value, CFGetTypeID(value) == AXUIElementGetTypeID() else { return nil }
            let node = value as! AXUIElement
            guard owns(node) else { return nil }
            if editable(node) {
                guard requestedFocus == nil || node == requestedFocus,
                      !requireMarked || attribute(node, kAXFocusedAttribute) as? Bool == true else { return nil }
                return node
            }
            guard source == system, attribute(node, kAXRoleAttribute) as? String == kAXGroupRole else { return nil }
            requireMarked = true
        }
        func noFocus(_ source: AXUIElement) -> Bool {
            var value: CFTypeRef?
            return AXUIElementCopyAttributeValue(source, key as CFString, &value) == .noValue
        }
        guard !requireMarked, field == nil, requestedFocus == nil, let node = markedEditor(),
              atPress == interaction, NSWorkspace.shared.frontmostApplication?.processIdentifier == pid,
              elementAttribute(app, kAXFocusedWindowAttribute) == window,
              noFocus(system), noFocus(app), owns(node), editable(node),
              attribute(node, kAXFocusedAttribute) as? Bool == true else { return nil }
        requestedFocus = node
        guard AXUIElementSetAttributeValue(node, kAXFocusedAttribute as CFString, true as CFTypeRef) == .success else { return nil }
        return focused()
    }

    enum Focus { case same, unavailable, changed }
    func focus(interaction: Int) -> Focus {
        guard interaction == atPress, NSWorkspace.shared.frontmostApplication?.processIdentifier == pid else { return .changed }
        guard let active = elementAttribute(AXUIElementCreateApplication(pid), kAXFocusedWindowAttribute)
            else { return .unavailable }
        if active != window { return .changed }
        if pending { return .unavailable }
        guard let field else { return .changed }
        guard let current = focused() else { return rejectedFocus ? .changed : .unavailable }
        if current == field && replacement == nil { return .same }
        // A host can rebuild its editor between Fn-down and insertion.
        // Never follow focus to another live field, even with a matching ID.
        guard let editor, EditorIdentity.capture(current) == editor else { return .changed }
        if current != replacement {
            var role: CFTypeRef?
            guard AXUIElementCopyAttributeValue(replacement ?? field, kAXRoleAttribute as CFString, &role) == .invalidUIElement
                else { return .changed }
            replacement = current
        }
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
        InsertionTarget.releaseAccessibility()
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
            guard let down = CGEvent(keyboardEventSource: nil, virtualKey: 0, keyDown: true),
                  let up = CGEvent(keyboardEventSource: nil, virtualKey: 0, keyDown: false) else {
                send("miss delivery"); return
            }
            down.flags = []
            up.flags = []
            let units = Array(character.utf16)
            units.withUnsafeBufferPointer { buffer in
                if let address = buffer.baseAddress {
                    down.keyboardSetUnicodeString(stringLength: buffer.count, unicodeString: address)
                    up.keyboardSetUnicodeString(stringLength: buffer.count, unicodeString: address)
                }
            }
            down.postToPid(target.pid)
            up.postToPid(target.pid)
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.012) { letter(end) }
        }
        func paste() {
            guard let down = CGEvent(keyboardEventSource: nil, virtualKey: 9, keyDown: true),
                  let up = CGEvent(keyboardEventSource: nil, virtualKey: 9, keyDown: false) else {
                send("miss delivery"); return
            }
            let board = NSPasteboard.general
            let before = board.changeCount
            var previous = [NSPasteboardItem]()
            for item in board.pasteboardItems ?? [] {
                let copy = NSPasteboardItem()
                for type in item.types {
                    guard let bytes = item.data(forType: type) else { send("miss clipboard"); return }
                    copy.setData(bytes, forType: type)
                }
                previous.append(copy)
            }
            guard valid(), !modifiersHeld() else { send("miss"); return }
            guard before == board.changeCount else { send("miss clipboard"); return }
            board.clearContents()
            guard board.setString(text, forType: .string) else {
                if !previous.isEmpty { board.writeObjects(previous) }
                send("miss clipboard"); return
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
                guard waits < (focus == .unavailable ? 35 : 100) else {
                    send(focus == .unavailable ? "miss focus" : "miss modifier")
                    return
                }
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.02) { begin(waits + 1) }
            } else if animated && !text.contains(where: { $0.isNewline }) {
                letter(text.startIndex)
            } else {
                // Return can submit a form. Paste multiline text as a whole.
                paste()
            }
        }
        begin()
    }
}
