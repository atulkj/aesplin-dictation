// Scratch: an app that starts itself again: does its window come to the front?
//   again first WAY WHEN     shows a window, waits for WHEN, starts itself again
//   again second WAY WHEN    the new one
import AppKit
let args = CommandLine.arguments
func say(_ s: String) { let f = fopen("/tmp/again.txt", "a")!; fputs("again: \(args.dropFirst().joined(separator: " ")): \(s)\n", f); fclose(f) }
let app = NSApplication.shared
app.setActivationPolicy(.regular)
let window = NSWindow(contentRect: NSRect(x: 100, y: 200, width: 300, height: 150), styleMask: [.titled], backing: .buffered, defer: false)
window.title = args.dropFirst().joined(separator: " ")
let began = Date()
func front() -> String { "\(NSWorkspace.shared.frontmostApplication?.localizedName ?? "?"), active \(app.isActive), key \(window.isKeyWindow)" }
DispatchQueue.main.async {
    window.makeKeyAndOrderFront(nil); app.activate(ignoringOtherApps: true)
    if args[1] == "second" { DispatchQueue.main.asyncAfter(deadline: .now() + 2.5) { say("in front \(front())"); exit(0) }; return }
    DispatchQueue.main.asyncAfter(deadline: .now() + 2) {
        say("in front \(front())")
        let go = {
            say("starting again, in front \(front())")
            let p = Process()
            if args[2] == "spawn" {
                p.executableURL = Bundle.main.executableURL; p.arguments = ["second", args[2], args[3]]
            } else {
                p.executableURL = URL(fileURLWithPath: "/bin/sh")
                p.arguments = ["-c", "while kill -0 \"$0\" 2>/dev/null; do sleep 0.1; done; open -n \"$1\" --args second \(args[2]) \(args[3])", "\(ProcessInfo.processInfo.processIdentifier)", Bundle.main.bundlePath]
            }
            try? p.run(); app.terminate(nil)
        }
        if args[3] == "active" { go(); return }
        // Another app is in front by then: the script opens one.
        Timer.scheduledTimer(withTimeInterval: 0.2, repeats: true) { _ in if !app.isActive { DispatchQueue.main.asyncAfter(deadline: .now() + 1) { go() }; } ; if Date().timeIntervalSince(began) > 12 { say("never left the front"); exit(1) } }
    }
}
app.run()
