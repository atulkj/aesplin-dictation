// Scratch: writes down which app comes to the front, and when.
import AppKit
setvbuf(stdout, nil, _IOLBF, 0)
let began = Date()
func say(_ s: String) { print("front: \(String(format: "%6.2f", Date().timeIntervalSince(began))) \(s)") }
func name(_ a: NSRunningApplication?) -> String { a.map { "\($0.localizedName ?? "?") [\($0.processIdentifier)]" } ?? "none" }
let center = NSWorkspace.shared.notificationCenter
for (n, what) in [(NSWorkspace.didLaunchApplicationNotification, "started"), (NSWorkspace.didTerminateApplicationNotification, "ended"), (NSWorkspace.didActivateApplicationNotification, "ACTIVE"), (NSWorkspace.didDeactivateApplicationNotification, "not active")] {
    center.addObserver(forName: n, object: nil, queue: nil) { say("\(what): \(name($0.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication))") }
}
var last = ""
Timer.scheduledTimer(withTimeInterval: 0.05, repeats: true) { _ in
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
    let first = list.first { ($0[kCGWindowLayer as String] as? Int ?? 1) == 0 && (($0[kCGWindowBounds as String] as? [String: CGFloat])?["Height"] ?? 0) > 100 }
    let now = "in front \(name(NSWorkspace.shared.frontmostApplication)), topmost window \(first?[kCGWindowOwnerName as String] as? String ?? "none")"
    if now != last { say(now); last = now }
}
say("watching")
let app = NSApplication.shared; app.setActivationPolicy(.prohibited)
DispatchQueue.main.asyncAfter(deadline: .now() + (Double(CommandLine.arguments.dropFirst().first ?? "8") ?? 8)) { exit(0) }
app.run()
