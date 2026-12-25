// Scratch: presses things in other apps' windows, as a person would.
//   hands out.txt press APP LABEL | switch LABEL | list APP | type TEXT
import AppKit
import ApplicationServices

let args = Array(CommandLine.arguments.dropFirst())
FileManager.default.createFile(atPath: args[0], contents: nil)
let out = FileHandle(forWritingAtPath: args[0])!
func say(_ s: String) { out.write((s + "\n").data(using: .utf8)!) }
func get(_ e: AXUIElement, _ name: String) -> AnyObject? {
    var value: CFTypeRef?
    return AXUIElementCopyAttributeValue(e, name as CFString, &value) == .success ? value : nil
}
func kids(_ e: AXUIElement) -> [AXUIElement] { get(e, "AXChildren") as? [AXUIElement] ?? [] }
func all(_ e: AXUIElement, _ depth: Int = 0) -> [AXUIElement] { depth > 40 ? [e] : [e] + kids(e).flatMap { all($0, depth + 1) } }
func role(_ e: AXUIElement) -> String { get(e, "AXRole") as? String ?? "?" }
func label(_ e: AXUIElement) -> String {
    ["AXTitle", "AXDescription", "AXValue", "AXIdentifier"].compactMap { name in
        get(e, name).flatMap { v in (v as? String).map { $0.isEmpty ? "" : $0 } ?? (v as? NSNumber).map { "=\($0)" } }
    }.filter { !$0.isEmpty }.joined(separator: " / ")
}
func app(_ name: String) -> AXUIElement? {
    NSWorkspace.shared.runningApplications.first { $0.localizedName == name || $0.bundleIdentifier == name || $0.executableURL?.lastPathComponent == name }
        .map { AXUIElementCreateApplication($0.processIdentifier) }
}
func wait<T>(_ seconds: Double, _ find: () -> T?) -> T? {
    let end = Date().addingTimeInterval(seconds)
    while Date() < end { if let found = find() { return found }; RunLoop.current.run(until: Date().addingTimeInterval(0.1)) }
    return nil
}
func tap(_ code: CGKeyCode, _ character: Character? = nil) {
    for down in [true, false] {
        let e = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down)
        if let c = character { var u = Array(String(c).utf16); e?.keyboardSetUnicodeString(stringLength: u.count, unicodeString: &u) }
        e?.post(tap: .cghidEventTap); usleep(15000)
    }
}
switch args[1] {
case "press":
    let found = wait(8) { app(args[2]).flatMap { all($0).first { ["AXButton", "AXMenuItem"].contains(role($0)) && label($0).hasPrefix(args[3]) } } }
    say(found.map { "pressed \(label($0)): \(AXUIElementPerformAction($0, "AXPress" as CFString).rawValue)" } ?? "no \(args[3]) in \(args[2])")
case "switch":
    // The switch in the row that names the app.
    let found = wait(8) { () -> AXUIElement? in
        guard let settings = app("com.apple.systempreferences") else { return nil }
        return all(settings).first { ["AXSwitch", "AXCheckBox"].contains(role($0)) && (label($0).contains(args[2]) || (get($0, "AXParent").map { p in all(p as! AXUIElement).contains { role($0) == "AXStaticText" && label($0).contains(args[2]) } } ?? false)) }
    }
    if let s = found {
        say("switch \(role(s)) \(label(s)) before \(get(s, "AXValue").map { "\($0)" } ?? "?")")
        say("pressed: \(AXUIElementPerformAction(s, "AXPress" as CFString).rawValue)")
        _ = wait(1.5) { () -> Bool? in nil }
        say("switch after \(get(s, "AXValue").map { "\($0)" } ?? "?")")
    } else { say("no switch for \(args[2])") }
case "sign":
    // The password question, whose box has the keyboard: another administrator's
    // name and password, both made up for this machine by the workflow.
    func press(_ code: CGKeyCode, _ flags: CGEventFlags = []) {
        for down in [true, false] {
            let e = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down)
            e?.flags = flags; e?.post(tap: .cghidEventTap)
        }
        _ = wait(0.15) { () -> Bool? in nil }
    }
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
    for w in list {
        guard let b = w[kCGWindowBounds as String] as? NSDictionary, let r = CGRect(dictionaryRepresentation: b as CFDictionary), (250...270).contains(r.width), (300...420).contains(r.height) else { continue }
        say("question \(w[kCGWindowOwnerName as String] ?? "?") \(r)")
        guard args[2] != "-" else { break }
        // The name is above the password, which has the keyboard.
        for share in [0.6, 0.56] {
            let at = CGPoint(x: r.midX, y: r.minY + r.height * share)
            for kind in [CGEventType.mouseMoved, .leftMouseDown, .leftMouseUp] { CGEvent(mouseEventSource: nil, mouseType: kind, mouseCursorPosition: at, mouseButton: .left)?.post(tap: .cghidEventTap); _ = wait(0.05) { () -> Bool? in nil } }
            break
        }
        press(0, .maskCommand)
        for c in args[2] { tap(0, c) }
        press(48)
        break
    }
    press(0, .maskCommand)
    for c in args[3] { tap(0, c) }
    _ = wait(0.3) { () -> Bool? in nil }
    if args.count > 4 { say("filled in"); break }
    press(36)
    say("signed")
case "list":
    guard let a = wait(5, { app(args[2]) }) else { say("no \(args[2])"); break }
    for e in all(a) where !["AXMenuItem", "AXMenu", "AXMenuBarItem", "AXGroup", "AXScrollArea", "AXSplitGroup"].contains(role(e)) {
        let l = label(e); if !l.isEmpty { say("\(role(e)) \(l.prefix(110))") }
    }
case "type":
    for c in args[2] { tap(0, c) }
    tap(36)
    say("typed")
default: break
}
for a in NSWorkspace.shared.runningApplications where a.activationPolicy != .prohibited || (a.localizedName ?? "").contains("Agent") || (a.localizedName ?? "").contains("Auth") {
    say("running \(a.localizedName ?? "?") \(a.bundleIdentifier ?? "?")\(a.isActive ? " (in front)" : "")")
}
