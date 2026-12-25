// Finds out what macOS lets an ordinary app do. Scratch code, never shipped.
import AppKit
import Carbon
import ApplicationServices
import AVFoundation
import CoreAudio
import IOKit.hid
import IOKit.hidsystem

setvbuf(stdout, nil, _IOLBF, 0)
let args = Array(CommandLine.arguments.dropFirst())
var out: FileHandle? = nil
if let i = args.firstIndex(of: "--out") {
    FileManager.default.createFile(atPath: args[i + 1], contents: nil)
    out = FileHandle(forWritingAtPath: args[i + 1])
}
func say(_ s: String) {
    print(s)
    out?.write((s + "\n").data(using: .utf8)!)
}
func ms(_ body: () -> Void) -> String {
    let t = DispatchTime.now().uptimeNanoseconds
    body()
    return String(format: "%.1f ms", Double(DispatchTime.now().uptimeNanoseconds - t) / 1e6)
}
func symbol<T>(_ name: String, _ type: T.Type, _ handle: UnsafeMutableRawPointer? = UnsafeMutableRawPointer(bitPattern: -2)) -> T? {
    guard let p = dlsym(handle, name) else { return nil }
    return unsafeBitCast(p, to: type)
}

func perms() {
    say("AXIsProcessTrusted \(AXIsProcessTrusted())")
    say("CGPreflightListenEventAccess \(CGPreflightListenEventAccess())")
    say("CGPreflightPostEventAccess \(CGPreflightPostEventAccess())")
    say("CGPreflightScreenCaptureAccess \(CGPreflightScreenCaptureAccess())")
    say("IOHIDCheckAccess listen \(IOHIDCheckAccess(kIOHIDRequestTypeListenEvent).rawValue) post \(IOHIDCheckAccess(kIOHIDRequestTypePostEvent).rawValue) (0 granted, 1 denied, 2 unknown)")
    say("microphone \(AVCaptureDevice.authorizationStatus(for: .audio).rawValue) (3 = allowed)")
    for name in ["kAXTrustedCheckOptionTargetBundleIdentifier", "kAXTrustedCheckTargetAllApplications"] {
        say("\(name) exists \(dlsym(UnsafeMutableRawPointer(bitPattern: -2), name) != nil)")
    }
}

func clipboard() {
    let board = NSPasteboard.general
    var text: String? = nil
    let took = ms { text = board.string(forType: .string) }
    say("read \(text ?? "nil") in \(took), changeCount \(board.changeCount)")
    if board.responds(to: NSSelectorFromString("accessBehavior")) {
        say("accessBehavior \(board.value(forKey: "accessBehavior") ?? "?") (0 default, 1 ask, 2 always allow, 3 always deny)")
    } else { say("no accessBehavior") }
    let again = ms { text = board.string(forType: .string) }
    say("read again \(text ?? "nil") in \(again)")
}

// --- Media -----------------------------------------------------------------
func audioProcesses() -> [(pid: pid_t, bundle: String)] {
    var address = AudioObjectPropertyAddress(mSelector: AudioObjectPropertySelector(0x70727323) /* 'prs#' */, mScope: kAudioObjectPropertyScopeGlobal, mElement: 0)
    var size: UInt32 = 0
    guard AudioObjectGetPropertyDataSize(AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size) == 0 else { return [] }
    var ids = [AudioObjectID](repeating: 0, count: Int(size) / 4)
    AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size, &ids)
    return ids.compactMap { id in
        func number(_ selector: UInt32) -> UInt32 {
            var a = AudioObjectPropertyAddress(mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal, mElement: 0)
            var v: UInt32 = 0, s: UInt32 = 4
            AudioObjectGetPropertyData(id, &a, 0, nil, &s, &v)
            return v
        }
        guard number(0x7069726f) /* 'piro' running output */ != 0 else { return nil }
        let pid = pid_t(bitPattern: number(0x70706964)) /* 'ppid' */
        var a = AudioObjectPropertyAddress(mSelector: 0x70626964 /* 'pbid' */, mScope: kAudioObjectPropertyScopeGlobal, mElement: 0)
        var name: Unmanaged<CFString>? = nil
        var s = UInt32(MemoryLayout<CFString?>.size)
        AudioObjectGetPropertyData(id, &a, 0, nil, &s, &name)
        return (pid, (name?.takeRetainedValue() as String?) ?? "?")
    }
}

func media(_ command: String) {
    say("playing: \(audioProcesses())")
    let handle = dlopen("/System/Library/PrivateFrameworks/MediaRemote.framework/MediaRemote", RTLD_NOW)
    say("MediaRemote loaded \(handle != nil)")
    typealias IsPlaying = @convention(c) (DispatchQueue, @escaping @convention(block) (Bool) -> Void) -> Void
    typealias Send = @convention(c) (Int, NSDictionary?) -> Bool
    typealias Info = @convention(c) (DispatchQueue, @escaping @convention(block) (NSDictionary?) -> Void) -> Void
    if let isPlaying = symbol("MRMediaRemoteGetNowPlayingApplicationIsPlaying", IsPlaying.self, handle) {
        let done = DispatchSemaphore(value: 0)
        isPlaying(DispatchQueue.global()) { say("MediaRemote says playing: \($0)"); done.signal() }
        if done.wait(timeout: .now() + 2) == .timedOut { say("MediaRemote gave no answer about playing") }
    }
    if let info = symbol("MRMediaRemoteGetNowPlayingInfo", Info.self, handle) {
        let done = DispatchSemaphore(value: 0)
        info(DispatchQueue.global()) { say("MediaRemote info keys: \($0?.count ?? -1)"); done.signal() }
        if done.wait(timeout: .now() + 2) == .timedOut { say("MediaRemote gave no info") }
    }
    if let send = symbol("MRMediaRemoteSendCommand", Send.self, handle) {
        let number = ["play": 0, "pause": 1][command] ?? 1
        say("send \(command): \(send(number, nil))")
        for wait in [0.1, 0.3, 0.6, 1.0, 2.0] {
            Thread.sleep(forTimeInterval: wait)
            say("  then playing: \(audioProcesses())")
        }
    }
}

// --- Accessibility ----------------------------------------------------------
func copy(_ e: AXUIElement, _ a: String) -> (AnyObject?, AXError) {
    var v: CFTypeRef? = nil
    let r = AXUIElementCopyAttributeValue(e, a as CFString, &v)
    return (v, r)
}
func param(_ e: AXUIElement, _ a: String, _ p: CFTypeRef) -> (AnyObject?, AXError) {
    var v: CFTypeRef? = nil
    let r = AXUIElementCopyParameterizedAttributeValue(e, a as CFString, p, &v)
    return (v, r)
}
func names(_ e: AXUIElement, _ parameterized: Bool) -> [String] {
    var n: CFArray? = nil
    if parameterized { AXUIElementCopyParameterizedAttributeNames(e, &n) } else { AXUIElementCopyAttributeNames(e, &n) }
    return (n as? [String]) ?? []
}
func ax(_ label: String) {
    let front = NSWorkspace.shared.frontmostApplication
    let pid = front?.processIdentifier ?? 0
    say("== \(label): front \(front?.localizedName ?? "?") pid \(pid)")
    let app = AXUIElementCreateApplication(pid)
    AXUIElementSetMessagingTimeout(AXUIElementCreateSystemWide(), 0.5) // for this whole program
    say("asked the whole system: \(copy(AXUIElementCreateSystemWide(), "AXFocusedUIElement").1.rawValue)")
    var focused: AnyObject? = nil
    var error = AXError.success
    var took = ms { (focused, error) = copy(app, "AXFocusedUIElement") }
    say("app focus: \(error.rawValue) in \(took)")
    if focused == nil {
        took = ms { let (role, e) = copy(app, "AXRole"); say("  role \(role ?? "nil" as AnyObject) \(e.rawValue)") }
        for wait in [0.05, 0.1, 0.2, 0.5, 1.0] {
            Thread.sleep(forTimeInterval: wait)
            (focused, error) = copy(app, "AXFocusedUIElement")
            say("  after role and \(wait) s more: \(error.rawValue)")
            if focused != nil { break }
        }
    }
    guard let f = focused else { return }
    let e = f as! AXUIElement
    var settable: DarwinBoolean = false
    let asked = AXUIElementIsAttributeSettable(e, "AXValue" as CFString, &settable)
    say("AXValue can be changed: \(settable) \(asked.rawValue)")
    AXUIElementIsAttributeSettable(e, "AXSelectedTextRange" as CFString, &settable)
    say("AXSelectedTextRange can be changed: \(settable)")
    if let w = copy(app, "AXFocusedWindow").0 {
        var p = CGPoint.zero, z = CGSize.zero
        if let v = copy(w as! AXUIElement, "AXPosition").0 { AXValueGetValue(v as! AXValue, .cgPoint, &p) }
        if let v = copy(w as! AXUIElement, "AXSize").0 { AXValueGetValue(v as! AXValue, .cgSize, &z) }
        say("window \(p) \(z)")
    }
    say("role \(copy(e, "AXRole").0 ?? "nil" as AnyObject) subrole \(copy(e, "AXSubrole").0 ?? "nil" as AnyObject) secure input \(IsSecureEventInputEnabled())")
    let attributes = names(e, false), parameterized = names(e, true)
    say("text attributes: \(attributes.filter { $0.contains("Text") || $0.contains("Value") || $0.contains("Insertion") || $0.contains("Editable") || $0.contains("Characters") })")
    say("parameterized: \(parameterized)")
    var range = CFRange(location: -1, length: -1)
    took = ms {
        let (v, r) = copy(e, "AXSelectedTextRange")
        if let v = v { AXValueGetValue(v as! AXValue, .cfRange, &range) }
        say("AXSelectedTextRange \(r.rawValue) \(range.location),\(range.length)")
    }
    say("  took \(took)")
    if range.location >= 0 {
        var want = CFRange(location: max(0, range.location - 10), length: min(10, range.location))
        let value = AXValueCreate(.cfRange, &want)!
        took = ms { let (s, r) = param(e, "AXStringForRange", value); say("AXStringForRange \(r.rawValue) \(s.map { "\"\($0)\"" } ?? "nil")") }
        say("  took \(took)")
        for (from, length) in [(range.location, 0), (range.location, 1), (max(0, range.location - 1), 1)] {
            var r2 = CFRange(location: from, length: length)
            let (b, r) = param(e, "AXBoundsForRange", AXValueCreate(.cfRange, &r2)!)
            var rect = CGRect.null
            if let b = b { AXValueGetValue(b as! AXValue, .cgRect, &rect) }
            say("AXBoundsForRange(\(from),\(length)) \(r.rawValue) \(rect)")
        }
    }
    let value = copy(e, "AXValue").0
    say("AXValue \(value.map { "\"\("\($0)".prefix(60))\"" } ?? "nil")")
    let (marker, r) = copy(e, "AXSelectedTextMarkerRange")
    say("AXSelectedTextMarkerRange \(r.rawValue) \(marker != nil)")
    if let marker = marker {
        let (b, r3) = param(e, "AXBoundsForTextMarkerRange", marker)
        var rect = CGRect.null
        if let b = b { AXValueGetValue(b as! AXValue, .cgRect, &rect) }
        say("AXBoundsForTextMarkerRange \(r3.rawValue) \(rect)")
    }
    var frame = CGRect.null
    if let v = copy(e, "AXFrame").0 { AXValueGetValue(v as! AXValue, .cgRect, &frame) }
    say("AXFrame \(frame)")
}

/// Puts the cursor in a few places and asks where each is.
func places(_ label: String) {
    AXUIElementSetMessagingTimeout(AXUIElementCreateSystemWide(), 0.5)
    let front = NSWorkspace.shared.frontmostApplication
    say("== \(label): front \(front?.localizedName ?? "?")")
    let app = AXUIElementCreateApplication(front?.processIdentifier ?? 0)
    var focused: AnyObject? = nil
    for attempt in 0..<20 {
        focused = copy(app, "AXFocusedUIElement").0
        if focused != nil { say("focus after \(attempt) more tries"); break }
        _ = copy(app, "AXRole")
        Thread.sleep(forTimeInterval: 0.1)
    }
    guard let f = focused else { say("no focus"); return }
    let e = f as! AXUIElement
    say("role \(copy(e, "AXRole").0 ?? "nil" as AnyObject) subrole \(copy(e, "AXSubrole").0 ?? "nil" as AnyObject)")
    var settable: DarwinBoolean = false
    AXUIElementIsAttributeSettable(e, "AXValue" as CFString, &settable)
    let text = (copy(e, "AXValue").0 as? String) ?? ""
    let length = (text as NSString).length
    say("can change \(settable) length \(length) characters \(copy(e, "AXNumberOfCharacters").0 ?? "nil" as AnyObject) text \(text.debugDescription.prefix(120))")
    var frame = CGRect.null
    if let v = copy(e, "AXFrame").0 { AXValueGetValue(v as! AXValue, .cgRect, &frame) }
    say("frame \(frame)")
    func rect(_ at: Int, _ n: Int) -> String {
        var r = CFRange(location: at, length: n)
        let (b, error) = param(e, "AXBoundsForRange", AXValueCreate(.cfRange, &r)!)
        guard let b = b else { return "error \(error.rawValue)" }
        var rect = CGRect.null
        AXValueGetValue(b as! AXValue, .cgRect, &rect)
        return String(format: "%.0f,%.0f %.0fx%.0f", rect.minX, rect.minY, rect.width, rect.height)
    }
    let firstBreak = (text as NSString).range(of: "\n").location
    for at in Set([0, 5, firstBreak == NSNotFound ? 7 : firstBreak, firstBreak == NSNotFound ? 8 : firstBreak + 1, length - 1, length]).sorted() where at >= 0 && at <= length {
        var r = CFRange(location: at, length: 0)
        let set = AXUIElementSetAttributeValue(e, "AXSelectedTextRange" as CFString, AXValueCreate(.cfRange, &r)!)
        Thread.sleep(forTimeInterval: 0.15)
        var now = CFRange(location: -1, length: -1)
        if let v = copy(e, "AXSelectedTextRange").0 { AXValueGetValue(v as! AXValue, .cfRange, &now) }
        var w = CFRange(location: max(0, at - 4), length: min(4, at))
        let before = param(e, "AXStringForRange", AXValueCreate(.cfRange, &w)!)
        var marker = "-"
        if let m = copy(e, "AXSelectedTextMarkerRange").0 {
            let (b, error) = param(e, "AXBoundsForTextMarkerRange", m)
            var rect = CGRect.null
            if let b = b { AXValueGetValue(b as! AXValue, .cgRect, &rect) }
            marker = b == nil ? "error \(error.rawValue)" : String(format: "%.0f,%.0f %.0fx%.0f", rect.minX, rect.minY, rect.width, rect.height)
        }
        say("cursor \(at) marker \(marker) (set \(set.rawValue), is \(now.location)): empty \(rect(at, 0)) | after \(rect(at, 1)) | before \(at > 0 ? rect(at - 1, 1) : "-") | text before \((before.0 as? String)?.debugDescription ?? "nil \(before.1.rawValue)")")
    }
}
func ask() {
    say("request post event: \(CGRequestPostEventAccess())")
    Thread.sleep(forTimeInterval: 6)
}
func prompt() {
    let options = [kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary
    say("AX with prompt: \(AXIsProcessTrustedWithOptions(options))")
    Thread.sleep(forTimeInterval: 6)
}
/// Switches a browser's fuller answers on, and times how long until the cursor's place is known.
func enhance(_ name: String, _ on: Bool) {
    AXUIElementSetMessagingTimeout(AXUIElementCreateSystemWide(), 0.5)
    let front = NSWorkspace.shared.frontmostApplication
    let app = AXUIElementCreateApplication(front?.processIdentifier ?? 0)
    say("\(name) of \(front?.localizedName ?? "?") was \(copy(app, name).0.map { "\($0)" } ?? "nil"), \(copy(app, name).1.rawValue)")
    let took = ms { say("set \(name) \(on): \(AXUIElementSetAttributeValue(app, name as CFString, on as CFBoolean).rawValue)") }
    say("  took \(took)")
    let start = Date()
    for _ in 0..<60 {
        if let f = copy(app, "AXFocusedUIElement").0 {
            let e = f as! AXUIElement
            var r = CFRange(location: 0, length: 1)
            let (b, _) = param(e, "AXBoundsForRange", AXValueCreate(.cfRange, &r)!)
            var rect = CGRect.null
            if let b = b { AXValueGetValue(b as! AXValue, .cgRect, &rect) }
            if !rect.isNull && rect.width > 0 { say("place known after \(Int(Date().timeIntervalSince(start) * 1000)) ms: \(rect)"); return }
        }
        Thread.sleep(forTimeInterval: 0.05)
    }
    say("place still not known after \(Int(Date().timeIntervalSince(start) * 1000)) ms")
}

// --- A made-up SpeechMike ----------------------------------------------------
func hid() {
    // Vendor page FFA0, usage 1, 9-byte input reports: as SpeechMikes send.
    let descriptor: [UInt8] = [0x06, 0xA0, 0xFF, 0x09, 0x01, 0xA1, 0x01, 0x09, 0x02, 0x15, 0x00, 0x26, 0xFF, 0x00, 0x75, 0x08, 0x95, 0x09, 0x81, 0x02, 0xC0]
    let properties: [String: Any] = [
        "ReportDescriptor": Data(descriptor), "VendorID": 0x0911, "ProductID": 0x0c1c,
        "Product": "SpeechMike III test", "Manufacturer": "Philips test", "Transport": "USB",
    ]
    typealias Create = @convention(c) (CFAllocator?, CFDictionary, UInt32) -> Unmanaged<AnyObject>?
    typealias Report = @convention(c) (AnyObject, UInt64, UnsafePointer<UInt8>, Int) -> Int32
    guard let create = symbol("IOHIDUserDeviceCreateWithProperties", Create.self),
        let handle = symbol("IOHIDUserDeviceHandleReportWithTimeStamp", Report.self) else { say("no IOHIDUserDevice"); return }
    guard let device = create(kCFAllocatorDefault, properties as CFDictionary, 0)?.takeRetainedValue() else { say("IOHIDUserDevice refused"); return }
    say("made a device: \(device)")
    Thread.sleep(forTimeInterval: 1)
    let seconds = args.count > 1 ? Double(args[1]) ?? 5 : 5
    let end = Date().addingTimeInterval(seconds)
    var down = false
    while Date() < end {
        down.toggle()
        let report: [UInt8] = [0x80, 0, 0, 0, 0, 0, 0, 0, down ? 1 : 0]
        let r = handle(device, mach_absolute_time(), report, report.count)
        say("report \(down ? "down" : "up"): \(String(format: "%08x", r))")
        Thread.sleep(forTimeInterval: 0.5)
    }
}
func hidlist() {
    let manager = IOHIDManagerCreate(kCFAllocatorDefault, 0)
    IOHIDManagerSetDeviceMatching(manager, nil)
    let devices = (IOHIDManagerCopyDevices(manager) as? Set<IOHIDDevice>) ?? []
    for d in devices {
        func p(_ k: String) -> String { IOHIDDeviceGetProperty(d, k as CFString).map { "\($0)" } ?? "-" }
        let open = IOHIDDeviceOpen(d, 0)
        IOHIDDeviceClose(d, 0)
        let seize = IOHIDDeviceOpen(d, IOOptionBits(kIOHIDOptionsTypeSeizeDevice))
        IOHIDDeviceClose(d, 0)
        say("HID \(p("Product")) \(p("VendorID")):\(p("ProductID")) usage \(p("PrimaryUsagePage")):\(p("PrimaryUsage")) open \(String(format: "%08x", open)) seize \(String(format: "%08x", seize))")
    }
}

switch args.first ?? "" {
case "perms": perms()
case "clipboard": clipboard()
case "media": media(args.count > 1 ? args[1] : "pause")
case "audio": say("playing: \(audioProcesses())")
case "ax": ax(args.count > 1 ? args[1] : "")
case "places": places(args.count > 1 ? args[1] : "")
case "ask": ask()
case "prompt": prompt()
case "enhance": enhance(args[1], args[2] == "on")
case "role":
    let app = AXUIElementCreateApplication(NSWorkspace.shared.frontmostApplication?.processIdentifier ?? 0)
    say("the app's role \(copy(app, "AXRole").0.map { "\($0)" } ?? "nil") \(copy(app, "AXRole").1.rawValue)")
case "click":
    let at = CGPoint(x: Double(args[1])!, y: Double(args[2])!)
    for kind in [CGEventType.leftMouseDown, .leftMouseUp] { CGEvent(mouseEventSource: nil, mouseType: kind, mouseCursorPosition: at, mouseButton: .left)?.post(tap: .cghidEventTap); usleep(40000) }
    say("clicked \(at)")
case "hid": hid()
case "hidlist": hidlist()
default: say("nothing to do")
}
