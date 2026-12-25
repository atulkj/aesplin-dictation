// Scratch: where in the stream of events should Aesplin put its own keys, so that
// the app in front gets them and its own ear for shortcuts doesn't?
//   post window            a window in front that says what arrives
//   post ear NAME          an active session tap, as the keyboard library makes
//   post chord hid|session|annotated     Command down, V, 100 ms, Command up
//   post flag hid|session|annotated      V with the Command flag alone
//   post shifted hid|session|annotated   Shift down, V, Shift up, as Direct types
//   post doctor plain|set                Control + Command held as a person does
import AppKit
import ApplicationServices
let args = CommandLine.arguments, start = Date()
let out = fopen("/tmp/post.txt", "a")!
func say(_ s: String) { fputs("post \(args[1...].joined(separator: " ")): \(s)\n", out); fflush(out) }
func hex(_ v: UInt64) -> String { String(v, radix: 16) }
func at(_ s: String) -> CGEventTapLocation { s == "hid" ? .cghidEventTap : s == "session" ? .cgSessionEventTap : .cgAnnotatedSessionEventTap }
let source = CGEventSource(stateID: .combinedSessionState)
func key(_ code: CGKeyCode, _ down: Bool, _ flags: UInt64?, _ place: String) {
    let e = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: down)!
    if let flags { e.flags = CGEventFlags(rawValue: flags) }
    e.post(tap: at(place))
}
switch args[1] {
case "chord":
    key(55, true, 0x20100108, args[2]); key(9, true, 0x20100108, args[2]); key(9, false, 0x20100108, args[2])
    usleep(100_000); key(55, false, 0x20000100, args[2]); usleep(200_000)
case "flag":
    key(9, true, 0x100108, args[2]); key(9, false, 0x100108, args[2]); usleep(200_000)
case "shifted":
    key(56, true, 0x20102, args[2]); key(9, true, 0x20102, args[2]); key(9, false, 0x20102, args[2]); key(56, false, 0x100, args[2]); usleep(200_000)
case "doctor":
    let set = args[2] == "set"
    key(59, true, set ? 0x40101 : nil, "hid"); usleep(30_000); key(55, true, set ? 0x140109 : nil, "hid"); usleep(500_000)
    key(55, false, set ? 0x40101 : nil, "hid"); usleep(30_000); key(59, false, set ? 0x100 : nil, "hid"); usleep(200_000)
case "ear":
    var tap: CFMachPort?
    var mask: CGEventMask = 0
    for t in [CGEventType.keyDown, .keyUp, .flagsChanged] { mask |= CGEventMask(1) << t.rawValue }
    tap = CGEvent.tapCreate(tap: .cgSessionEventTap, place: .headInsertEventTap, options: .defaultTap, eventsOfInterest: mask, callback: { _, type, e, _ in
        say("\(type == .keyDown ? "down" : type == .keyUp ? "up" : type == .flagsChanged ? "flags" : "type \(type.rawValue)") key \(e.getIntegerValueField(.keyboardEventKeycode)) \(hex(e.flags.rawValue))")
        return Unmanaged.passUnretained(e)
    }, userInfo: nil)
    guard let tap else { say("no tap"); exit(1) }
    CFRunLoopAddSource(CFRunLoopGetMain(), CFMachPortCreateRunLoopSource(nil, tap, 0), .commonModes)
    say("listening"); CFRunLoopRun()
case "window":
    let app = NSApplication.shared; app.setActivationPolicy(.regular)
    let menu = NSMenu(), item = NSMenuItem(), edit = NSMenu(title: "Edit")
    edit.addItem(withTitle: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
    item.submenu = edit; menu.addItem(NSMenuItem()); menu.addItem(item); app.mainMenu = menu
    let window = NSWindow(contentRect: NSRect(x: 200, y: 200, width: 500, height: 300), styleMask: [.titled], backing: .buffered, defer: false)
    let text = NSTextView(frame: window.contentView!.bounds); text.isRichText = false; window.contentView!.addSubview(text)
    window.makeKeyAndOrderFront(nil); window.makeFirstResponder(text); app.activate(ignoringOtherApps: true)
    NSPasteboard.general.clearContents(); NSPasteboard.general.setString("<pasted>", forType: .string)
    NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .keyUp, .flagsChanged]) { e in
        let kind = e.type == .keyDown ? "down" : e.type == .keyUp ? "up" : "flags"
        say("\(kind) key \(e.keyCode) \(hex(UInt64(e.modifierFlags.rawValue))) polled \(hex(UInt64(NSEvent.modifierFlags.rawValue))) session \(hex(CGEventSource.flagsState(.combinedSessionState).rawValue)) hid \(hex(CGEventSource.flagsState(.hidSystemState).rawValue)) cmd-down \(CGEventSource.keyState(.combinedSessionState, key: 55) ? 1 : 0) \(CGEventSource.keyState(.hidSystemState, key: 55) ? 1 : 0)")
        return e
    }
    Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { _ in
        if text.string != "" { say("text is \(text.string.debugDescription)"); text.string = "" }
    }
    say("window up"); app.run()
default: break
}
