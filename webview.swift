// Scratch: do web views paint on this Mac? A plain one, one in a clear panel that
// never takes the keyboard, and one that is loaded before its window shows.
import AppKit
import WebKit

final class Panel: NSPanel { override var canBecomeKey: Bool { false } }
let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let html = "<html><body style='margin:0;font:20px sans-serif'><div style='background:#1f6fd1;color:#fff;width:200px;height:120px;border-radius:30px'>painted</div><script>document.title='ran';requestAnimationFrame(()=>document.title='frame')</script></body></html>"
var kept: [(String, WKWebView, NSWindow)] = []
func make(_ name: String, _ x: CGFloat, panel: Bool, clear: Bool, late: Bool) {
    let frame = NSRect(x: x, y: 400, width: 240, height: 160)
    let window = panel
        ? Panel(contentRect: frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        : NSWindow(contentRect: frame, styleMask: [.titled], backing: .buffered, defer: false)
    let view = WKWebView(frame: NSRect(origin: .zero, size: frame.size))
    if clear { window.isOpaque = false; window.backgroundColor = .clear; view.setValue(false, forKey: "drawsBackground") }
    window.contentView = view
    if panel { window.level = .statusBar }
    view.loadHTMLString(html, baseURL: nil)
    kept.append((name, view, window))
    DispatchQueue.main.asyncAfter(deadline: .now() + (late ? 3 : 0)) { window.orderFrontRegardless() }
}
make("window", 20, panel: false, clear: false, late: false)
make("clear panel", 280, panel: true, clear: true, late: false)
make("clear panel, shown late", 540, panel: true, clear: true, late: true)
Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { t in
    for (name, view, window) in kept { print("webview \(name): title \(view.title ?? "-"), visible \(window.occlusionState.contains(.visible))") }
    fflush(stdout)
}
DispatchQueue.main.asyncAfter(deadline: .now() + 14) { exit(0) }
app.run()
