// Keeps Parakeet Ultra loaded and transcribes the audio it's handed.
//
//   notabo-parakeet <model folder>
//
// In (stdin):   UInt32 id, UInt32 sample count, then that many Int16 samples
//               (16 kHz mono, little-endian), repeated.
// Out (stdout): one JSON object per line. {"ready":true} once the model is
//               loaded, then {"id":1,"words":[["Hello",0.32,0.64]]} for each
//               request, in order, or {"id":1,"error":"…"}.
//
// Nothing is written to disk or sent anywhere. Ends when stdin closes.

import FluidAudio
import Foundation

struct Reply: Encodable {
    struct Word: Encodable {
        let text: String
        let start: Double
        let end: Double
        func encode(to encoder: Encoder) throws {
            var c = encoder.unkeyedContainer()
            try c.encode(text)
            try c.encode(start)
            try c.encode(end)
        }
    }
    var id: UInt32?
    var ready: Bool?
    var words: [Word]?
    var error: String?
}

func send(_ reply: Reply) {
    guard var line = try? JSONEncoder().encode(reply) else { return }
    line.append(0x0A)
    FileHandle.standardOutput.write(line)
}

/// Exactly `count` bytes, or nil at the end of the input.
func read(_ count: Int) -> Data? {
    var data = Data()
    while data.count < count {
        guard let more = try? FileHandle.standardInput.read(upToCount: count - data.count), !more.isEmpty
        else { return nil }
        data.append(more)
    }
    return data
}

/// Words from tokens: a new word starts at a token that begins with a space.
func words(_ tokens: [TokenTiming]) -> [Reply.Word] {
    var out: [Reply.Word] = []
    for t in tokens where !t.token.contains("<unk>") {
        let text = t.token.replacingOccurrences(of: "\u{2581}", with: " ")
        if text.hasPrefix(" ") || out.isEmpty {
            out.append(.init(text: text.trimmingCharacters(in: .whitespaces), start: t.startTime, end: t.endTime))
        } else if let last = out.popLast() {
            out.append(.init(text: last.text + text, start: last.start, end: t.endTime))
        }
    }
    return out.filter { !$0.text.isEmpty }
}

guard CommandLine.arguments.count == 2 else {
    FileHandle.standardError.write(Data("usage: notabo-parakeet <model folder>\n".utf8))
    exit(2)
}

let manager = AsrManager(config: .default)
do {
    // Only what's in the folder: never downloads.
    let models = try AsrModels.loadLocal(
        from: URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true), version: .ultra)
    try await manager.loadModels(models)
} catch {
    send(Reply(error: "The speech model couldn't be loaded: \(error.localizedDescription)"))
    exit(1)
}
send(Reply(ready: true))

/// Half a second of silence after the speech: cut off abruptly, the model can
/// make up a word. Very short audio is padded to a second.
let tail = 8_000
let shortest = 16_000

while let head = read(8) {
    let id = head.withUnsafeBytes { UInt32(littleEndian: $0.loadUnaligned(fromByteOffset: 0, as: UInt32.self)) }
    let count = head.withUnsafeBytes { UInt32(littleEndian: $0.loadUnaligned(fromByteOffset: 4, as: UInt32.self)) }
    guard let bytes = read(Int(count) * 2) else { break }
    var samples = bytes.withUnsafeBytes { raw in
        raw.bindMemory(to: Int16.self).map { Float(Int16(littleEndian: $0)) / 32_768 }
    }
    samples += [Float](repeating: 0, count: max(tail, shortest - samples.count))
    do {
        var state = TdtDecoderState.make(decoderLayers: await manager.decoderLayerCount)
        let result = try await manager.transcribe(samples, decoderState: &state)
        send(Reply(id: id, words: words(result.tokenTimings ?? [])))
    } catch {
        send(Reply(id: id, error: error.localizedDescription))
    }
}
