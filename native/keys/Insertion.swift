import AppKit
import ApplicationServices

final class TextInsertion {
    private var generation = 0
    private var restoreClipboard: (() -> Void)?
    private var clipboardReadyAt = Date.distantPast

    func cancel() { generation += 1 }
    func shutdown() {
        cancel()
        restoreClipboard?()
        restoreClipboard = nil
    }
    func insert(_ text: String, pid: pid_t, element: AXUIElement?, animated: Bool) {
        cancel()
        let token = generation
        func valid() -> Bool {
            token == self.generation && NSWorkspace.shared.frontmostApplication?.processIdentifier == pid
                && (element == nil || element == focused())
        }
        func modifiersHeld() -> Bool {
            let flags = CGEventSource.flagsState(.combinedSessionState)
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
            down.post(tap: .cghidEventTap)
            up.post(tap: .cghidEventTap)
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
            guard valid(), !modifiersHeld() else { self.shutdown(); send("miss"); return }
            down.flags = .maskCommand
            up.flags = .maskCommand
            down.post(tap: .cghidEventTap)
            up.post(tap: .cghidEventTap)
            self.clipboardReadyAt = Date().addingTimeInterval(0.65)
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.65) {
                self.restoreClipboard?()
                self.restoreClipboard = nil
            }
        }
        func begin(_ waits: Int = 0) {
            guard valid() else { send("miss"); return }
            let clipboardDelay = self.clipboardReadyAt.timeIntervalSinceNow
            if clipboardDelay > 0 {
                DispatchQueue.main.asyncAfter(deadline: .now() + clipboardDelay + 0.01) { begin() }
            } else if modifiersHeld(), waits < 30 {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.01) { begin(waits + 1) }
            } else if modifiersHeld() {
                send("miss")
            } else if animated {
                letter(text.startIndex)
            } else {
                paste()
            }
        }
        begin()
    }
}
