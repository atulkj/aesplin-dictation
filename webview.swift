// Scratch: how to make web views paint on the macOS 27 build machine, where
// Safari's stay blank too.
import AppKit
import WebKit

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let html = "<html><body style='margin:0;font:16px sans-serif'><div style='background:#1f6fd1;color:#fff;width:180px;height:70px;border-radius:30px'>painted</div><script>document.title='ran'</script></body></html>"
var kept: [(String, WKWebView, NSWindow)] = []
func preferences(_ off: [String]) -> WKPreferences {
    let p = WKPreferences()
    let list = NSSelectorFromString("_features")
    let features = (WKPreferences.self as AnyObject).perform(list)?.takeUnretainedValue() as? [NSObject] ?? []
    typealias Set = @convention(c) (AnyObject, Selector, Bool, AnyObject) -> Void
    let set = NSSelectorFromString("_setEnabled:forFeature:")
    for f in features {
        let key = f.value(forKey: "key") as? String ?? "?"
        if off.contains(key), let m = class_getInstanceMethod(WKPreferences.self, set) {
            unsafeBitCast(method_getImplementation(m), to: Set.self)(p, set, false, f)
            print("off: \(key)")
        }
        if off.isEmpty, ["gpu", "accel", "layer", "render", "iosurface", "threaded", "drawing"].contains(where: { key.lowercased().contains($0) }) {
            print("feature \(key) default \(f.value(forKey: "defaultValue") ?? "?")")
        }
    }
    return p
}
let kinds: [(String, [String])] = [
    ("as is", []),
    ("no GPU process", ["UseGPUProcessForDOMRenderingEnabled"]),
    ("no accelerated drawing", ["AcceleratedDrawingEnabled"]),
    ("neither", ["UseGPUProcessForDOMRenderingEnabled", "AcceleratedDrawingEnabled"]),
    ("no layers", ["AcceleratedCompositingEnabled"]),
    ("none of them", ["UseGPUProcessForDOMRenderingEnabled", "AcceleratedDrawingEnabled", "AcceleratedCompositingEnabled", "SiteIsolationEnabled", "RemoteSnapshottingEnabled"]),
]
for (n, kind) in kinds.enumerated() {
    let configuration = WKWebViewConfiguration()
    configuration.preferences = preferences(kind.1)
    let frame = NSRect(x: 20 + (n % 3) * 230, y: 500 - (n / 3) * 180, width: 200, height: 120)
    let window = NSWindow(contentRect: frame, styleMask: [.titled], backing: .buffered, defer: false)
    window.title = kind.0
    let view = WKWebView(frame: NSRect(origin: .zero, size: frame.size), configuration: configuration)
    window.contentView = view
    view.loadHTMLString(html, baseURL: nil)
    window.orderFrontRegardless()
    kept.append((kind.0, view, window))
}
Timer.scheduledTimer(withTimeInterval: 3, repeats: true) { t in
    for (name, view, _) in kept { print("webview \(name): title \(view.title ?? "-")") }
    fflush(stdout)
}
DispatchQueue.main.asyncAfter(deadline: .now() + 13) { exit(0) }
app.run()
