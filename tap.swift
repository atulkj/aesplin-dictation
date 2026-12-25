// Scratch: which double-taps of two modifier keys set off macOS's own Dictation,
// and what stops that.
import AppKit
import ApplicationServices

let file = CommandLine.arguments[1]
FileManager.default.createFile(atPath: file, contents: nil)
let out = FileHandle(forWritingAtPath: file)!
func say(_ s: String) { out.write((s + "\n").data(using: .utf8)!) }
func pause(_ s: Double) { RunLoop.current.run(until: Date().addingTimeInterval(s)) }

let names: [CGKeyCode: String] = [55: "Command", 56: "Shift", 58: "Option", 59: "Control", 63: "Fn"]
let flags: [CGKeyCode: CGEventFlags] = [55: .maskCommand, 56: .maskShift, 58: .maskAlternate, 59: .maskControl, 63: .maskSecondaryFn]
var held: CGEventFlags = []
func key(_ code: CGKeyCode, _ down: Bool) {
    if let f = flags[code] { if down { held.insert(f) } else { held.remove(f) } }
    let e = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down)
    e?.flags = held
    e?.post(tap: .cghidEventTap)
}
struct Seen: Hashable { let owner: String; let name: String; let layer: Int; let number: Int }
func windows() -> Set<Seen> {
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
    return Set(list.map { Seen(owner: $0[kCGWindowOwnerName as String] as? String ?? "?", name: $0[kCGWindowName as String] as? String ?? "", layer: $0[kCGWindowLayer as String] as? Int ?? 0, number: $0[kCGWindowNumber as String] as? Int ?? 0) })
}
/// What is posted while both keys are down, to spoil the double-tap.
let spoilers: [(String, () -> Void)] = [
    ("nothing", {}),
    ("key 255", { for d in [true, false] { let e = CGEvent(keyboardEventSource: nil, virtualKey: 255, keyDown: d); e?.flags = held; e?.post(tap: .cghidEventTap) } }),
    ("mouse moved in place", {
        let at = CGEvent(source: nil)?.location ?? .zero
        let e = CGEvent(mouseEventSource: nil, mouseType: .mouseMoved, mouseCursorPosition: at, mouseButton: .left); e?.flags = held; e?.post(tap: .cghidEventTap)
    }),
    ("scroll by nothing", { let e = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1, wheel1: 0, wheel2: 0, wheel3: 0); e?.flags = held; e?.post(tap: .cghidEventTap) }),
    ("Shift tapped", { key(56, true); pause(0.003); key(56, false) }),
]
func doubleTap(_ down: [CGKeyCode], _ up: [CGKeyCode], gap: Double, _ spoil: () -> Void) -> String {
    let before = windows()
    for _ in 0..<2 {
        for k in down { key(k, true); pause(gap) }
        spoil(); pause(0.06)
        for k in up { key(k, false); pause(gap) }
        pause(0.09)
    }
    pause(1.3)
    let new = windows().subtracting(before)
    let summary = new.map { "\($0.owner) \"\($0.name)\" layer \($0.layer)" }.sorted().joined(separator: ", ")
    // Away with it, for the next.
    if !new.isEmpty {
        key(53, true); key(53, false); pause(0.7)
        for owner in Set(new.map(\.owner)) where !["Dock", "Window Server", "Finder", "Control Center"].contains(owner) && !windows().subtracting(before).isEmpty {
            let p = Process(); p.executableURL = URL(fileURLWithPath: "/usr/bin/killall"); p.arguments = [owner]; try? p.run(); p.waitUntilExit()
        }
        pause(0.5)
    }
    return summary.isEmpty ? "nothing opened" : "OPENED \(summary)"
}
func title(_ ks: [CGKeyCode]) -> String { ks.map { names[$0]! }.joined(separator: "+") }
say("trusted \(AXIsProcessTrusted())")
let a: CGKeyCode = 59, b: CGKeyCode = 55, o: CGKeyCode = 58, s: CGKeyCode = 56, f: CGKeyCode = 63
for only in CommandLine.arguments.dropFirst(2) {
    switch only {
    case "alone":
        for k in [a, b, o, s, f] { say("\(title([k])) alone: \(doubleTap([k], [k], gap: 0.004, {}))") }
    case "pairs":
        for (x, y) in [(a, b), (o, b), (a, o), (a, s), (s, b), (o, s)] {
            say("down \(title([x, y])), up \(title([y, x])): \(doubleTap([x, y], [y, x], gap: 0.02, {}))")
            say("down \(title([y, x])), up \(title([x, y])): \(doubleTap([y, x], [x, y], gap: 0.02, {}))")
        }
    case "together":
        for gap in [0.001, 0.008] { say("down \(title([a, b])), up \(title([b, a])), \(gap) s apart: \(doubleTap([a, b], [b, a], gap: gap, {}))") }
    case "spoil":
        for (name, spoil) in spoilers { say("Control first, with \(name): \(doubleTap([a, b], [b, a], gap: 0.02, spoil))") }
    default: break
    }
}
