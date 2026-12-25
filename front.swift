// Is asking macOS which app is in front safe from several threads at once?
// Scratch code, never shipped.
import AppKit

setvbuf(stdout, nil, _IOLBF, 0)
var asked = [Int](repeating: 0, count: 8)
var seen = Set<String>()
let lock = NSLock()
for number in 0..<4 {
    Thread.detachNewThread {
        while true {
            autoreleasepool {
                let app = NSWorkspace.shared.frontmostApplication
                let name = "\(app?.processIdentifier ?? 0) \(app?.bundleIdentifier ?? "-")"
                lock.lock(); seen.insert(name); lock.unlock()
            }
            asked[number] += 1
            usleep(500)
        }
    }
}
let app = NSApplication.shared
app.setActivationPolicy(.regular)
var turn = 0
Timer.scheduledTimer(withTimeInterval: 0.25, repeats: true) { _ in
    turn += 1
    let apps = ["com.apple.finder", "com.apple.TextEdit"].flatMap { NSRunningApplication.runningApplications(withBundleIdentifier: $0) }
    if turn % 3 == 2 { app.activate(ignoringOtherApps: true) } else if !apps.isEmpty { apps[turn % apps.count].activate(options: [.activateIgnoringOtherApps]) }
    _ = NSWorkspace.shared.frontmostApplication?.localizedName
}
DispatchQueue.main.asyncAfter(deadline: .now() + 60) {
    print("no crash: \(turn) turns, asked \(asked.reduce(0, +)) times, saw \(seen.sorted())"); exit(0)
}
app.run()
