// A dictation microphone's buttons without the microphone: a USB device that
// macOS believes in, which reports what it is told. Needs root.
//   vhid commands-file      lines: "press", "release"; ends at "unplug"
import Foundation

setvbuf(stdout, nil, _IOLBF, 0)
let kit = dlopen("/System/Library/Frameworks/IOKit.framework/IOKit", RTLD_NOW)
func symbol<T>(_ name: String, _: T.Type) -> T? { dlsym(kit, name).map { unsafeBitCast($0, to: T.self) } }
typealias Create = @convention(c) (CFAllocator?, CFDictionary, UInt32) -> Unmanaged<AnyObject>?
typealias Send = @convention(c) (AnyObject, UnsafePointer<UInt8>, CFIndex) -> Int32
typealias SetQueue = @convention(c) (AnyObject, DispatchQueue) -> Void
typealias Activate = @convention(c) (AnyObject) -> Void

// As a Philips SpeechMike reports its buttons: nine bytes, of its maker's own kind.
let layout: [UInt8] = [
    0x06, 0xA0, 0xFF, 0x09, 0x01, 0xA1, 0x01, 0x09, 0x01, 0x15, 0x00, 0x26, 0xFF, 0x00,
    0x75, 0x08, 0x95, 0x09, 0x81, 0x02, 0xC0,
]
let about: [String: Any] = [
    "ReportDescriptor": Data(layout), "VendorID": 0x0911, "ProductID": 0x0C1C, "Transport": "USB",
    "Manufacturer": "Philips", "Product": "SpeechMike III (test)", "PrimaryUsagePage": 0xFFA0, "PrimaryUsage": 1,
    "SerialNumber": "aesplin-test",
]
guard let create = symbol("IOHIDUserDeviceCreateWithProperties", Create.self),
    let send = symbol("IOHIDUserDeviceHandleReport", Send.self) else { print("vhid: no such function"); exit(1) }
guard let device = create(nil, about as CFDictionary, 0)?.takeRetainedValue() else { print("vhid: macOS refused the device"); exit(1) }
if let setQueue = symbol("IOHIDUserDeviceSetDispatchQueue", SetQueue.self), let activate = symbol("IOHIDUserDeviceActivate", Activate.self) {
    setQueue(device, DispatchQueue(label: "vhid")); activate(device)
}
print("vhid: plugged in")
let file = CommandLine.arguments[1]
var done = 0
while true {
    let lines = ((try? String(contentsOfFile: file, encoding: .utf8)) ?? "").split(separator: "\n")
    for line in lines.dropFirst(done) {
        if line == "unplug" { print("vhid: unplugged"); exit(0) }
        let report: [UInt8] = [0x80, 0, 0, 0, 0, 0, 0, 0, line == "press" ? 1 : 0]
        print("vhid: \(line) \(send(device, report, report.count))")
    }
    done = lines.count
    usleep(10_000)
}
