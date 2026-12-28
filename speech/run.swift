import AVFoundation
import Foundation
import Speech

// TEMPORARY, never merged. Runs recordings through Microphonia's own speech code
// (SpeechEngine), then through its Medical style with Basic cleanup.
// usage: run <dictation|speech> <words.txt|-> <out.json> <recording>...
@main struct Run {
  static func main() async throws {
    setvbuf(stdout, nil, _IOLBF, 0)
    let a = Array(CommandLine.arguments.dropFirst())
    let dictation = a[0] == "dictation"
    var library = Library()
    library.cleanup = .rules
    if a[1] != "-" {
      library.terms = try String(contentsOfFile: a[1], encoding: .utf8).split(separator: "\n")
        .map { Term(phrase: String($0), enabled: true) }
    }
    let words = library.vocabulary(for: .medical)
    let out = URL(fileURLWithPath: a[2])
    let files = a.dropFirst(3).map { URL(fileURLWithPath: $0) }
    try await SpeechEngine.install(dictation: dictation)
    var texts = [String: [String: String]]()
    func save() throws {
      let encoder = JSONEncoder()
      encoder.outputFormatting = [.sortedKeys]
      try encoder.encode(texts).write(to: out)
    }
    var audio = 0.0
    var spent = 0.0
    var failed = 0
    for (n, file) in files.enumerated() {
      let id = file.deletingPathExtension().lastPathComponent
      let start = Date()
      do {
        let sound = try AVAudioFile(forReading: file)
        let raw = try await SpeechEngine.recognize(file, dictation: dictation, vocabulary: words)
        let seconds = Date().timeIntervalSince(start)
        let clean = await SpeechEngine.rewriteMeasured(raw, style: .medical, library: library)
        texts[id] = ["text": raw, "medical": clean.text, "engine": clean.engine, "seconds": String(format: "%.2f", seconds)]
        audio += Double(sound.length) / sound.processingFormat.sampleRate
        spent += seconds
      } catch {
        failed += 1
        texts[id] = ["text": "", "medical": "", "engine": "failed: \(error.localizedDescription)", "seconds": "0"]
      }
      if n % 50 == 49 { try save() }
    }
    try save()
    print(out.lastPathComponent, files.count, "recordings,", failed, "without text,", words.count, "words in the list,",
      String(format: "%.0f s of sound in %.0f s", audio, spent))
  }
}
