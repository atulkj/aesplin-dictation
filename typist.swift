// Scratch: presses keys as a person would, from an app of its own, and sees what arrives.
import AppKit
import ApplicationServices

let args = CommandLine.arguments
let out = fopen("/tmp/typist.txt", "a")!
func say(_ s: String) { fputs("typist \(s)\n", out); fflush(out) }
func key(_ code: CGKeyCode, _ down: Bool, _ flags: UInt64 = 0) {
    let e = CGEvent(keyboardEventSource: CGEventSource(stateID: .hidSystemState), virtualKey: code, keyDown: down)!
    e.flags = CGEventFlags(rawValue: flags); e.post(tap: .cghidEventTap)
}
func value() -> String {
    guard let app = NSRunningApplication.runningApplications(withBundleIdentifier: "com.apple.TextEdit").first else { return "?" }
    var focused: AnyObject?, v: AnyObject?
    let ax = AXUIElementCreateApplication(app.processIdentifier)
    AXUIElementSetMessagingTimeout(ax, 1)
    guard AXUIElementCopyAttributeValue(ax, "AXFocusedUIElement" as CFString, &focused) == .success else { return "??" }
    AXUIElementCopyAttributeValue(focused as! AXUIElement, "AXValue" as CFString, &v)
    return v as? String ?? "???"
}
switch args[1] {
case "type":
    var arrived = 0, slowest = 0.0
    let count = Int(args[2])!
    for _ in 0..<count {
        let was = value().count, at = Date()
        key(7, true); key(7, false)
        while Date().timeIntervalSince(at) < 1.5 {
            if value().count > was { arrived += 1; slowest = max(slowest, Date().timeIntervalSince(at)); break }
            usleep(2_000)
        }
        usleep(80_000)
    }
    say("\(args[3...].joined(separator: " ")): \(arrived) of \(count) keys arrived, slowest \(Int(slowest * 1000)) ms, text now \(value().count) long")
case "hold":   // Control + Command, as for a dictation, while the app pastes
    key(59, true, 0x40101); usleep(20_000); key(55, true, 0x140109); usleep(300_000)
    kill(pid_t(args[2])!, SIGUSR1); usleep(700_000)
    key(55, false, 0x40101); usleep(20_000); key(59, false, 0x100)
    usleep(200_000); say("held Control + Command through a paste; text now \(value().count) long")
case "hotkey":
    key(58, true, 0x80120); key(56, true, 0xa0122); key(9, true, 0xa0122); usleep(50_000); key(9, false, 0xa0122); key(56, false, 0x80120); key(58, false, 0x100)
    usleep(300_000); say("pressed Option + Shift + V; text now ends with \(value().suffix(3).debugDescription)")
default: break
}
