// Scratch: what a listener for modifier keys still hears once the screen is locked.
//   lock ear     an active session tap for modifier keys, as Aesplin has
//   lock hands   Control + Command + Q, let go once it is locked, then pressed again
import AppKit
import ApplicationServices
import Carbon
let args = CommandLine.arguments, start = Date()
let out = fopen("/tmp/lock.txt", "a")!
func say(_ s: String) {
    let f = DateFormatter(); f.dateFormat = "HH:mm:ss.SSS"
    fputs("lock \(f.string(from: Date())) \(args[1]): \(s)\n", out); fflush(out)
}
func hex(_ v: UInt64) -> String { String(v, radix: 16) }
func locked() -> Bool { (CGSessionCopyCurrentDictionary() as? [String: Any])?["CGSSessionScreenIsLocked"] as? Bool == true }
func state() -> String { "locked \(locked()) hid \(hex(CGEventSource.flagsState(.hidSystemState).rawValue)) session \(hex(CGEventSource.flagsState(.combinedSessionState).rawValue)) secure input \(IsSecureEventInputEnabled())" }
switch args[1] {
case "hands":
    func key(_ code: CGKeyCode, _ down: Bool, _ flags: UInt64) {
        let e = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down)!
        e.flags = CGEventFlags(rawValue: flags); e.post(tap: .cghidEventTap); say("key \(code) \(down ? "down" : "up")"); usleep(40_000)
    }
    key(59, true, 0x40101); key(55, true, 0x140109); key(12, true, 0x140109); key(12, false, 0x140109)
    let from = Date()
    while !locked(), Date().timeIntervalSince(from) < 6 { usleep(20_000) }
    say("locked \(locked()) after \(Int(Date().timeIntervalSince(from) * 1000)) ms")
    sleep(2); say(state())
    key(55, false, 0x40101); key(59, false, 0x100)
    sleep(2); say(state())
    say("again, on the locked screen")
    key(59, true, 0x40101); key(55, true, 0x140109); usleep(500_000); key(55, false, 0x40101); key(59, false, 0x100)
    sleep(1)
default:
    var tap: CFMachPort?
    tap = CGEvent.tapCreate(tap: .cgSessionEventTap, place: .headInsertEventTap, options: .defaultTap, eventsOfInterest: CGEventMask(1) << CGEventType.flagsChanged.rawValue, callback: { _, type, e, _ in
        say("\(type == .flagsChanged ? "flags" : "type \(type.rawValue)") key \(e.getIntegerValueField(.keyboardEventKeycode)) \(hex(e.flags.rawValue)) from \(e.getIntegerValueField(.eventSourceUnixProcessID))")
        return Unmanaged.passUnretained(e)
    }, userInfo: nil)
    guard let tap else { say("no tap"); exit(1) }
    CFRunLoopAddSource(CFRunLoopGetMain(), CFMachPortCreateRunLoopSource(nil, tap, 0), .commonModes)
    for name in ["com.apple.screenIsLocked", "com.apple.screenIsUnlocked"] {
        DistributedNotificationCenter.default().addObserver(forName: NSNotification.Name(name), object: nil, queue: nil) { n in say("NOTIFICATION \(n.name.rawValue)") }
    }
    for name in ["com.apple.sessionagent.screenIsLocked", "com.apple.springboard.lockstate", "com.apple.screenIsLocked"] {
        CFNotificationCenterAddObserver(CFNotificationCenterGetDarwinNotifyCenter(), nil, { _, _, n, _, _ in say("DARWIN \(n!.rawValue)") }, name as CFString, nil, .deliverImmediately)
    }
    for name in [NSWorkspace.sessionDidResignActiveNotification, NSWorkspace.screensDidSleepNotification] {
        NSWorkspace.shared.notificationCenter.addObserver(forName: name, object: nil, queue: nil) { n in say("WORKSPACE \(n.name.rawValue)") }
    }
    var last = ""
    Timer.scheduledTimer(withTimeInterval: 0.1, repeats: true) { _ in
        let now = state() + " tap on \(CGEvent.tapIsEnabled(tap: tap))"
        if now != last { say(now); last = now }
    }
    NSApplication.shared.setActivationPolicy(.accessory)
    say("listening"); NSApplication.shared.run()
}
