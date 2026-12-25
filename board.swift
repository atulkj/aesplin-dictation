// Does it end an app to look at the clipboard from other threads while the main
// thread uses it? That is what the self-test did. Scratch code, never shipped.
import AppKit

setvbuf(stdout, nil, _IOLBF, 0)
let watchers = Int(CommandLine.arguments[1])!
final class Owner: NSObject {
    @objc func pasteboard(_ board: NSPasteboard, provideDataForType type: NSPasteboard.PasteboardType) {
        board.setString("the chest pain", forType: type)
    }
}
let board = NSPasteboard.general
var owner: Owner?
var written = 0
var looked = [Int](repeating: 0, count: 8)
for number in 0..<watchers {
    Thread.detachNewThread {
        while true { autoreleasepool { _ = NSPasteboard.general.changeCount }; looked[number] += 1; usleep(2000) }
    }
}
Timer.scheduledTimer(withTimeInterval: 0.02, repeats: true) { _ in
    owner = Owner()
    board.declareTypes([.string, NSPasteboard.PasteboardType("org.nspasteboard.ConcealedType")], owner: owner)
    _ = board.string(forType: .string)
    written += 1
}
Timer.scheduledTimer(withTimeInterval: 10, repeats: true) { _ in
    print("written \(written) times, looked at \(looked.reduce(0, +)) times")
}
DispatchQueue.main.asyncAfter(deadline: .now() + 60) { print("no crash"); exit(0) }
RunLoop.main.run()
