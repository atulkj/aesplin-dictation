// On which thread does macOS answer an app that asks itself through
// Accessibility from a thread of its own? Scratch code, never shipped.
import AppKit
import ApplicationServices
import WebKit

let out = CommandLine.arguments[1]
FileManager.default.createFile(atPath: out, contents: nil)
let file = FileHandle(forWritingAtPath: out)!
let lock = NSLock()
func say(_ s: String) { lock.lock(); file.write((s + "\n").data(using: .utf8)!); lock.unlock() }

var seen: [String: Int] = [:]
func note(_ what: String) {
    lock.lock()
    seen["\(what) on \(Thread.isMainThread ? "the main thread" : "ANOTHER thread")", default: 0] += 1
    lock.unlock()
}

final class Text: NSTextView {
    override func accessibilityRole() -> NSAccessibility.Role? { note("text role"); return super.accessibilityRole() }
    override func accessibilitySelectedTextRange() -> NSRange { note("text range"); return super.accessibilitySelectedTextRange() }
    override func accessibilityString(for range: NSRange) -> String? { note("text string"); return super.accessibilityString(for: range) }
}
final class App: NSApplication {
    override func accessibilityRole() -> NSAccessibility.Role? { note("app role"); return super.accessibilityRole() }
}

func get(_ e: AXUIElement, _ name: String) -> (Int32, CFTypeRef?) {
    var v: CFTypeRef?
    let r = AXUIElementCopyAttributeValue(e, name as CFString, &v)
    return (r.rawValue, v)
}
func ask() -> String {
    let app = AXUIElementCreateApplication(getpid())
    AXUIElementSetMessagingTimeout(app, 1)
    let role = get(app, "AXRole")
    let focus = get(app, "AXFocusedUIElement")
    guard let box = focus.1 else { return "role \(role.0), focus \(focus.0)" }
    let e = box as! AXUIElement
    AXUIElementSetMessagingTimeout(e, 1)
    var pid: pid_t = 0
    AXUIElementGetPid(e, &pid)
    let kind = get(e, "AXRole")
    let range = get(e, "AXSelectedTextRange")
    var r = CFRange(location: 0, length: 3)
    let arg = AXValueCreate(.cfRange, &r)!
    var s: CFTypeRef?
    let text = AXUIElementCopyParameterizedAttributeValue(e, "AXStringForRange" as CFString, arg, &s)
    return "role \(role.0), focus \(focus.0) in process \(pid == getpid() ? "itself" : "another"), \(kind.1 as? String ?? "?"), range \(range.0), text \(text.rawValue) \(s as? String ?? "-")"
}
func ms(_ t: DispatchTime) -> Double { Double(DispatchTime.now().uptimeNanoseconds - t.uptimeNanoseconds) / 1e6 }
func report(_ title: String) {
    lock.lock(); let s = seen; seen = [:]; lock.unlock()
    say("\(title): " + (s.isEmpty ? "nothing overridden was asked" : s.sorted { $0.key < $1.key }.map { "\($0.key) ×\($0.value)" }.joined(separator: "; ")))
}

let app = App.shared as! App
app.setActivationPolicy(.regular)
let window = NSWindow(contentRect: NSRect(x: 100, y: 200, width: 500, height: 300), styleMask: [.titled, .resizable], backing: .buffered, defer: false)
let text = Text(frame: NSRect(x: 0, y: 0, width: 500, height: 300))
text.string = "Seen for the chest pain."
window.contentView = text
let web = WKWebView(frame: NSRect(x: 0, y: 0, width: 500, height: 300))
web.loadHTMLString("<textarea id=t autofocus style='width:400px;height:200px'>Seen for</textarea><script>t.focus();t.setSelectionRange(8,8)</script>", baseURL: nil)
window.makeKeyAndOrderFront(nil)
window.makeFirstResponder(text)
app.activate(ignoringOtherApps: true)

Thread.detachNewThread {
    sleep(2)
    say("trusted \(AXIsProcessTrusted()), in front \(NSWorkspace.shared.frontmostApplication?.processIdentifier == getpid())")
    var t = DispatchTime.now()
    say("own text box, main thread free: \(ask()), \(ms(t)) ms"); report("  answered")
    // The main thread busy for 2 s: does the answer wait for it?
    DispatchQueue.main.async { usleep(2_000_000) }
    usleep(100_000)
    t = DispatchTime.now()
    say("own text box, main thread busy: \(ask()), \(ms(t)) ms"); report("  answered")
    sleep(3)
    DispatchQueue.main.sync { window.contentView = web; window.makeFirstResponder(web) }
    sleep(2)
    DispatchQueue.main.sync { web.evaluateJavaScript("t.focus()", completionHandler: nil) }
    sleep(1)
    t = DispatchTime.now()
    say("own web page, main thread free: \(ask()), \(ms(t)) ms"); report("  answered")
    DispatchQueue.main.async { usleep(2_000_000) }
    usleep(100_000)
    t = DispatchTime.now()
    say("own web page, main thread busy: \(ask()), \(ms(t)) ms"); report("  answered")
    sleep(3)
    // Again and again while the main thread changes what is asked about.
    var on = true
    DispatchQueue.main.async {
        Timer.scheduledTimer(withTimeInterval: 0.002, repeats: true) { timer in
            guard on else { timer.invalidate(); return }
            let which = Int.random(in: 0..<6)
            if which == 0 { window.contentView = text; window.makeFirstResponder(text) }
            if which == 1 { window.contentView = web; window.makeFirstResponder(web) }
            if which == 2 { text.string = String(repeating: "Seen for ", count: Int.random(in: 1..<50)) }
            if which == 3 { window.setContentSize(NSSize(width: Int.random(in: 300..<600), height: 300)) }
            if which == 4 { window.orderOut(nil); window.makeKeyAndOrderFront(nil) }
            if which == 5 { window.makeFirstResponder(nil) }
        }
    }
    var asked = 0
    let end = Date().addingTimeInterval(60)
    while Date() < end { _ = ask(); asked += 1; if asked % 500 == 0 { say("asked \(asked) times") } }
    on = false
    say("asked \(asked) times while it changed, without a crash"); report("  answered")
    exit(0)
}
app.run()
