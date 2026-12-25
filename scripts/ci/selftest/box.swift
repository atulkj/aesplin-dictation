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
            withTitle: "Paste", action: #selector(pasteWhenReady(_:)), keyEquivalent: "v")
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

    /// Pastes, once it has been busy for the milliseconds that the self-test
    /// wrote in "busy", as a big record or a slow web page is.
    @objc func pasteWhenReady(_ sender: Any?) {
        let busy = try? String(contentsOfFile: folder + "/busy", encoding: .utf8)
        usleep(UInt32(busy ?? "0")! * 1000)
        text.paste(sender)
    }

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

/// Reads the colour at a point when the self-test asks for one: "x y" in
/// pixel.req, "red green blue" in pixel.txt.
typealias Capture = @convention(c) (UInt32, CGRect) -> Unmanaged<CGImage>?
func answerColours() {
    let capture = unsafeBitCast(
        dlsym(UnsafeMutableRawPointer(bitPattern: -2), "CGDisplayCreateImageForRect"), to: Capture?.self)
    let request = folder + "/pixel.req"
    var said = false
    while true {
        usleep(2000)
        guard let asked = try? String(contentsOfFile: request, encoding: .utf8) else { continue }
        try? FileManager.default.removeItem(atPath: request)
        let spot = asked.split(separator: " ").compactMap { Double($0) }
        guard spot.count == 2 else { continue }
        let image = capture?(CGMainDisplayID(), CGRect(x: spot[0], y: spot[1], width: 1, height: 1))?.takeRetainedValue()
        var answer = "0 0 0"
        // Blue comes first, as little-endian ARGB.
        if let bytes = image?.dataProvider?.data as Data?, bytes.count >= 3 {
            answer = "\(bytes[2]) \(bytes[1]) \(bytes[0])"
        } else if !said {
            said = true
            print("no picture of the screen: function \(capture != nil), image \(image != nil)")
        }
        try? answer.write(toFile: folder + "/pixel.txt", atomically: true, encoding: .utf8)
    }
}
Thread.detachNewThread(answerColours)

let app = NSApplication.shared
let box = Box()
app.delegate = box
app.setActivationPolicy(.regular)
app.run()
