// A second screen as sharp as a MacBook's (two pixels to a point), right of the
// first, until this program ends. CGVirtualDisplay is Apple's own, undocumented.
import AppKit

setvbuf(stdout, nil, _IOLBF, 0)
@objc protocol Descriptor { @objc optional var x: Int { get } }
func make(_ name: String) -> NSObject? { (NSClassFromString(name) as? NSObject.Type)?.init() }
let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
guard let descriptor = make("CGVirtualDisplayDescriptor"), let settings = make("CGVirtualDisplaySettings"),
    let displayClass = NSClassFromString("CGVirtualDisplay") as? NSObject.Type,
    let modeClass = NSClassFromString("CGVirtualDisplayMode") as? NSObject.Type else { print("display: not on this macOS"); exit(1) }
descriptor.setValue(DispatchQueue.main, forKey: "queue")
descriptor.setValue("Aesplin test screen", forKey: "name")
descriptor.setValue(3024, forKey: "maxPixelsWide")
descriptor.setValue(1964, forKey: "maxPixelsHigh")
descriptor.setValue(NSValue(size: NSSize(width: 302, height: 196)), forKey: "sizeInMillimeters")
descriptor.setValue(0x1234, forKey: "productID")
descriptor.setValue(0x3456, forKey: "vendorID")
descriptor.setValue(1, forKey: "serialNum")
typealias NewDisplay = @convention(c) (AnyObject, Selector, AnyObject) -> Unmanaged<AnyObject>?
typealias NewMode = @convention(c) (AnyObject, Selector, UInt32, UInt32, Double) -> Unmanaged<AnyObject>?
typealias Apply = @convention(c) (AnyObject, Selector, AnyObject) -> Bool
func method<T>(_ c: AnyClass, _ s: String, _: T.Type) -> T? { class_getInstanceMethod(c, NSSelectorFromString(s)).map { unsafeBitCast(method_getImplementation($0), to: T.self) } }
func alloc(_ c: AnyClass) -> AnyObject { (c as AnyObject).perform(NSSelectorFromString("alloc"))!.takeUnretainedValue() }
guard let newDisplay = method(displayClass, "initWithDescriptor:", NewDisplay.self),
    let newMode = method(modeClass, "initWithWidth:height:refreshRate:", NewMode.self),
    let apply = method(displayClass, "applySettings:", Apply.self),
    let display = newDisplay(alloc(displayClass), NSSelectorFromString("initWithDescriptor:"), descriptor)?.takeUnretainedValue(),
    let mode = newMode(alloc(modeClass), NSSelectorFromString("initWithWidth:height:refreshRate:"), 1512, 982, 60)?.takeUnretainedValue()
else { print("display: couldn't be made"); exit(1) }
settings.setValue(1, forKey: "hiDPI")
settings.setValue([mode], forKey: "modes")
print("display: \(apply(display, NSSelectorFromString("applySettings:"), settings))")
Timer.scheduledTimer(withTimeInterval: 2, repeats: false) { _ in
    for s in NSScreen.screens { print("display: \(s.localizedName) \(s.frame) at \(s.backingScaleFactor)x") }
}
app.run()
