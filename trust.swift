// Scratch: how an app that is running learns that its permission to type was
// given or taken back, and what its event tap does to the keyboard meanwhile.
//   trust NAME none|listen|active      (or: trust check)
import AppKit
import ApplicationServices
import Carbon

let args = CommandLine.arguments
if args.contains("check") {
    print("AX \(AXIsProcessTrusted() ? 1 : 0) post \(CGPreflightPostEventAccess() ? 1 : 0) listen \(CGPreflightListenEventAccess() ? 1 : 0)")
    exit(0)
}
let name = args[1], kind = args[2]
let out = fopen("/tmp/trust-\(name).txt", "a")!
let start = Date()
let lock = NSLock()
func say(_ s: String) {
    lock.lock(); defer { lock.unlock() }
    fputs(String(format: "trust %@ %6.2f %@\n", name, Date().timeIntervalSince(start), s), out); fflush(out)
}
func child() -> String {
    let p = Process(), pipe = Pipe()
    p.executableURL = Bundle.main.executableURL; p.arguments = ["check"]; p.standardOutput = pipe
    guard (try? p.run()) != nil else { return "no child" }
    let data = pipe.fileHandleForReading.readDataToEndOfFile(); p.waitUntilExit()
    return String(data: data, encoding: .utf8)!.trimmingCharacters(in: .whitespacesAndNewlines)
}
func canTap(_ option: CGEventTapOptions, _ mask: CGEventMask) -> Bool {
    guard let tap = CGEvent.tapCreate(tap: .cgSessionEventTap, place: .headInsertEventTap, options: option, eventsOfInterest: mask, callback: { _, _, e, _ in Unmanaged.passUnretained(e) }, userInfo: nil) else { return false }
    CFMachPortInvalidate(tap); return true
}
var tap: CFMachPort?
var keys = 0
func makeTap() -> Bool {
    let flags = CGEventMask(1) << CGEventType.flagsChanged.rawValue
    var mask = flags
    if kind == "active" { for t in [CGEventType.keyDown, .keyUp, .leftMouseDown, .leftMouseUp] { mask |= CGEventMask(1) << t.rawValue } }
    tap = CGEvent.tapCreate(tap: .cgSessionEventTap, place: .headInsertEventTap, options: kind == "active" ? .defaultTap : .listenOnly, eventsOfInterest: mask, callback: { _, type, e, _ in
        switch type {
        case .tapDisabledByTimeout: say("tap: disabled by timeout"); if let tap { CGEvent.tapEnable(tap: tap, enable: true) }
        case .tapDisabledByUserInput: say("tap: disabled by user input"); if let tap { CGEvent.tapEnable(tap: tap, enable: true) }
        case .flagsChanged:
            let pid = e.getIntegerValueField(.eventSourceUnixProcessID)
            say("flags key \(e.getIntegerValueField(.keyboardEventKeycode)) \(String(e.flags.rawValue, radix: 16)) from \(pid == Int64(getpid()) ? "itself" : "\(pid)")")
        default: keys += 1
        }
        return Unmanaged.passUnretained(e)
    }, userInfo: nil)
    guard let made = tap else { return false }
    CFRunLoopAddSource(CFRunLoopGetMain(), CFMachPortCreateRunLoopSource(nil, made, 0), .commonModes)
    CGEvent.tapEnable(tap: made, enable: true)
    if CGEvent.tapIsEnabled(tap: made) { return true }
    CFMachPortInvalidate(made); tap = nil
    return false
}
// As enigo pastes: Command down, V, Command up a tenth of a second later.
signal(SIGUSR1, SIG_IGN)
let asked = DispatchSource.makeSignalSource(signal: SIGUSR1, queue: DispatchQueue(label: "paste"))
asked.setEventHandler {
    say("pastes")
    let source = CGEventSource(stateID: .combinedSessionState)
    func key(_ code: CGKeyCode, _ down: Bool, _ flags: UInt64) {
        let e = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: down)!
        e.flags = CGEventFlags(rawValue: flags); e.post(tap: .cghidEventTap)
    }
    key(55, true, 0x100008); key(9, true, 0x100008); key(9, false, 0x100008); usleep(100_000); key(55, false, 0x100)
    say("pasted")
}
asked.resume()
DistributedNotificationCenter.default().addObserver(forName: NSNotification.Name("com.apple.accessibility.api"), object: nil, queue: nil) { n in say("NOTIFICATION \(n.name.rawValue) \(n.object ?? "")") }
for name in ["com.apple.tcc.access.changed", "com.apple.accessibility.api"] {
    CFNotificationCenterAddObserver(CFNotificationCenterGetDarwinNotifyCenter(), nil, { _, _, n, _, _ in say("DARWIN NOTIFICATION \(n!.rawValue)") }, name as CFString, nil, .deliverImmediately)
}
// A hot key of the system's own, which needs no permission: Option + Shift + V.
var ref: EventHotKeyRef?
var spec = [EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed)), EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyReleased))]
InstallEventHandler(GetApplicationEventTarget(), { _, e, _ in say("hot key \(GetEventKind(e) == UInt32(kEventHotKeyPressed) ? "pressed" : "let go")"); return noErr }, 2, &spec, nil, nil)
say("hot key registered: \(RegisterEventHotKey(9, UInt32(optionKey | shiftKey), EventHotKeyID(signature: 1, id: 1), GetApplicationEventTarget(), 0, &ref))")

Thread.detachNewThread {
    var last = ""
    let rare = CGEventMask(1) << CGEventType.tabletProximity.rawValue
    while true {
        let state = "AX \(AXIsProcessTrusted() ? 1 : 0) post \(CGPreflightPostEventAccess() ? 1 : 0) listen \(CGPreflightListenEventAccess() ? 1 : 0) | can tap: listening \(canTap(.listenOnly, rare) ? 1 : 0) active \(canTap(.defaultTap, rare) ? 1 : 0) | its tap on \(tap.map { CGEvent.tapIsEnabled(tap: $0) ? "yes" : "no" } ?? "-") | a new process: \(child())"
        if state != last { say(state); last = state }
        if tap == nil, kind != "none" { DispatchQueue.main.async { if tap == nil, makeTap() { say("tap made") } } }
        usleep(300_000)
    }
}
let app = NSApplication.shared
app.setActivationPolicy(.accessory)
app.run()
