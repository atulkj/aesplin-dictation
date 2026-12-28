import AVFoundation
import Foundation
import Speech

// TEMPORARY, never merged: which of Apple's recognisers work on this Mac, and what they write.
@main struct Try {
  static func main() async {
    setvbuf(stdout, nil, _IOLBF, 0)
    print("SpeechTranscriber.isAvailable:", SpeechTranscriber.isAvailable)
    print("speech locales:", await SpeechTranscriber.supportedLocales.map(\.identifier).sorted().joined(separator: " "))
    print("speech installed:", await SpeechTranscriber.installedLocales.map(\.identifier).sorted().joined(separator: " "))
    print("dictation locales:", await DictationTranscriber.supportedLocales.map(\.identifier).sorted().joined(separator: " "))
    print("dictation installed:", await DictationTranscriber.installedLocales.map(\.identifier).sorted().joined(separator: " "))
    print("cleanup:", SpeechEngine.readiness)
    let files = CommandLine.arguments.dropFirst().map { URL(fileURLWithPath: $0) }
    for dictation in [true, false] {
      let name = dictation ? "dictation" : "speech"
      do {
        let start = Date()
        try await SpeechEngine.install(dictation: dictation)
        print(name, "installed in", Date().timeIntervalSince(start))
      } catch {
        print(name, "could not be installed:", error)
        continue
      }
      for file in files {
        let start = Date()
        do {
          let text = try await SpeechEngine.recognize(file, dictation: dictation)
          print(name, file.lastPathComponent, String(format: "%.2f s", Date().timeIntervalSince(start)), text)
        } catch {
          print(name, file.lastPathComponent, "failed:", error)
        }
      }
    }
  }
}
