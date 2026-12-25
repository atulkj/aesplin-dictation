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
func shot(_ name: String) { run("/usr/sbin/screencapture", ["-x", "\(folder)/shots/\(name).png"]) }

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
/// Aesplin's windows on screen, by title: left, top, width, height.
func windows() -> [String: CGRect] {
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
    var found: [String: CGRect] = [:]
    for window in list {
        guard let title = window[kCGWindowName as String] as? String, title.hasPrefix("Aesplin"),
            let bounds = window[kCGWindowBounds as String] as? NSDictionary,
            let rect = CGRect(dictionaryRepresentation: bounds as CFDictionary) else { continue }
        found[title] = rect
    }
    return found
}
func dot() -> CGRect? { windows()["Aesplin Dictation cursor dot"] }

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
struct Dictation { var text = ""; var after: Double?; var dotSeen: CGRect?; var micColour = "" }
/// Holds the shortcut, says the clip, lets go, and waits for the box to change.
func dictate(_ clip: String, _ keys: [CGKeyCode], picture: String? = nil, doubleTap: Bool = false) -> Dictation {
    var result = Dictation()
    let before = text()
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
func check(_ name: String, _ d: Dictation, _ expected: (String) -> Bool) {
    let copied = NSPasteboard.general.string(forType: .string) ?? ""
    report(expected(d.text), name, "text \(d.text.debugDescription), \(ms(d.after)) after letting go; dot \(d.dotSeen.map { "\($0)" } ?? "none"); front \(front()?.localizedName ?? "?")")
    if copied != "what was copied before" { report(false, name + ": the clipboard is given back", copied.debugDescription) }
}
let page = { (name: String) in "file://" + folder + "/pages/" + name + ".html" }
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
let seenFor = { (text: String) in text.hasPrefix("Seen for chest pain at rest") && text.hasSuffix(". ") }

let all: [(String, () -> Void)] = [
    ("textedit", {
        openText("Seen for")
        check("TextEdit: mid-sentence", dictate("pain", medical, picture: "textedit"), seenFor)
        openText("")
        check("TextEdit: empty note", dictate("note", medical, picture: "textedit-empty")) {
            $0.lowercased().contains("ischemic changes.\n") && $0.contains("apixaban 5 mg twice daily.")
        }
        openText("FINDINGS: normal.\n\nIMPRESSION: normal.\n")
        check("TextEdit: at the end", dictate("pain", medical, picture: "textedit-end")) { $0.hasSuffix("normal.\nChest pain at rest. ") }
    }),
    ("handsfree", {
        openText("Seen for")
        check("double-tap: hands-free", dictate("pain", medical, picture: "handsfree", doubleTap: true), seenFor)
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
        quit("Google Chrome")
    }),
    ("firefox", {
        run("/usr/bin/open", ["-a", "Firefox", "--args", "-profile", folder + "/firefox", page("text")], wait: false)
        wait(25) { text() == "Seen for" }
        pause(1)
        check("Firefox text box", dictate("pain", medical, picture: "firefox"), seenFor)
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
            report(windows()["Aesplin Dictation microphone"] != nil && d.dotSeen != nil, "full screen: the microphone and the dot show", "\(windows())")
            AXUIElementSetAttributeValue(window as! AXUIElement, "AXFullScreen" as CFString, kCFBooleanFalse)
            pause(2)
        }
    }),
    ("media", {
        let status = { output("/usr/bin/osascript", ["-l", "JavaScript", folder + "/media.js", "status"]) }
        run("/usr/bin/open", ["-a", "Google Chrome", "--args", "--no-first-run", "--no-default-browser-check", "--autoplay-policy=no-user-gesture-required", page("audio")], wait: false)
        let playing = wait(20) { status().contains("playing true") }
        info("media", "playing after \(ms(playing)): \(status())")
        openText("Seen for")
        clipboard("what was copied before")
        press(medical)
        let paused = wait(5) { status().contains("playing false") }
        speak("pain")
        let still = status()
        letGo(medical)
        let resumed = wait(10) { status().contains("playing true") }
        report(paused != nil && still.contains("playing false") && resumed != nil, "music pauses while dictating", "paused after \(ms(paused)), resumed \(ms(resumed)) after letting go; text \(text().debugDescription)")
        run("/usr/bin/osascript", ["-l", "JavaScript", folder + "/media.js", "pause"]); pause(1)
        openText("Seen for")
        press(medical); pause(1); letGo(medical); pause(4)
        report(status().contains("playing false"), "music that was already paused stays paused", status())
        quit("Google Chrome")
    }),
]
info("start", "screen \(NSScreen.main?.frame.size ?? .zero), windows \(windows()), trusted \(AXIsProcessTrusted()), in front \(front()?.localizedName ?? "?")")
for (name, scenario) in all where scenarios.contains(name) {
    info("scenario", name)
    scenario()
}
line("SUMMARY", scenarios.joined(separator: " "), "done")
