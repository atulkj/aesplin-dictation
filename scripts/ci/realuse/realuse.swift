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
/// Aesplin's open menu.
func menuWindow() -> CGRect? {
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
    let ours = running()
    let menu = list.first { $0[kCGWindowLayer as String] as? Int == 101 && ours.contains($0[kCGWindowOwnerPID as String] as? pid_t ?? 0) }
    return (menu?[kCGWindowBounds as String] as? NSDictionary).flatMap { CGRect(dictionaryRepresentation: $0 as CFDictionary) }
}
func menuOpen() -> Bool { menuWindow() != nil }
/// Aesplin's icons in the Dock, and which of them say that it runs.
func icons() -> [Bool] {
    processes("com.apple.dock").flatMap { elements($0) }
        .filter { get($0, "AXRole") as? String == "AXDockItem" && get($0, "AXTitle") as? String == "Aesplin Dictation" }
        .map { get($0, "AXIsApplicationRunning") as? Bool ?? false }
}
/// Its window's red button.
func closeWindow() {
    _ = push(find(us, ["AXButton"], 3) { get($0, "AXSubrole") as? String == "AXCloseButton" })
    wait(5) { windows()["main"] == nil }; pause(1.5)
}
/// The card beside the microphone: none of the other windows.
func card() -> CGRect? { windows().first { $0.key.hasPrefix("other") && $0.value.width > 150 }?.value }
func near(_ a: CGFloat, _ b: CGFloat) -> Bool { abs(a - b) < 2 }
/// Each screen in points, and its pixels to a point. AppKit goes on giving this
/// program the screens that were there when it started.
/// The first has its corner at zero. Asked for its mode, macOS says nothing here
/// about one that came later; `display.swift` says that it is a sharp one.
func screens() -> [(CGRect, Double)] {
    var ids = [CGDirectDisplayID](repeating: 0, count: 8), count: UInt32 = 0
    CGGetActiveDisplayList(8, &ids, &count)
    return ids.prefix(Int(count)).map { id in
        (CGDisplayBounds(id), CGDisplayBounds(id).origin == .zero ? 1 : 2)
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
    let question = find("universalAccessAuthWarn", ["AXButton"], 20) { label($0) == "Open System Settings" }
    shot(picture + "-question")
    guard push(question) else { return "macOS asked nothing" }
    let toggle = find("com.apple.systempreferences", ["AXCheckBox", "AXSwitch"], 45) { (get($0, "AXIdentifier") as? String ?? "").hasPrefix("Aesplin Dictation") }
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
/// What was copied before is back about a second after the text was read.
func givenBack() -> String {
    let copied = { NSPasteboard.general.string(forType: .string) ?? "" }
    wait(3) { copied() == "what was copied before" }
    return copied()
}
func check(_ name: String, _ d: Dictation, dotIsOn: Bool = true, _ expected: (String) -> Bool) {
    let copied = givenBack()
    report(expected(d.text), name, "text \(d.text.debugDescription), \(ms(d.after)) after letting go; dot \(d.dotSeen.map { "\($0)" } ?? "none"); front \(front()?.localizedName ?? "?")")
    if copied != "what was copied before" { report(false, name + ": the clipboard is given back", copied.debugDescription) }
    if !dotIsOn { report(d.dotSeen == nil, name + ": no dot, which is off at first", "") }
    if let at = d.cursor, dotIsOn {
        let beside = d.dotSeen.map { abs($0.midX - at.minX) < 26 && $0.midY > at.minY - 12 && $0.midY < at.maxY + 12 } ?? false
        report(beside, name + ": the dot is beside the cursor", "cursor \(at), dot \(d.dotSeen.map { "\($0)" } ?? "none")")
    }
}
let page = { (name: String) in "file://" + folder + "/pages/" + name.replacingOccurrences(of: "#", with: ".html#") + (name.contains("#") ? "" : ".html") }
func openPage(_ app: String, _ name: String) {
    run("/usr/bin/open", ["-a", app, page(name)], wait: false)
    // The page before it has more text by then.
    wait(15) { front()?.localizedName == app && focused().flatMap { get($0, "AXRole") as? String } == "AXTextArea" && text() == "Seen for" }
    pause(1)
}
func quit(_ app: String) { run("/usr/bin/pkill", ["-x", app]); pause(1) }
func openText(_ content: String) {
    let file = folder + "/note-\(Int.random(in: 1000...9999)).txt"
    try? content.write(toFile: file, atomically: true, encoding: .utf8)
    for _ in 0..<2 {
        run("/usr/bin/open", ["-a", "TextEdit", file], wait: false)
        if wait(12, { front()?.localizedName == "TextEdit" && text() == content }) != nil { break }
    }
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
        // The menu is open all along.
        for menu in ["the microphone's menu", "the menu bar's menu"] {
            openText("Seen for"); before = text()
            if menu == "the microphone's menu" {
                mouse(.mouseMoved, there2, .right); mouse(.rightMouseDown, there2, .right); mouse(.rightMouseUp, there2, .right)
            } else {
                let icon = running().first.map { AXUIElementCreateApplication($0) }.flatMap { get($0, "AXExtrasMenuBar") }
                    .flatMap { get($0 as! AXUIElement, "AXChildren") as? [AXUIElement] }?.first
                DispatchQueue.global().async { _ = push(icon) }
            }
            let opened = wait(3) { menuOpen() }
            press(medical); pause(0.6); speak("pain"); shot("mouse-dictated-with-\(menu.hasPrefix("the micro") ? "its-menu" : "bar-menu")"); pause(0.15)
            let still = menuOpen()
            letGo(medical)
            after = wait(12) { text() != before }
            pause(0.8)
            report(opened != nil && seenFor(text()) && !menuOpen(), "mouse: dictated with \(menu) open", "menu after \(ms(opened)), still open at the end \(still); text \(text().debugDescription), \(ms(after)) after letting go; menu open now \(menuOpen())")
            if menuOpen() { key(53, true); key(53, false); pause(1) }
        }
        // Quit from the menu, as a doctor would, and open again.
        mouse(.mouseMoved, CGPoint(x: moved.minX + 13, y: moved.midY), .right)
        mouse(.rightMouseDown, CGPoint(x: moved.minX + 13, y: moved.midY), .right); mouse(.rightMouseUp, CGPoint(x: moved.minX + 13, y: moved.midY), .right)
        pause(0.8); shot("mouse-menu")
        let menu = menuWindow()
        // Its last item, above the menu's rounded edge.
        let leave = menu.map { CGPoint(x: $0.midX, y: $0.maxY - 17) }
        if let at = leave { mouse(.mouseMoved, at); pause(0.3); shot("mouse-menu-quit"); mouse(.leftMouseDown, at); pause(0.06); mouse(.leftMouseUp, at) }
        let gone = wait(8) { running().isEmpty }
        report(gone != nil, "mouse: Quit in its menu", "menu \(menu.map { "\($0)" } ?? "none"), gone after \(ms(gone))")
        if gone == nil { info("its log", lastLines(12)); key(53, true); key(53, false); quit("aesplin") }
        pause(3) // macOS takes a moment to notice.
        run("/usr/bin/open", ["-a", "Aesplin Dictation", "--args", "--start-hidden"], wait: false)
        wait(20) { windows()["microphone"] != nil }
        pause(4)
        let again = windows()["microphone"] ?? .zero
        report(again.origin == moved.origin, "mouse: opened again, the microphone is where it was left", "\(again)")
        openText("Seen for")
        check("mouse: and dictates", dictate("pain", medical), seenFor)
    }),
    // These machines have a microphone of Apple's that never hears anything, so
    // this is a muted one, and none at all can't be tried.
    ("nomicrophone", {
        openText("Seen for")
        press(medical); pause(1.5); letGo(medical)
        let said = wait(8) { says().contains("No sound from the microphone") }
        shot("nomicrophone")
        report(said != nil, "no sound: the card says so", "\(ms(said)), " + windows().keys.sorted().joined(separator: ", "))
        report(text() == "Seen for", "no sound: nothing typed", text().debugDescription)
    }),
    // The next dictation starts while the last text is still going in: held through
    // the Command-V, or the typing, that puts it there.
    ("through", {
        for (order, keys) in [("Control first", medical), ("Command first", Array(medical.reversed()))] {
            openText("Seen for")
            let before = text()
            clipboard("what was copied before")
            press(keys); pause(0.6); speak("pain"); pause(0.15); letGo(keys)
            pause(0.12)
            press(keys)
            let first = wait(20) { text() != before }
            pause(0.9)
            let listening = dot() != nil
            speak("pain"); pause(0.15); letGo(keys)
            let second = wait(20) { text().components(separatedBy: "typical").count == 3 }
            pause(1)
            report(text() == "Seen for the chest pain is typical. The chest pain is typical. " && listening, "held while the last text goes in, \(order)", "text \(text().debugDescription), first after \(ms(first)), still listening then \(listening), second \(ms(second)) after letting go")
            let copied = givenBack()
            report(copied == "what was copied before", "held while the last text goes in, \(order): the clipboard is given back", copied.debugDescription)
        }
    }),
    // No text box in front: the card says so soon, and the next try goes in at once
    // when the cursor is in the right place.
    ("nowhere", {
        let dictateIt = { press(medical); pause(0.6); speak("pain"); pause(0.15); letGo(medical) }
        let failed = { () -> Bool in says().contains("Your text didn't go in") }
        // How often Aesplin has pressed Command-V.
        let sent = { () -> Int in
            ((try? String(contentsOfFile: NSHomeDirectory() + "/Library/Logs/com.aesplin.dictation/aesplin.log", encoding: .utf8)) ?? "").components(separatedBy: "paste chord sent").count
        }
        let pasteLast: [CGKeyCode] = [58, 56, 9]
        // Every window, as the note of the check before would take the text.
        let notes = { () -> Int in
            front().flatMap { get(AXUIElementCreateApplication($0.processIdentifier), "AXWindows") as? [AXUIElement] }?.count ?? 0
        }
        let closeNotes = { for _ in 0..<8 where notes() > 0 { press([55, 13]); letGo([55, 13]); pause(1) } }
        openText("Seen for")
        closeNotes()
        clipboard("what was copied before")
        dictateIt()
        let said = wait(14) { failed() }
        shot("nowhere-textedit")
        // The card of an app that may be busy comes after 8 s and the writing. A slow
        // test Mac needs seconds to read it.
        report((said ?? 99) < 8, "no window in front: the card says so", "\(ms(said)) after letting go, front \(front()?.localizedName ?? "?")")
        openText("Seen for")
        press(pasteLast); letGo(pasteLast)
        var after = wait(12) { text() != "Seen for" }
        pause(1)
        report(seenFor(text()) && !failed(), "no window in front: then Paste Last", "text \(text().debugDescription), \(ms(after)) after the shortcut, card gone \(!failed())")
        // The second try comes before the card does.
        for next in ["Paste Last", "another dictation"] {
            openText("Seen for")
            closeNotes()
            let left = notes(), had = sent()
            dictateIt()
            let letGoAt = Date()
            wait(12) { sent() > had }; pause(0.3)
            openText("Seen for")
            let ready = Date().timeIntervalSince(letGoAt)
            if next == "Paste Last" { press(pasteLast); letGo(pasteLast) } else { dictateIt() }
            let from = Date()
            after = wait(14) { text() != "Seen for" }.map { _ in Date().timeIntervalSince(from) }
            pause(1.5)
            report(seenFor(text()) && !failed(), "no window in front: \(next) \(ms(ready)) after the first", "text \(text().debugDescription), \(ms(after)) later, card gone \(!failed()), windows when it began \(left)")
        }
        // A page that is only being read.
        for browser in ["Safari", "Google Chrome"] {
            run("/usr/bin/open", ["-a", browser] + (browser == "Safari" ? [page("nowhere")] : ["--args", "--no-first-run", "--no-default-browser-check", page("nowhere")]), wait: false)
            let box = find(browser, ["AXTextArea"], 20) { label($0) == "Seen for" }
            pause(2)
            clipboard("what was copied before")
            dictateIt()
            let said = wait(14) { failed() }
            shot("nowhere-\(browser == "Safari" ? "safari" : "chrome")")
            let what = "a page in \(browser) without the cursor in a box"
            // Chrome lets a page look at what is pasted wherever the cursor is.
            if browser == "Safari" || said != nil { report((said ?? 99) < 8, "\(what): the card says so", "\(ms(said)) after letting go") } else { info(what, "no card, as the browser read the text") }
            if let at = box.flatMap(middle) { mouse(.mouseMoved, at); mouse(.leftMouseDown, at); mouse(.leftMouseUp, at); pause(0.5) }
            let before = text()
            if said != nil { _ = push(own("Paste again")) } else { press(pasteLast); letGo(pasteLast) }
            after = wait(12) { text() != before }
            pause(1)
            report(seenFor(text()) && !failed(), "\(what): clicked in the box and pasted again", "from \(before.debugDescription) to \(text().debugDescription), \(ms(after)) later, card gone \(!failed())")
            quit(browser)
        }
    }),
    // Nowhere to put text: the Desktop or a folder. Finder would make a file of it.
    ("nobox", {
        let home = NSHomeDirectory()
        let files = { Set(["", "/Desktop"].flatMap { d in ((try? FileManager.default.contentsOfDirectory(atPath: home + d)) ?? []).map { d + "/" + $0 } }) }
        run("/usr/bin/pkill", ["-x", "TextEdit"]); pause(1)
        clipboard("what was copied before")
        run("/usr/bin/open", [home], wait: false)
        wait(10) { front()?.bundleIdentifier == "com.apple.finder" }
        pause(1)
        let had = files()
        press(medical); pause(0.6); speak("pain"); pause(0.15); letGo(medical)
        let said = wait(20) { says().contains("Your text didn't go in") }
        pause(0.5); shot("nobox")
        let copied = NSPasteboard.general.string(forType: .string)
        report(said != nil, "a folder in front: the card says so", "after \(ms(said)), in front \(front()?.localizedName ?? "?")")
        report(copied == "what was copied before", "a folder in front: the clipboard is left alone", copied.debugDescription)
        pause(1)
        report(files() == had, "a folder in front: no file is made of it", files().subtracting(had).sorted().joined(separator: ", "))
        openText("Seen for")
        let before = text()
        let pushed = push(own("Paste again"))
        let after = wait(10) { text() != before }
        pause(0.8)
        report(pushed && seenFor(text()) && card() == nil, "a folder in front: then Paste again", "text \(text().debugDescription) after \(ms(after)), card \(card().map { "\($0)" } ?? "closed")")
        // A search in Finder is a place for text.
        run("/usr/bin/open", [home], wait: false); pause(1.5)
        key(55, true); key(3, true); key(3, false); key(55, false); pause(1)
        press(medical); pause(0.6); speak("pain"); pause(0.15); letGo(medical)
        let searched = wait(10) { text().lowercased().contains("the chest pain is typical.") }
        shot("nobox-search")
        report(searched != nil && card() == nil, "a search in Finder gets the text", "\(text().debugDescription) after \(ms(searched)), card \(card().map { "\($0)" } ?? "none")")
        key(53, true); key(53, false); key(53, true); key(53, false)
        press([55, 58, 13]); letGo([55, 58, 13]) // Closes its windows.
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
    // Its window opened and closed in each way that a doctor has: one icon in the
    // Dock at most.
    ("dock", {
        openText("Seen for")
        var seen = ["at first \(icons())"]
        for way in ["opened in Finder", "chosen in its menu", "opened in Finder", "chosen in its menu"] {
            switch way {
            case "opened in Finder": run("/usr/bin/open", ["/Applications/Aesplin Dictation.app"], wait: false)
            default:
                // The menu bar's icon, and then the first thing in its menu.
                let bar = running().first.map { AXUIElementCreateApplication($0) }.flatMap { get($0, "AXExtrasMenuBar") }
                let icon = bar.flatMap { get($0 as! AXUIElement, "AXChildren") as? [AXUIElement] }?.first
                DispatchQueue.global().async { _ = push(icon) }
                pause(1)
                if seen.count == 2 { shot("dock-menu") }
                let entry = find(us, ["AXMenuItem"], 4) { label($0).hasPrefix("Open Aesplin Dictation") }
                info("menu", entry.map(label) ?? "no such entry: " + processes(us).flatMap { elements($0) }.filter { get($0, "AXRole") as? String == "AXMenuItem" }.map(label).joined(separator: ", "))
                _ = push(entry)
            }
            let opened = wait(10) { windows()["main"] != nil }
            pause(2)
            let open = icons(); shot("dock-\(seen.count)")
            let name = front()?.localizedName ?? "?"
            closeWindow()
            seen.append("\(way) \(open), closed \(icons())")
            report(opened != nil && name == "Aesplin Dictation" && open.count == 1, "\(way): its window in front, one icon in the Dock", "after \(ms(opened)), front \(name), icons that say it runs \(open), once closed \(icons())")
        }
        info("icons in the Dock", seen.joined(separator: "; "))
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
        report(opened != nil && dock && icons() == [true] && front()?.bundleIdentifier == us, "opened by the doctor: its window is in front, one icon in the Dock", "after \(ms(opened)), icons that say it runs \(icons()), front \(front()?.localizedName ?? "?")")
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
    // The permission is taken back while Aesplin runs: once as its switch in System
    // Settings does, once as removing it from the list does. A listener that isn't
    // allowed any more must not hold up what is typed.
    ("revoked", {
        openText("Seen for")
        check("before the permission is taken back", dictate("pain", medical), seenFor)
        for way in ["switched off", "removed"] {
            openText("")
            let before = running()
            if way == "removed" { run("/usr/bin/tccutil", ["reset", "Accessibility", us]) } else { asked("disallow") }
            let taken = Date()
            var slowest = 0.0, lost = 0, sent = 0
            while windows()["main"] == nil, lost < 3, Date().timeIntervalSince(taken) < 12 {
                let was = text()
                let shifted = sent % 2 == 1
                if shifted { key(56, true) }
                key(7, true); key(7, false); sent += 1
                if shifted { key(56, false) }
                let arrived = wait(3) { text() != was || front()?.localizedName != "TextEdit" }
                if front()?.localizedName != "TextEdit" { break } // The new Aesplin has the keyboard.
                if let took = arrived { slowest = max(slowest, took) } else { lost += 1 }
                pause(0.1)
            }
            report(sent > 0 && lost == 0 && slowest < 0.5, "permission \(way): keys still reach the app in front", "\(sent) sent, slowest \(ms(slowest)), \(lost) lost")
            let opened = wait(15) { says().contains("Let Aesplin Dictation type for you") }
            pause(1); shot("revoked-\(way == "removed" ? "removed" : "off")")
            report(opened != nil && front()?.bundleIdentifier == us, "permission \(way): its window opens and says so", "\(ms(Date().timeIntervalSince(taken))) after that, \(before) then \(running()), front \(front()?.localizedName ?? "?")")
            var switched = "switched on again"
            if way == "removed" {
                _ = push(own("Allow typing"))
                switched = turnOnTyping("revoked")
                quit("System Settings"); quit("universalAccessAuthWarn")
            } else {
                asked("allow")
            }
            let gone = wait(15) { !running().isEmpty && windows()["microphone"] != nil && !says().contains("Let Aesplin Dictation type for you") }
            pause(4)
            report(icons().count == 1, "permission \(way), then given back: one icon in the Dock", "icons that say it runs \(icons())")
            openText("Seen for")
            check("permission given back after it was \(way): dictates", dictate("pain", medical), seenFor)
            info("permission given back", "\(switched), seen after \(ms(gone)), \(running())")
        }
        info("its log", (try? String(contentsOfFile: NSHomeDirectory() + "/Library/Logs/com.aesplin.dictation/aesplin.log", encoding: .utf8))?.split(separator: "\n").filter { $0.contains("permission") || $0.contains("lets Aesplin") || $0.contains("starting again") }.joined(separator: "\n") ?? "none")
    }),
    // The first run, as on a doctor's own Mac: nothing is allowed yet. The first
    // page is only looked at: agreeing to Google's terms is a person's to do, so
    // the tested copy opens at the second.
    ("setup", {
        let opened = wait(20) { windows()["main"] != nil }
        pause(3)
        report(opened != nil && front()?.bundleIdentifier == us, "setup: its window opens in front", "\(ms(opened)), in front \(front()?.localizedName ?? "?")")
        report(!on(own("Continue")), "setup: no going on before typing is allowed", "")
        shot("setup-2")
        report(push(own("Allow typing")), "setup: the button for the permission", "")
        let switched = turnOnTyping("setup")
        let allowed = wait(10) { says().contains("Allowed") }
        report(allowed != nil, "setup: it sees that typing is allowed", "\(switched); seen after \(ms(allowed))")
        quit("System Settings"); quit("universalAccessAuthWarn")
        run("/usr/bin/open", ["-a", "Aesplin Dictation"], wait: false); pause(1.5)
        shot("setup-2-done")
        // Going on starts typing and the shortcut. If macOS lets only a new Aesplin
        // have those, it starts again, and this copy opens at the second page.
        let first = running()
        report(on(own("Continue")) && push(own("Continue")), "setup: on to the last page", "")
        pause(4)
        if running() != first {
            info("setup: it started again", "\(first) then \(running())")
            wait(15) { on(own("Continue", 1)) }
            shot("setup-2-again")
            report(front()?.bundleIdentifier == us, "setup: started again, its window is in front", front()?.localizedName ?? "?")
            report(icons() == [true], "setup: started again, one icon in the Dock", "icons that say it runs \(icons())")
            report(push(own("Continue")), "setup: on to the last page, once more", "")
            pause(4)
        }
        _ = find(us, ["AXTextArea"]) { AXUIElementSetAttributeValue($0, "AXFocused" as CFString, kCFBooleanTrue) == .success }
        pause(0.5)
        check("setup: trying it out in its own box", dictate("note", medical, picture: "setup-3"), dotIsOn: false) { $0.contains("ischemic changes.") }
        report(front()?.bundleIdentifier == us, "setup: that was in Aesplin's window", front()?.localizedName ?? "?")
        report(push(own("Finish")), "setup: Finish", "")
        let ready = wait(8) { says().contains("Ready to dictate") }
        pause(1); shot("setup-4")
        report(ready != nil, "setup: the main window is ready", ms(ready))
        let items = output("/usr/bin/sudo", ["-n", "/usr/bin/sfltool", "dumpbtm"])
        report(items.contains("Aesplin"), "setup: starts at log-in", items.components(separatedBy: "\n").filter { $0.contains("esplin") }.map { $0.trimmingCharacters(in: .whitespaces) }.joined(separator: "; "))
        openText("Seen for")
        check("setup: the first real dictation", dictate("pain", medical, picture: "setup-5"), dotIsOn: false, seenFor)
    }),
    // As after an update, or at log-in on a Mac where the permission was taken away.
    ("notallowed", {
        let opened = wait(20) { windows()["main"] != nil && says().contains("Let Aesplin Dictation type for you") }
        shot("notallowed")
        report(opened != nil, "not allowed: the window opens by itself and says so", ms(opened))
        let before = running()
        report(push(own("Allow typing")), "not allowed: its button", "")
        let switched = turnOnTyping("notallowed")
        let gone = wait(15) { !running().isEmpty && windows()["microphone"] != nil && !says().contains("Let Aesplin Dictation type for you") }
        report(gone != nil, "not allowed: it sees that typing is allowed", "\(switched); seen after \(ms(gone)), \(before) then \(running())")
        quit("System Settings"); quit("universalAccessAuthWarn")
        pause(4)
        report(icons().count == 1, "not allowed, then allowed: one icon in the Dock", "icons that say it runs \(icons())")
        openText("Seen for")
        check("not allowed, then allowed: dictates", dictate("pain", medical, picture: "notallowed-then"), seenFor)
    }),
    // A second screen with two pixels to a point, as a MacBook's, left of the first.
    ("sharp", {
        let first = windows()["microphone"] ?? .zero
        /// A dictation without words: its card beside the microphone.
        let cardBeside = { (which: String) -> CGSize in
            press(medical); pause(1.5); letGo(medical)
            let said = wait(10) { card() != nil }
            pause(1.2); shot("sharp-card-" + which)
            let mic = windows()["microphone"] ?? .zero, at = card() ?? .zero
            let gap = at.midX < mic.midX ? mic.minX - at.maxX : at.minX - mic.maxX
            let placed = near(gap, 8) && near(at.maxY, mic.maxY), sized = near(at.width, 264) && near(mic.width, 74)
            report(said != nil && placed && sized, "card on the \(which) screen: beside the microphone", "microphone \(mic), card \(at), gap \(gap)")
            return at.size
        }
        /// Drags the microphone by its grip.
        let drag = { (to: CGPoint) in
            let from = windows()["microphone"] ?? .zero
            let grip = CGPoint(x: from.minX + 13, y: from.midY)
            mouse(.mouseMoved, grip); mouse(.leftMouseDown, grip); pause(0.1)
            for step in 1...30 {
                let part = CGFloat(step) / 30
                mouse(.leftMouseDragged, CGPoint(x: grip.x + (to.x - grip.x) * part, y: grip.y + (to.y - grip.y) * part))
            }
            mouse(.leftMouseUp, to); pause(1.5)
        }
        let screen = run("/tmp/display", [], wait: false)
        let there = wait(10) { screens().contains { $0.1 == 2 } }
        pause(3)
        info("screens", "\(ms(there)): " + screens().map { "\($0.0) at \($0.1)x" }.joined(separator: "; ") + "; microphone \(first) then \(windows()["microphone"] ?? .zero)")
        guard let sharp = screens().first(where: { $0.1 == 2 })?.0, let plain = screens().first(where: { $0.1 == 1 })?.0 else { report(false, "second, sharper screen", "there is none"); return }
        openText("Seen for")
        let plainSize = cardBeside("ordinary")
        // While the card shows, and again with a new one.
        drag(CGPoint(x: sharp.midX, y: sharp.midY))
        shot("sharp-dragged")
        let mic = windows()["microphone"] ?? .zero, moved = card() ?? .zero
        let placed = near(mic.minX - moved.maxX, 8) && near(moved.maxY, mic.maxY), sized = near(mic.width, 74) && near(moved.width, plainSize.width) && near(moved.height, plainSize.height)
        report(sharp.contains(mic) && placed && sized, "dragged to the sharper screen: the card stays beside the microphone", "microphone \(mic), card \(moved), \(plainSize) before")
        let sharpSize = cardBeside("sharper")
        report(near(sharpSize.width, plainSize.width) && near(sharpSize.height, plainSize.height), "the card is as big on both screens", "\(plainSize), \(sharpSize)")
        openText("Seen for")
        if let app = front(), let window = get(AXUIElementCreateApplication(app.processIdentifier), "AXFocusedWindow") {
            var at = CGPoint(x: sharp.minX + 300, y: sharp.minY + 200)
            AXUIElementSetAttributeValue(window as! AXUIElement, "AXPosition" as CFString, AXValueCreate(.cgPoint, &at)!)
            pause(1)
            let d = dictate("pain", medical, picture: "sharp")
            check("second, sharper screen", d, seenFor)
            report(d.cursor.map { sharp.contains($0.origin) } ?? false, "second, sharper screen: the text was on it", "cursor \(d.cursor.map { "\($0)" } ?? "?")")
        }
        drag(CGPoint(x: plain.midX, y: plain.midY))
        _ = cardBeside("ordinary again")
        // The screen is unplugged with the microphone on it.
        drag(CGPoint(x: sharp.midX, y: sharp.midY))
        screen.terminate(); pause(4); shot("sharp-unplugged")
        let left = windows()["microphone"] ?? .zero
        report(screens().contains { $0.0.contains(left) }, "screen unplugged: the microphone comes back", "microphone \(left), screens \(screens().map { $0.0 })")
        openText("Seen for")
        check("screen unplugged: dictates", dictate("pain", medical), seenFor)
    }),
    // Locking the screen is Control + Command + Q, which has the Medical shortcut in
    // it. The last thing on a machine, since nobody can unlock it.
    ("lock", {
        let locked = { (CGSessionCopyCurrentDictionary() as? [String: Any])?["CGSSessionScreenIsLocked"] as? Bool == true }
        let recording = { (since: Int) -> String in
            lastLines(400).split(separator: "\n").suffix(400).filter { $0.contains("ecording") || $0.contains("iscard") || $0.contains("ession") || $0.contains("aste") }.suffix(since).joined(separator: "\n")
        }
        openText("Seen for")
        press(medical); pause(0.05); key(12, true); pause(0.05); key(12, false)
        let after = wait(8) { locked() }
        pause(0.3); letGo(medical)
        info("lock", "locked after \(ms(after)) with the shortcut still held")
        pause(8); shot("lock")
        info("lock: its log", recording(14))
        let light = dot() != nil
        report(after != nil && !light, "screen locked with the shortcut held: the dictation ends", "dot \(light), windows \(windows().keys.sorted())")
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
    // Nothing may be typed for a pause, and nothing dictated may go with it.
    ("pause", {
        for (clip, echoes, slashes) in [("slash", 0, 1), ("pause1", 0, 0), ("pause2", 1, 0), ("pause3", 0, 1), ("pause4", 0, 0), ("pause5", 0, 1), ("pause6", 1, 0), ("pause7", 0, 0), ("pause8", 1, 0)] {
            openText("")
            check("pause: \(clip)", dictate(clip, medical, picture: clip == "pause3" ? "pause" : nil)) { text in
                let words = text.lowercased().split { !$0.isLetter && !$0.isNumber }.map(String.init)
                let stray = text.contains { "[]_".contains($0) } || words.contains { ["e", "o", "ch", "cho", "ech", "eo"].contains($0) }
                return !stray && !text.contains(" /") && !text.contains("/ ") && words.filter { $0 == "echo" }.count == echoes && text.filter { $0 == "/" }.count == slashes
            }
        }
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
    // Music that is playing: a player that makes no sound, which macOS shows under
    // Now Playing all the same, and which writes down what it is told.
    ("media", {
        let status = { output("/usr/bin/osascript", ["-l", "JavaScript", folder + "/media.js", "status"]) }
        run("/usr/bin/open", ["-n", "--stdout", folder + "/music.txt", "/tmp/Music box.app"], wait: false)
        let told = { ((try? String(contentsOfFile: folder + "/music.txt", encoding: .utf8)) ?? "").split(separator: "\n").joined(separator: ", ") }
        let playing = wait(20) { status().contains("playing true") }
        info("media", "playing after \(ms(playing)): \(status())")
        openText("Seen for")
        clipboard("what was copied before")
        press(medical)
        let paused = wait(5) { told().hasSuffix("paused") }
        speak("pain"); pause(0.15)
        let still = told().hasSuffix("paused")
        letGo(medical)
        let resumed = wait(10) { told().hasSuffix("plays") }
        wait(5) { seenFor(text()) }
        report(paused != nil && still && resumed != nil && seenFor(text()), "music pauses while dictating", "paused after \(ms(paused)), resumed \(ms(resumed)) after letting go; it was told \(told()); text \(text().debugDescription)")
        run("/usr/bin/osascript", ["-l", "JavaScript", folder + "/media.js", "pause"]); pause(1)
        openText("Seen for")
        press(medical); pause(1); letGo(medical); pause(4)
        report(told().hasSuffix("paused"), "music that was already paused stays paused", "\(told()); \(status())")
        run("/usr/bin/pkill", ["-x", "musicbox"])
    }),
]
// The app that is tested is the one in front of the others for `open -a`.
info("start", "screen \(NSScreen.main?.frame.size ?? .zero), windows \(windows()), trusted \(AXIsProcessTrusted()), in front \(front()?.localizedName ?? "?")")
for wanted in scenarios {
    for (name, scenario) in all where name == wanted {
        info("scenario", name)
        scenario()
    }
}
line("SUMMARY", scenarios.joined(separator: " "), "done")
