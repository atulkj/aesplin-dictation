// Scratch: what Finder does with pasted text, and what it says has the cursor.
import AppKit
import ApplicationServices
setvbuf(stdout, nil, _IOLBF, 0)
func pause(_ s: Double) { RunLoop.current.run(until: Date().addingTimeInterval(s)) }
func get(_ e: AXUIElement, _ name: String) -> AnyObject? { var v: AnyObject?; return AXUIElementCopyAttributeValue(e, name as CFString, &v) == .success ? v : nil }
func front() -> String { NSWorkspace.shared.frontmostApplication?.localizedName ?? "?" }
func describe(_ e: AXUIElement) -> String {
    var settable: DarwinBoolean = false
    AXUIElementIsAttributeSettable(e, "AXValue" as CFString, &settable)
    return "\(get(e, "AXRole") as? String ?? "-")/\(get(e, "AXSubrole") as? String ?? "-") value \((get(e, "AXValue") as? String).map { $0.debugDescription } ?? "-") settable \(settable) range \(get(e, "AXSelectedTextRange") != nil)"
}
func finder() -> AXUIElement { AXUIElementCreateApplication(NSRunningApplication.runningApplications(withBundleIdentifier: "com.apple.finder")[0].processIdentifier) }
func focus() -> String { "front \(front()); " + (get(finder(), "AXFocusedUIElement").map { describe($0 as! AXUIElement) } ?? "nothing has the cursor") }
func anywhere() -> String {
    guard let e = get(AXUIElementCreateSystemWide(), "AXFocusedUIElement") else { return "nothing" }
    var pid: pid_t = 0; AXUIElementGetPid(e as! AXUIElement, &pid)
    return "\(NSRunningApplication(processIdentifier: pid)?.localizedName ?? "?") \(describe(e as! AXUIElement))"
}
func key(_ code: CGKeyCode, _ flags: CGEventFlags = []) {
    for down in [true, false] { let e = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down)!; e.flags = flags; e.post(tap: .cghidEventTap); usleep(20_000) }
    pause(0.15)
}
let home = NSHomeDirectory()
func files() -> Set<String> { Set(["", "/Desktop"].flatMap { d in ((try? FileManager.default.contentsOfDirectory(atPath: home + d)) ?? []).filter { !$0.hasPrefix(".") }.map { d + "/" + $0 } }) }
func paste(_ what: String) {
    let before = files()
    NSPasteboard.general.clearContents(); NSPasteboard.general.setString("The chest pain is typical.\nSecond line.", forType: .string)
    key(9, .maskCommand); pause(1.5)
    let new = files().subtracting(before)
    print("finder: Command-V, \(what): new files \(new.map { ($0, (try? String(contentsOfFile: home + $0, encoding: .utf8)) ?? "?") }); then \(focus())")
}
func shot(_ name: String) { let p = Process(); p.executableURL = URL(fileURLWithPath: "/usr/bin/touch"); p.arguments = ["/tmp/shot-\(name).req"]; try? p.run(); let until = Date().addingTimeInterval(5); pause(0.1); while FileManager.default.fileExists(atPath: "/tmp/shot-\(name).req"), Date() < until { pause(0.05) } }
func open(_ a: [String]) { let p = Process(); p.executableURL = URL(fileURLWithPath: "/usr/bin/open"); p.arguments = a; try? p.run(); p.waitUntilExit() }
FileManager.default.createFile(atPath: home + "/zebra.txt", contents: Data("x".utf8))
open([home]); pause(2.5)
print("finder: a folder: \(focus())"); paste("a folder"); shot("folder")
open(["-R", home + "/zebra.txt"]); pause(1.5)
print("finder: a file selected: \(focus())")
key(36); pause(0.5); print("finder: typing its name: \(focus())"); paste("typing a name"); shot("name"); key(53); pause(0.3)
key(3, .maskCommand); pause(1); print("finder: search: \(focus())"); paste("search"); shot("search"); key(53); key(53); pause(0.3)
key(5, [.maskCommand, .maskShift]); pause(1); print("finder: Go to Folder: \(focus())"); key(53); pause(0.3)
for (code, name) in [(19, "list"), (20, "columns")] as [(CGKeyCode, String)] { key(code, .maskCommand); pause(1); print("finder: as \(name): \(focus())") }
key(34, .maskCommand); pause(1); print("finder: Get Info: \(focus())"); key(13, .maskCommand); pause(0.3)
key(13, [.maskCommand, .maskAlternate]); pause(1); print("finder: no window: \(focus())"); paste("the Desktop"); shot("desktop")
key(49, .maskCommand); pause(1.5); print("finder: Spotlight open: \(focus()); anywhere: \(anywhere())"); shot("spotlight"); key(53); key(53)
