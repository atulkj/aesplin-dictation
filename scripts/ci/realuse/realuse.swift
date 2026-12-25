// Uses Aesplin as a doctor would: puts the cursor in a real app, holds the real
// shortcut, speaks into the (virtual) microphone, lets go, and reads what the app
// then holds. It knows nothing of Aesplin's insides.
//   realuse folder scenario...
import AppKit
import ApplicationServices
import Carbon

setvbuf(stdout, nil, _IOLBF, 0)
let folder = CommandLine.arguments[1]
let scenarios = Array(CommandLine.arguments.dropFirst(2))
let start = Date()

func line(_ kind: String, _ name: String, _ detail: String) {
    let text = "\(kind) | \(name) | \(detail.replacingOccurrences(of: "\n", with: "\\n")) [at \(String(format: "%.1f", Date().timeIntervalSince(start))) s]"
    print(text)
    if let file = FileHandle(forWritingAtPath: folder + "/results.txt") {
        file.seekToEndOfFile(); file.write((text + "\n").data(using: .utf8)!); file.closeFile()
    }
}
func report(_ ok: Bool, _ name: String, _ detail: String) { line(ok ? "PASS" : "FAIL", name, detail) }
func info(_ name: String, _ detail: String) { line("INFO", name, detail) }
/// Lets AppKit catch up too, or it keeps saying what was true at the start.
func pause(_ seconds: Double) { RunLoop.current.run(until: Date().addingTimeInterval(seconds)) }
@discardableResult
func wait(_ seconds: Double, _ ready: () -> Bool) -> Double? {
    let from = Date()
    while !ready() {
        if Date().timeIntervalSince(from) > seconds { return nil }
        pause(0.005)
    }
    return Date().timeIntervalSince(from)
}
func ms(_ seconds: Double?) -> String { seconds.map { "\(Int($0 * 1000)) ms" } ?? "never" }
@discardableResult
func run(_ program: String, _ arguments: [String], wait: Bool = true) -> Process {
    let process = Process()
    process.executableURL = URL(fileURLWithPath: program)
    process.arguments = arguments
    try? process.run()
    if wait { process.waitUntilExit() }
    return process
}
func output(_ program: String, _ arguments: [String]) -> String {
    let process = Process(), pipe = Pipe()
    process.executableURL = URL(fileURLWithPath: program)
    process.arguments = arguments
    process.standardOutput = pipe
    try? process.run()
    let data = pipe.fileHandleForReading.readDataToEndOfFile()
    process.waitUntilExit()
    return String(decoding: data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
}
/// A picture, taken by run.sh: macOS asks a person about an app that looks at the
/// screen by itself. One file for each screen.
func shot(_ name: String) { asked("shot", name) }
/// Has run.sh do something, and waits until it did.
func asked(_ what: String, _ detail: String = "") {
    let request = folder + "/" + what + ".req"
    try? detail.write(toFile: request, atomically: true, encoding: .utf8)
    wait(6) { !FileManager.default.fileExists(atPath: request) }
}

// --- Reading other apps ---------------------------------------------------------
func get(_ e: AXUIElement, _ name: String) -> AnyObject? {
    var value: CFTypeRef?
    return AXUIElementCopyAttributeValue(e, name as CFString, &value) == .success ? value : nil
}
func front() -> NSRunningApplication? { NSWorkspace.shared.frontmostApplication }
func focused() -> AXUIElement? {
    guard let app = front() else { return nil }
    let element = AXUIElementCreateApplication(app.processIdentifier)
    guard let box = get(element, "AXFocusedUIElement") else { _ = get(element, "AXRole"); return nil }
    return (box as! AXUIElement)
}
/// What the box holds. A web page keeps a last space as one that doesn't break.
func text() -> String {
    (focused().flatMap { get($0, "AXValue") as? String } ?? "").replacingOccurrences(of: "\u{a0}", with: " ")
}
func cursorAtEnd() {
    guard let box = focused() else { return }
    var range = CFRange(location: (text() as NSString).length, length: 0)
    AXUIElementSetAttributeValue(box, "AXSelectedTextRange" as CFString, AXValueCreate(.cfRange, &range)!)
}
func elements(_ e: AXUIElement, _ depth: Int = 0) -> [AXUIElement] {
    guard depth < 40, let children = get(e, "AXChildren") as? [AXUIElement] else { return [e] }
    return [e] + children.flatMap { elements($0, depth + 1) }
}
func aesplin() -> AXUIElement? {
    NSRunningApplication.runningApplications(withBundleIdentifier: "com.aesplin.dictation").first
        .map { AXUIElementCreateApplication($0.processIdentifier) }
}
func label(_ e: AXUIElement) -> String {
    for name in ["AXTitle", "AXDescription", "AXValue"] {
        if let text = get(e, name) as? String, !text.isEmpty { return text }
    }
    return (get(e, "AXChildren") as? [AXUIElement])?.map(label).filter { !$0.isEmpty }.joined(separator: " ") ?? ""
}
/// Aesplin's windows on screen, by their size, since macOS gives other apps'
/// window titles only to an app that may record the screen.
func windows() -> [String: CGRect] {
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
    let ours = NSRunningApplication.runningApplications(withBundleIdentifier: "com.aesplin.dictation").first?.processIdentifier
    var found: [String: CGRect] = [:]
    for window in list where window[kCGWindowOwnerPID as String] as? pid_t == ours && ours != nil {
        guard let bounds = window[kCGWindowBounds as String] as? NSDictionary,
            let rect = CGRect(dictionaryRepresentation: bounds as CFDictionary) else { continue }
        switch (rect.width, rect.height) {
        case (..<30, ..<30): found["dot"] = rect
        case (60..<100, 40..<70): found["microphone"] = rect
        case (500..., 400...): found["main"] = rect
        default: found["other \(Int(rect.width))x\(Int(rect.height))"] = rect
        }
    }
    return found
}
func dot() -> CGRect? { windows()["dot"] }
/// Whether a menu of Aesplin's is open: its window is on the layer for those.
func menuOpen() -> Bool {
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
    let ours = running()
    return list.contains {
        $0[kCGWindowLayer as String] as? Int == 101 && ours.contains($0[kCGWindowOwnerPID as String] as? pid_t ?? 0)
    }
}

/// Where the text cursor is: right of the character before it. Not known in an
/// empty box, or after a line break.
func cursor() -> CGRect? {
    guard let box = focused(), let selected = get(box, "AXSelectedTextRange") else { return nil }
    var range = CFRange()
    AXValueGetValue(selected as! AXValue, .cfRange, &range)
    guard range.location > 0, !text().hasSuffix("\n") else { return nil }
    range = CFRange(location: range.location - 1, length: 1)
    var bounds: CFTypeRef?
    AXUIElementCopyParameterizedAttributeValue(box, "AXBoundsForRange" as CFString, AXValueCreate(.cfRange, &range)!, &bounds)
    guard let found = bounds else { return nil }
    var rect = CGRect.zero
    AXValueGetValue(found as! AXValue, .cgRect, &rect)
    return rect.height > 0 ? CGRect(x: rect.maxX, y: rect.minY, width: 0, height: rect.height) : nil
}

// --- Windows and questions, by their words ----------------------------------------
func processes(_ name: String) -> [AXUIElement] {
    NSWorkspace.shared.runningApplications
        .filter { $0.localizedName == name || $0.bundleIdentifier == name || $0.executableURL?.lastPathComponent == name }
        .map { AXUIElementCreateApplication($0.processIdentifier) }
}
/// The first thing of that kind in a program that `fits`, looked for that long.
func find(_ program: String, _ kinds: [String], _ seconds: Double = 8, _ fits: (AXUIElement) -> Bool) -> AXUIElement? {
    var found: AXUIElement?
    wait(seconds) {
        found = processes(program).lazy.flatMap { elements($0) }.first { kinds.contains(get($0, "AXRole") as? String ?? "") && fits($0) }
        return found != nil
    }
    return found
}
func push(_ e: AXUIElement?) -> Bool { e.map { AXUIElementPerformAction($0, "AXPress" as CFString) == .success } ?? false }
let us = "com.aesplin.dictation"
func own(_ words: String, _ seconds: Double = 8) -> AXUIElement? {
    find(us, ["AXButton", "AXRadioButton", "AXCheckBox", "AXTab"], seconds) { label($0) == words }
}
/// All that Aesplin's main window says.
func says() -> String {
    processes(us).flatMap { elements($0) }.filter { get($0, "AXRole") as? String == "AXStaticText" }.map(label).joined(separator: " ")
}
func on(_ e: AXUIElement?) -> Bool { e.flatMap { get($0, "AXEnabled") as? Bool } ?? false }
/// Turns Aesplin on in System Settings, from the question that macOS asked.
func turnOnTyping(_ picture: String) -> String {
    let question = find("universalAccessAuthWarn", ["AXButton"], 8) { label($0) == "Open System Settings" }
    shot(picture + "-question")
    guard push(question) else { return "macOS asked nothing" }
    let toggle = find("com.apple.systempreferences", ["AXCheckBox", "AXSwitch"], 12) { (get($0, "AXIdentifier") as? String ?? "").hasPrefix("Aesplin Dictation") }
    pause(1); shot(picture + "-settings")
    guard let found = toggle else { return "no switch for Aesplin in System Settings" }
    let before = get(found, "AXValue") as? Int ?? -1
    _ = push(found); pause(1); shot(picture + "-switched")
    // macOS wants a person's password now, which this machine's user hasn't got.
    // Away with that, and the entry that macOS made is switched on underneath.
    key(53, true); key(53, false); pause(0.5)
    asked("allow")
    return "the switch was \(before)"
}

// --- Hands ------------------------------------------------------------------------
var held: CGEventFlags = []
let flags: [CGKeyCode: CGEventFlags] = [55: .maskCommand, 56: .maskShift, 58: .maskAlternate, 59: .maskControl]
func key(_ code: CGKeyCode, _ down: Bool) {
    if let flag = flags[code] { if down { held.insert(flag) } else { held.remove(flag) } }
    let event = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down)
    event?.flags = held
    event?.post(tap: .cghidEventTap)
    pause(0.02)
}
let medical: [CGKeyCode] = [59, 55], everyday: [CGKeyCode] = [58, 55]
func press(_ keys: [CGKeyCode]) { keys.forEach { key($0, true) } }
func letGo(_ keys: [CGKeyCode]) { keys.reversed().forEach { key($0, false) } }
/// Plays a clip into the microphone. As the default output it goes to BlackHole,
/// which is the default microphone too.
func speak(_ clip: String) { run("/usr/bin/afplay", ["\(folder)/speech/\(clip).wav"]) }
func clipboard(_ text: String) {
    NSPasteboard.general.clearContents()
    NSPasteboard.general.setString(text, forType: .string)
}

// --- One dictation --------------------------------------------------------------------
struct Dictation { var text = ""; var after: Double?; var dotSeen: CGRect?; var cursor: CGRect? }
/// Holds the shortcut, says the clip, lets go, and waits for the box to change.
func dictate(_ clip: String, _ keys: [CGKeyCode], picture: String? = nil, doubleTap: Bool = false) -> Dictation {
    var result = Dictation()
    let before = text()
    result.cursor = cursor()
    clipboard("what was copied before")
    if doubleTap {
        for _ in 0..<2 { press(keys); pause(0.05); letGo(keys); pause(0.08) }
    } else {
        press(keys)
    }
    pause(0.6)
    speak(clip)
    result.dotSeen = dot()
    if let picture = picture { shot(picture) }
    pause(0.15)
    if doubleTap { press(keys); pause(0.05) }
    letGo(keys)
    result.after = wait(20) { text() != before }
    // Direct goes one key at a time: until nothing more comes.
    var last = text(), still = Date()
    wait(20) {
        let now = text()
        if now != last { last = now; still = Date() }
        return Date().timeIntervalSince(still) > 0.8
    }
    result.text = last
    return result
}
/// The question that macOS's own Dictation asks when it is called for.
func macDictation() -> String? {
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
    let owners = Set(list.compactMap { $0[kCGWindowOwnerName as String] as? String })
    return owners.first { $0.contains("Dictation") && !$0.contains("Aesplin") || $0.contains("Siri") || $0.contains("DictationIM") }
}
func check(_ name: String, _ d: Dictation, _ expected: (String) -> Bool) {
    let copied = NSPasteboard.general.string(forType: .string) ?? ""
    report(expected(d.text), name, "text \(d.text.debugDescription), \(ms(d.after)) after letting go; dot \(d.dotSeen.map { "\($0)" } ?? "none"); front \(front()?.localizedName ?? "?")")
    if copied != "what was copied before" { report(false, name + ": the clipboard is given back", copied.debugDescription) }
    if let at = d.cursor {
        let beside = d.dotSeen.map { abs($0.midX - at.minX) < 26 && $0.midY > at.minY - 12 && $0.midY < at.maxY + 12 } ?? false
        report(beside, name + ": the dot is beside the cursor", "cursor \(at), dot \(d.dotSeen.map { "\($0)" } ?? "none")")
    }
}
let page = { (name: String) in "file://" + folder + "/pages/" + name.replacingOccurrences(of: "#", with: ".html#") + (name.contains("#") ? "" : ".html") }
func openPage(_ app: String, _ name: String) {
    run("/usr/bin/open", ["-a", app, page(name)], wait: false)
    wait(15) { front()?.localizedName == app && focused().flatMap { get($0, "AXRole") as? String } == "AXTextArea" }
    pause(1)
}
func quit(_ app: String) { run("/usr/bin/pkill", ["-x", app]); pause(1) }
func openText(_ content: String) {
    let file = folder + "/note-\(Int.random(in: 1000...9999)).txt"
    try? content.write(toFile: file, atomically: true, encoding: .utf8)
    run("/usr/bin/open", ["-a", "TextEdit", file], wait: false)
    wait(15) { front()?.localizedName == "TextEdit" && text() == content }
    pause(0.5)
    cursorAtEnd()
    pause(0.2)
}
let seenFor = { (text: String) in text == "Seen for the chest pain is typical. " }

func button(_ what: String) {
    if let file = FileHandle(forWritingAtPath: folder + "/vhid.txt") {
        file.seekToEndOfFile(); file.write((what + "\n").data(using: .utf8)!); file.closeFile()
    }
}

func mouse(_ kind: CGEventType, _ at: CGPoint, _ button: CGMouseButton = .left) {
    CGEvent(mouseEventSource: nil, mouseType: kind, mouseCursorPosition: at, mouseButton: button)?.post(tap: .cghidEventTap)
    pause(0.02)
}
/// The middle of something on screen.
func middle(_ e: AXUIElement) -> CGPoint? {
    guard let position = get(e, "AXPosition"), let size = get(e, "AXSize") else { return nil }
    var at = CGPoint.zero, sides = CGSize.zero
    AXValueGetValue(position as! AXValue, .cgPoint, &at)
    AXValueGetValue(size as! AXValue, .cgSize, &sides)
    return CGPoint(x: at.x + sides.width / 2, y: at.y + sides.height / 2)
}
/// The end of Aesplin's own log.
func lastLines(_ count: Int) -> String {
    let log = NSHomeDirectory() + "/Library/Logs/com.aesplin.dictation/aesplin.log"
    let all = (try? String(contentsOfFile: log, encoding: .utf8)) ?? "no log"
    return all.split(separator: "\n").suffix(count).joined(separator: "\n")
}
func running() -> [pid_t] { NSRunningApplication.runningApplications(withBundleIdentifier: us).map(\.processIdentifier) }

let all: [(String, () -> Void)] = [
    // The floating microphone, used with the mouse.
    ("mouse", {
        openText("Seen for")
        guard let there = windows()["microphone"] else { report(false, "mouse: the floating microphone", "not on screen"); return }
        let round = CGPoint(x: there.minX + 46, y: there.midY), grip = CGPoint(x: there.minX + 13, y: there.midY)
        var before = text()
        mouse(.mouseMoved, round); mouse(.leftMouseDown, round); pause(0.6); speak("pain"); shot("mouse-held"); pause(0.15); mouse(.leftMouseUp, round)
        var after = wait(20) { text() != before }
        pause(0.8)
        report(seenFor(text()) && front()?.localizedName == "TextEdit", "mouse: held on the microphone", "text \(text().debugDescription), \(ms(after)) after letting go; front \(front()?.localizedName ?? "?")")
        openText("Seen for"); before = text()
        mouse(.leftMouseDown, round); pause(0.06); mouse(.leftMouseUp, round); pause(0.6); speak("pain"); pause(0.3)
        mouse(.leftMouseDown, round); pause(0.06); mouse(.leftMouseUp, round)
        after = wait(20) { text() != before }
        pause(0.8)
        report(seenFor(text()), "mouse: clicked to start and to stop", "text \(text().debugDescription), \(ms(after)) after the second click")
        mouse(.mouseMoved, grip); mouse(.leftMouseDown, grip); pause(0.1)
        for step in 1...20 { mouse(.leftMouseDragged, CGPoint(x: grip.x - Double(step) * 10, y: grip.y - Double(step) * 8)) }
        mouse(.leftMouseUp, CGPoint(x: grip.x - 200, y: grip.y - 160)); pause(1.2)
        let moved = windows()["microphone"] ?? .zero
        report(abs(moved.minX - there.minX + 200) < 12 && abs(moved.minY - there.minY + 160) < 12, "mouse: dragged by its grip", "from \(there) to \(moved)")
        shot("mouse-dragged")
        // The menu is opened just before the text is ready.
        openText("Seen for"); before = text()
        let there2 = CGPoint(x: moved.minX + 13, y: moved.midY)
        press(medical); pause(0.6); speak("pain"); pause(0.15); letGo(medical)
        let letGoAt = Date()
        mouse(.mouseMoved, there2, .right); mouse(.rightMouseDown, there2, .right); mouse(.rightMouseUp, there2, .right)
        let opened = wait(1) { menuOpen() }
        let early = text() == before
        shot("mouse-menu-while-writing")
        after = wait(12) { text() != before }.map { _ in Date().timeIntervalSince(letGoAt) }
        pause(0.8)
        report(seenFor(text()) && !menuOpen(), "mouse: a menu is open when the text is ready", "menu after \(ms(opened)), before the text \(early); text \(text().debugDescription), \(ms(after)) after letting go; menu open now \(menuOpen())")
        if menuOpen() { key(53, true); key(53, false); pause(1); info("once the menu is closed", text().debugDescription) }
        // Quit from the menu, as a doctor would, and open again.
        mouse(.mouseMoved, CGPoint(x: moved.minX + 13, y: moved.midY), .right)
        mouse(.rightMouseDown, CGPoint(x: moved.minX + 13, y: moved.midY), .right); mouse(.rightMouseUp, CGPoint(x: moved.minX + 13, y: moved.midY), .right)
        pause(0.8); shot("mouse-menu")
        let leave = find(us, ["AXMenuItem"], 3) { label($0) == "Quit" }.flatMap(middle)
        if let at = leave { mouse(.mouseMoved, at); pause(0.2); mouse(.leftMouseDown, at); pause(0.06); mouse(.leftMouseUp, at) }
        let gone = wait(8) { running().isEmpty }
        report(gone != nil, "mouse: Quit in its menu", "at \(leave.map { "\($0)" } ?? "no such item"), gone after \(ms(gone))")
        if gone == nil { info("its log", lastLines(12)); key(53, true); key(53, false); quit("aesplin") }
        run("/usr/bin/open", ["-a", "Aesplin Dictation", "--args", "--start-hidden"], wait: false)
        wait(20) { windows()["microphone"] != nil }
        pause(4)
        let again = windows()["microphone"] ?? .zero
        report(again.origin == moved.origin, "mouse: opened again, the microphone is where it was left", "\(again)")
        openText("Seen for")
        check("mouse: and dictates", dictate("pain", medical), seenFor)
    }),
    // A Mac mini has no microphone of its own.
    ("nomicrophone", {
        openText("Seen for")
        press(medical); pause(1.5); letGo(medical); pause(1)
        shot("nomicrophone")
        report(says().contains("No microphone found"), "no microphone: the card says so", windows().keys.sorted().joined(separator: ", "))
        report(text() == "Seen for", "no microphone: nothing typed", text().debugDescription)
        run("/usr/bin/open", ["-a", "Aesplin Dictation"], wait: false)
        wait(10) { windows()["main"] != nil }
        pause(1); shot("nomicrophone-window")
        info("its window", says())
    }),
    // Opened a second time while it runs in the menu bar.
    ("again", {
        let before = running()
        run("/usr/bin/open", ["-n", "-a", "Aesplin Dictation"], wait: false)
        let opened = wait(10) { windows()["main"] != nil }
        pause(1.5); shot("again")
        report(before == running() && opened != nil && front()?.bundleIdentifier == us, "opened again: still one, with its window in front", "\(before) then \(running()), \(ms(opened)), front \(front()?.localizedName ?? "?")")
        // Its window closed with the red button, as a doctor would.
        let close = find(us, ["AXButton"], 3) { get($0, "AXSubrole") as? String == "AXCloseButton" }
        _ = push(close)
        let closed = wait(5) { windows()["main"] == nil }
        pause(1)
        let dock = running().first.flatMap { NSRunningApplication(processIdentifier: $0) }?.activationPolicy == .regular
        report(closed != nil && !dock && windows()["microphone"] != nil && front()?.bundleIdentifier != us, "its window closed: it stays in the menu bar", "after \(ms(closed)), icon in the Dock \(dock), windows \(windows().keys.sorted()), front \(front()?.localizedName ?? "?")")
        openText("Seen for")
        check("its window closed: dictates", dictate("pain", medical), seenFor)
    }),
    // Started by macOS at log-in, with the event that it does that with, since
    // this machine can't log out. Then opened by the doctor.
    ("login", {
        let app = URL(fileURLWithPath: "/Applications/Aesplin Dictation.app")
        quit("aesplin")
        // As Settings leave it once "Start when I log in" is on.
        let store = NSHomeDirectory() + "/Library/Application Support/com.aesplin.dictation/settings_store.json"
        if let settings = try? String(contentsOfFile: store, encoding: .utf8) {
            try? settings.replacingOccurrences(of: "\"autostart_enabled\": false", with: "\"autostart_enabled\": true")
                .write(toFile: store, atomically: true, encoding: .utf8)
        }
        openText("Seen for")
        let code = { (letters: String) in letters.utf8.reduce(OSType(0)) { $0 << 8 | OSType($1) } }
        let event = NSAppleEventDescriptor(eventClass: code("aevt"), eventID: code("oapp"), targetDescriptor: nil, returnID: -1, transactionID: 0)
        event.setParam(NSAppleEventDescriptor(enumCode: code("lgit")), forKeyword: code("prdt"))
        let how = NSWorkspace.OpenConfiguration()
        how.appleEvent = event; how.activates = false
        NSWorkspace.shared.openApplication(at: app, configuration: how)
        var fronts: [String] = []
        let ready = wait(20) {
            let name = front()?.localizedName ?? "?"
            if fronts.last != name { fronts.append(name) }
            return windows()["microphone"] != nil
        }
        pause(4); shot("login")
        let icon = running().first.flatMap { NSRunningApplication(processIdentifier: $0) }?.activationPolicy == .regular
        report(ready != nil && windows()["main"] == nil && !icon, "started at log-in: waits in the menu bar", "microphone after \(ms(ready)), windows \(windows().keys.sorted()), icon in the Dock \(icon)")
        report(front()?.localizedName == "TextEdit", "started at log-in: the app in front stays there", "in front \(fronts), then \(front()?.localizedName ?? "?")")
        openText("Seen for")
        check("started at log-in: dictates", dictate("pain", medical), seenFor)
        quit("aesplin")
        run("/usr/bin/open", ["-a", app.path], wait: false)
        let opened = wait(20) { windows()["main"] != nil }
        pause(3); shot("login-opened")
        let dock = running().first.flatMap { NSRunningApplication(processIdentifier: $0) }?.activationPolicy == .regular
        report(opened != nil && dock && front()?.bundleIdentifier == us, "opened by the doctor: its window is in front", "after \(ms(opened)), icon in the Dock \(dock), front \(front()?.localizedName ?? "?")")
        info("log-in item", output("/usr/bin/sudo", ["-n", "/usr/bin/sfltool", "dumpbtm"]).components(separatedBy: "\n").filter { $0.contains("esplin") }.map { $0.trimmingCharacters(in: .whitespaces) }.joined(separator: "; "))
        info("its log", (try? String(contentsOfFile: NSHomeDirectory() + "/Library/Logs/com.aesplin.dictation/aesplin.log", encoding: .utf8))?.split(separator: "\n").filter { $0.contains("login item") || $0.contains("hidden") }.joined(separator: "\n") ?? "none")
    }),
    // Left alone for a while, as between patients. macOS slows down what it
    // takes for an idle app.
    ("idle", {
        openText("Seen for")
        let quick = { () -> Double? in
            press(medical); let shown = wait(4) { dot() != nil }; pause(0.3); letGo(medical); pause(2.5); return shown
        }
        let usual = [quick(), quick(), quick()]
        pause(200)
        let after = [quick(), quick()]
        info("what idling costs", "processor % / kilobytes: " + output("/bin/ps", ["-o", "%cpu=,rss=", "-p", "\(running().first ?? 0)"]))
        report((after[0] ?? 9) < (usual[2] ?? 0) + 0.25, "idle for 200 s: as quick to start as before", "before \(usual.map(ms).joined(separator: ", ")); after \(after.map(ms).joined(separator: ", "))")
        check("idle for 200 s: dictates", dictate("pain", medical), seenFor)
    }),
    // The permission is taken back while Aesplin runs. A listener that isn't
    // allowed any more must not hold up what is typed.
    ("revoked", {
        openText("Seen for")
        check("before the permission is taken back", dictate("pain", medical), seenFor)
        let before = running()
        run("/usr/bin/tccutil", ["reset", "Accessibility", us])
        var slowest = 0.0, lost = 0, sent = 0
        while sent < 24, lost < 3 {
            let was = text()
            key(7, true); key(7, false); sent += 1
            if let took = wait(3, { text() != was }) { slowest = max(slowest, took) } else { lost += 1 }
            pause(0.3)
            if front()?.localizedName != "TextEdit" { break }
        }
        report(lost == 0 && slowest < 0.5, "permission taken back: keys still reach the app in front", "\(sent) sent, slowest \(ms(slowest)), \(lost) lost")
        let opened = wait(15) { says().contains("Let Aesplin Dictation type for you") }
        pause(1); shot("revoked")
        report(opened != nil, "permission taken back: its window opens and says so", "\(ms(opened)), \(before) then \(running())")
        _ = push(own("Allow typing"))
        let switched = turnOnTyping("revoked")
        let gone = wait(10) { !says().contains("Let Aesplin Dictation type for you") }
        quit("System Settings"); quit("universalAccessAuthWarn"); pause(1.5)
        openText("Seen for")
        check("permission given back: dictates", dictate("pain", medical), seenFor)
        info("permission given back", "\(switched), seen after \(ms(gone))")
    }),
    // The first run, as on a doctor's own Mac: nothing is allowed yet. The first
    // page is only looked at: agreeing to Google's terms is a person's to do, so
    // the tested copy opens at the second.
    ("setup", {
        let opened = wait(20) { windows()["main"] != nil }
        report(opened != nil, "setup: its window opens", ms(opened))
        pause(3)
        report(!on(own("Continue")), "setup: no going on before typing is allowed", "")
        shot("setup-2")
        report(push(own("Allow typing")), "setup: the button for the permission", "")
        let switched = turnOnTyping("setup")
        let allowed = wait(10) { says().contains("Allowed") }
        report(allowed != nil, "setup: it sees that typing is allowed", "\(switched); seen after \(ms(allowed))")
        quit("System Settings"); quit("universalAccessAuthWarn")
        run("/usr/bin/open", ["-a", "Aesplin Dictation"], wait: false); pause(1.5)
        shot("setup-2-done")
        report(on(own("Continue")) && push(own("Continue")), "setup: on to the last page", "")
        pause(2)
        _ = find(us, ["AXTextArea"]) { AXUIElementSetAttributeValue($0, "AXFocused" as CFString, kCFBooleanTrue) == .success }
        pause(0.5)
        check("setup: trying it out in its own box", dictate("note", medical, picture: "setup-3")) { $0.contains("ischemic changes.") }
        report(push(own("Finish")), "setup: Finish", "")
        let ready = wait(8) { says().contains("Ready to dictate") }
        pause(1); shot("setup-4")
        report(ready != nil, "setup: the main window is ready", ms(ready))
        let items = output("/usr/bin/sudo", ["-n", "/usr/bin/sfltool", "dumpbtm"])
        report(items.contains("Aesplin"), "setup: starts at log-in", items.components(separatedBy: "\n").filter { $0.contains("esplin") }.map { $0.trimmingCharacters(in: .whitespaces) }.joined(separator: "; "))
        openText("Seen for")
        check("setup: the first real dictation", dictate("pain", medical, picture: "setup-5"), seenFor)
    }),
    // As after an update, or at log-in on a Mac where the permission was taken away.
    ("notallowed", {
        let opened = wait(20) { windows()["main"] != nil }
        shot("notallowed")
        report(opened != nil && says().contains("Let Aesplin Dictation type for you"), "not allowed: the window opens by itself and says so", ms(opened))
        report(push(own("Allow typing")), "not allowed: its button", "")
        let switched = turnOnTyping("notallowed")
        let gone = wait(10) { !says().contains("Let Aesplin Dictation type for you") }
        report(gone != nil, "not allowed: it sees that typing is allowed", "\(switched); seen after \(ms(gone))")
        quit("System Settings"); quit("universalAccessAuthWarn")
        pause(1.5)
        openText("Seen for")
        check("not allowed, then allowed: dictates without a restart", dictate("pain", medical, picture: "notallowed-then"), seenFor)
    }),
    // A dictation microphone's record button: set up in Settings, then held.
    ("micbutton", {
        run("/usr/bin/open", ["-a", "Aesplin Dictation"], wait: false)
        wait(10) { windows()["main"] != nil }
        _ = push(own("Settings")); pause(1)
        let setUp = push(own("Set up"))
        let waiting = wait(5) { says().contains("Press and release the record button") }
        shot("micbutton-waiting")
        pause(1); button("press"); pause(0.3); button("release")
        let learned = wait(6) { says().contains("SpeechMike") }
        pause(0.5); shot("micbutton-learned")
        report(setUp && waiting != nil && learned != nil, "record button: it is learned", "learned after \(ms(learned))")
        openText("Seen for")
        let before = text()
        button("press"); pause(0.6); speak("pain"); let seen = dot(); pause(0.15); button("release")
        let after = wait(20) { text() != before }
        pause(0.8)
        report(seenFor(text()), "record button: held to dictate", "text \(text().debugDescription), \(ms(after)) after letting go; dot \(seen.map { "\($0)" } ?? "none")")
        // Beside a second program that has the microphone open, as Dragon might.
        button("unplug"); pause(1)
    }),
    // A second screen with two pixels to a point, as a MacBook's.
    ("sharp", {
        let screen = run("/tmp/display", [], wait: false)
        let there = wait(10) { NSScreen.screens.contains { $0.backingScaleFactor == 2 } }
        info("second screen", "\(ms(there)): " + NSScreen.screens.map { "\($0.localizedName) \($0.frame) at \($0.backingScaleFactor)x" }.joined(separator: "; "))
        openText("Seen for")
        if there != nil, let app = front(), let window = get(AXUIElementCreateApplication(app.processIdentifier), "AXFocusedWindow") {
            var at = CGPoint(x: 1024 + 300, y: 200)
            AXUIElementSetAttributeValue(window as! AXUIElement, "AXPosition" as CFString, AXValueCreate(.cgPoint, &at)!)
            pause(1)
            let d = dictate("pain", medical, picture: "sharp")
            check("second, sharper screen", d, seenFor)
        }
        screen.terminate(); pause(2)
    }),
    ("textedit", {
        openText("Seen for")
        check("TextEdit: mid-sentence", dictate("pain", medical, picture: "textedit"), seenFor)
        openText("")
        check("TextEdit: empty note", dictate("note", medical, picture: "textedit-empty")) {
            $0.lowercased().contains("ischemic changes.\n") && $0.contains("apixaban 5 mg twice daily.")
        }
        openText("FINDINGS: normal.\n\nIMPRESSION: normal.\n")
        check("TextEdit: at the end", dictate("pain", medical, picture: "textedit-end")) { $0.hasSuffix("normal.\nThe chest pain is typical. ") }
    }),
    ("handsfree", {
        openText("Seen for")
        let d = dictate("pain", medical, picture: "handsfree", doubleTap: true)
        let others = Set((CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []).compactMap { $0[kCGWindowOwnerName as String] as? String })
        info("on screen after a double-tap", others.sorted().joined(separator: ", "))
        check("double-tap: hands-free", d, seenFor)
        // One short tap does nothing.
        let before = text()
        press(medical); pause(0.05); letGo(medical); pause(3)
        report(text() == before && dot() == nil, "one short tap: nothing", "text \(text().debugDescription)")
    }),
    ("everyday", {
        openText("")
        check("Everyday Dictation", dictate("letter", everyday, picture: "everyday")) {
            $0.lowercased().contains("thank you for seeing") && !$0.lowercased().contains("comma") && !$0.lowercased().contains("period")
        }
    }),
    ("safari", {
        run("/usr/bin/open", ["-a", "Safari"], wait: false); pause(5)
        openPage("Safari", "text")
        check("Safari text box", dictate("pain", medical, picture: "safari"), seenFor)
        openPage("Safari", "rich")
        check("Safari rich text", dictate("pain", medical, picture: "safari-rich"), seenFor)
        quit("Safari")
    }),
    ("chrome", {
        run("/usr/bin/open", ["-a", "Google Chrome", "--args", "--no-first-run", "--no-default-browser-check", page("text")], wait: false)
        wait(20) { text() == "Seen for" }
        pause(1)
        check("Chrome text box, first dictation", dictate("pain", medical, picture: "chrome"), seenFor)
        openPage("Google Chrome", "text")
        check("Chrome text box, second dictation", dictate("pain", medical, picture: "chrome-second"), seenFor)
        openPage("Google Chrome", "rich")
        check("Chrome rich text", dictate("pain", medical, picture: "chrome-rich"), seenFor)
        // Chrome marks the whole paragraph then, so no dot is right and a wrong one isn't.
        openPage("Google Chrome", "rich#after")
        let after = dictate("pain", medical, picture: "chrome-rich-after")
        report(seenFor(after.text) && (after.dotSeen.map { $0.midX < 200 } ?? true), "Chrome rich text, cursor beside the paragraph", "text \(after.text.debugDescription), dot \(after.dotSeen.map { "\($0)" } ?? "none")")
        quit("Google Chrome")
    }),
    ("firefox", {
        run("/usr/bin/open", ["-a", "Firefox", "--args", "-profile", folder + "/firefox", page("two")], wait: false)
        // Only looked at from outside: asking Firefox anything would wake it.
        wait(25) { front()?.localizedName == "Firefox" }
        pause(6)
        // This page was there before anything asked Firefox to describe one, so it
        // doesn't say which box has the cursor, and the text isn't fitted to it.
        press(medical); pause(0.6); speak("pain"); shot("firefox"); pause(0.15); letGo(medical); pause(3)
        let boxes = processes("org.mozilla.firefox").flatMap { elements($0) }.filter { get($0, "AXRole") as? String == "AXTextArea" }.map { get($0, "AXValue") as? String ?? "" }
        report(boxes.contains { $0.lowercased().contains("the chest pain is typical.") }, "Firefox text box, first dictation", "boxes \(boxes)")
        key(48, true); key(48, false); pause(0.5)
        check("Firefox text box, next box on that page", dictate("pain", medical, picture: "firefox-next"), seenFor)
        openPage("Firefox", "text")
        check("Firefox text box, next page", dictate("pain", medical, picture: "firefox-second"), seenFor)
        openPage("Firefox", "rich")
        check("Firefox rich text", dictate("pain", medical, picture: "firefox-rich"), seenFor)
        quit("firefox")
    }),
    ("password", {
        openPage("Safari", "text")
        run("/usr/bin/open", ["-a", "Safari", page("password")], wait: false)
        wait(10) { focused().flatMap { get($0, "AXSubrole") as? String } == "AXSecureTextField" }
        pause(1)
        info("password box", "secure input \(IsSecureEventInputEnabled())")
        let before = text().count
        let d = dictate("pain", medical, picture: "password")
        report(d.text.count != before, "password box: the shortcut still works", "\(before) then \(d.text.count) characters, dot \(d.dotSeen.map { "\($0)" } ?? "none")")
        quit("Safari")
    }),
    ("fullscreen", {
        openText("Seen for")
        if let app = front(), let window = get(AXUIElementCreateApplication(app.processIdentifier), "AXFocusedWindow") {
            AXUIElementSetAttributeValue(window as! AXUIElement, "AXFullScreen" as CFString, kCFBooleanTrue)
            pause(3)
            cursorAtEnd()
            let d = dictate("pain", medical, picture: "fullscreen")
            check("full screen: mid-sentence", d, seenFor)
            report(windows()["microphone"] != nil && d.dotSeen != nil, "full screen: the microphone and the dot show", "\(windows())")
            AXUIElementSetAttributeValue(window as! AXUIElement, "AXFullScreen" as CFString, kCFBooleanFalse)
            pause(2)
        }
    }),
    ("media", {
        let status = { output("/usr/bin/osascript", ["-l", "JavaScript", folder + "/media.js", "status"]) }
        run("/usr/bin/open", ["-a", "Google Chrome", "--args", "--no-first-run", "--no-default-browser-check", "--autoplay-policy=no-user-gesture-required", page("audio")], wait: false)
        let playing = wait(20) { status().contains("playing true") }
        shot("media")
        info("media", "playing after \(ms(playing)): \(status())")
        openText("Seen for")
        clipboard("what was copied before")
        press(medical)
        let paused = wait(5) { status().contains("playing false") }
        run("/usr/bin/say", ["-a", "BlackHole 2ch", "-v", "Samantha", "-r", "165", "the chest pain is typical period"])
        let still = status()
        letGo(medical)
        let resumed = wait(10) { status().contains("playing true") }
        wait(5) { seenFor(text()) }
        report(paused != nil && still.contains("playing false") && resumed != nil && seenFor(text()), "music pauses while dictating", "paused after \(ms(paused)), resumed \(ms(resumed)) after letting go; text \(text().debugDescription)")
        run("/usr/bin/osascript", ["-l", "JavaScript", folder + "/media.js", "pause"]); pause(1)
        openText("Seen for")
        press(medical); pause(1); letGo(medical); pause(4)
        report(status().contains("playing false"), "music that was already paused stays paused", status())
        quit("Google Chrome")
    }),
]
// The app that is tested is the one in front of the others for `open -a`.
info("start", "screen \(NSScreen.main?.frame.size ?? .zero), windows \(windows()), trusted \(AXIsProcessTrusted()), in front \(front()?.localizedName ?? "?")")
for (name, scenario) in all where scenarios.contains(name) {
    info("scenario", name)
    scenario()
}
line("SUMMARY", scenarios.joined(separator: " "), "done")
