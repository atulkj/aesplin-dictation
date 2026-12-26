// The clipboard for the self-test, from a process of its own: inside Aesplin it
// may be used on the main thread only, and the test runs on others.
//   clip.txt                how often the clipboard has changed
//   clip.write, clip.read   what the self-test asks for; gone once it is done
//   clip.out                what the clipboard held, or no file
import AppKit

let folder = CommandLine.arguments[1]
let files = FileManager.default
let board = NSPasteboard.general
var known = -1

func tell() {
    let count = board.changeCount
    guard count != known else { return }
    known = count
    try? String(count).write(toFile: folder + "/clip.txt", atomically: true, encoding: .utf8)
}

while !files.fileExists(atPath: folder + "/stop") {
    autoreleasepool {
        if let text = try? String(contentsOfFile: folder + "/clip.write", encoding: .utf8) {
            board.clearContents()
            board.setString(text, forType: .string)
            tell()
            try? files.removeItem(atPath: folder + "/clip.write")
        }
        if files.fileExists(atPath: folder + "/clip.read") {
            try? files.removeItem(atPath: folder + "/clip.out")
            try? board.string(forType: .string)?.write(
                toFile: folder + "/clip.out", atomically: true, encoding: .utf8)
            try? files.removeItem(atPath: folder + "/clip.read")
        }
        tell()
    }
    usleep(2000)
}
