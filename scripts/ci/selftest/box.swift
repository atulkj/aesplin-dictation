// The app that the self-test pastes into: a plain window with a text box, in a
// process of its own. 25 times a second it writes what the box holds, where its
// cursor is, and whether its window is in front, to box.json.
import AppKit

let folder = CommandLine.arguments[1]

final class Box: NSObject, NSApplicationDelegate, NSWindowDelegate {
    let window = NSWindow(
        contentRect: NSRect(x: 60, y: 300, width: 520, height: 320),
        styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: false)
    var text: NSTextView!
    var n = 0
    var deactivated = 0

    func applicationDidFinishLaunching(_: Notification) {
        // Command-V reaches a text box through the Edit menu.
        let menu = NSMenu()
        for title in ["Box", "Edit"] {
            let item = NSMenuItem()
            item.submenu = NSMenu(title: title)
            menu.addItem(item)
        }
        menu.items[1].submenu?.addItem(
            withTitle: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
        NSApp.mainMenu = menu

        let scroll = NSTextView.scrollableTextView()
        text = scroll.documentView as? NSTextView
        text.font = .systemFont(ofSize: 14)
        text.isRichText = false
        text.isAutomaticQuoteSubstitutionEnabled = false
        text.isAutomaticDashSubstitutionEnabled = false
        text.isAutomaticTextReplacementEnabled = false
        text.isAutomaticSpellingCorrectionEnabled = false
        text.isContinuousSpellCheckingEnabled = false
        window.title = "Self-test text box"
        window.contentView = scroll
        window.delegate = self
        window.makeKeyAndOrderFront(nil)
        window.makeFirstResponder(text)
        NSApp.activate(ignoringOtherApps: true)
        Timer.scheduledTimer(withTimeInterval: 0.04, repeats: true) { _ in self.write() }
    }

    func windowDidResignKey(_: Notification) { deactivated += 1 }

    func write() {
        n += 1
        let screen = NSScreen.screens[0].frame.height
        let caret = text.firstRect(
            forCharacterRange: NSRange(location: text.selectedRange().location, length: 0),
            actualRange: nil)
        let process = Int(ProcessInfo.processInfo.processIdentifier)
        let state: [String: Any] = [
            "n": n, "form": process, "box": process, "text": text.string,
            "foreground": NSApp.isActive && window.isKeyWindow, "deactivated": deactivated,
            "caret": [caret.minX, screen - caret.maxY, caret.maxX, screen - caret.minY].map {
                Int($0.rounded())
            },
        ]
        let json = try! JSONSerialization.data(withJSONObject: state)
        try? json.write(to: URL(fileURLWithPath: folder + "/box.json"), options: .atomic)
        if FileManager.default.fileExists(atPath: folder + "/stop") { NSApp.terminate(nil) }
    }
}

let app = NSApplication.shared
let box = Box()
app.delegate = box
app.setActivationPolicy(.regular)
app.run()
