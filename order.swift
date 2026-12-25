// Scratch: does an app that starts in the order Aesplin does come to the front?
//   order POLICY EXTRA   as tao and Aesplin do: activates while it finishes
//   launching, is busy for a second, then shows its window and activates again.
import AppKit
let args = CommandLine.arguments
if args.contains("child") { exit(12) }
func say(_ s: String) { let f = fopen("/tmp/order.txt", "a")!; fputs("order: \(args.dropFirst().joined(separator: " ")): \(s)\n", f); fclose(f) }
let app = NSApplication.shared, policy: NSApplication.ActivationPolicy = args.dropFirst().first == "accessory" ? .accessory : .regular
let extra = args.count > 2 ? args[2] : "plain"
var window: NSWindow!
func front() -> String { "\(NSWorkspace.shared.frontmostApplication?.localizedName ?? "?"), active \(app.isActive), key \(window?.isKeyWindow ?? false)" }
final class Delegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ n: Notification) {
        app.setActivationPolicy(policy)
        app.activate(ignoringOtherApps: true)
        say("launched, in front \(front())")
        if extra == "child" { let p = Process(); p.executableURL = Bundle.main.executableURL; p.arguments = ["child"]; try? p.run(); p.waitUntilExit() }
        if extra != "quick" { Thread.sleep(forTimeInterval: 1) }
        window = NSWindow(contentRect: NSRect(x: 100, y: 200, width: 300, height: 150), styleMask: [.titled], backing: .buffered, defer: false)
        window.title = args.dropFirst().joined(separator: " ")
        say("before its window, in front \(front())")
        window.makeKeyAndOrderFront(nil); app.activate(ignoringOtherApps: true)
        app.setActivationPolicy(.regular)
        say("after its window, in front \(front())")
        if extra == "later" { DispatchQueue.main.async { app.activate(ignoringOtherApps: true); say("asked again") } }
        for t in [0.3, 1.0, 3.0] { DispatchQueue.main.asyncAfter(deadline: .now() + t) { say("\(t) s later, in front \(front())"); if t == 3 { exit(0) } } }
    }
}
let delegate = Delegate(); app.delegate = delegate
app.run()
