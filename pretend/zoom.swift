// A pretend Zoom meeting for tests: the window, labels and microphone use that
// Notabo looks for in Zoom, and nothing else. Labels are copied by hand from a
// real meeting, on purpose: if they came from Notabo's code, the test would
// only check itself. It has its own bundle ID, so macOS never mixes it up with
// the real Zoom.
//   "Pretend Zoom" <call.json> <folder with line-N.wav>
import AVFoundation
import AppKit

struct Call: Decodable {
    struct Person: Decodable { let name: String; let leaves: Double? }
    struct Line: Decodable { let who: String; let at: Double }
    let lobby: Double, length: Double
    let people: [Person], lines: [Line]
}

let args = CommandLine.arguments
let call = try! JSONDecoder().decode(Call.self, from: Data(contentsOf: URL(fileURLWithPath: args[1])))
let folder = URL(fileURLWithPath: args[2])
let events = folder.appendingPathComponent("events.jsonl")
try! Data().write(to: events)
let file = try! FileHandle(forWritingTo: events)

/// Writes down what happened, and when.
func log(_ event: String, _ who: String? = nil) {
    var e: [String: Any] = ["at": Int(Date().timeIntervalSince1970 * 1000), "event": event]
    e["who"] = who
    file.write(try! JSONSerialization.data(withJSONObject: e, options: .sortedKeys) + Data("\n".utf8))
}

func after(_ seconds: Double, _ work: @escaping () -> Void) {
    DispatchQueue.main.asyncAfter(deadline: .now() + seconds, execute: work)
}

/// Notabo types by setting the box's value, which AppKit doesn't report.
final class ChatBox: NSTextView {
    var changed: (String) -> Void = { _ in }
    override func setAccessibilityValue(_ value: Any?) {
        string = value as? String ?? ""
        changed(string)
    }
}

final class Meeting: NSObject, AVAudioPlayerDelegate {
    let window = NSWindow(
        contentRect: NSRect(x: 60, y: 120, width: 560, height: 360), styleMask: [.titled],
        backing: .buffered, defer: false)
    let mic = AVAudioEngine()
    let chat = NSStackView()
    let history = NSStackView()
    let box = ChatBox(frame: NSRect(x: 0, y: 0, width: 300, height: 40))
    lazy var toggle = button("Open chat panel ", #selector(toggleChat))
    lazy var sendButton = button("Send", #selector(send))
    var here = call.people.map(\.name)
    var players: [AVAudioPlayer: String] = [:]

    func button(_ label: String, _ action: Selector?) -> NSButton {
        let b = NSButton(title: label, target: self, action: action)
        b.setAccessibilityLabel(label)
        return b
    }

    func start() {
        // The user's own side: a real microphone in use, sent nowhere.
        mic.inputNode.installTap(onBus: 0, bufferSize: 4096, format: nil) { _, _ in }
        do { try mic.start() } catch { log("error", "microphone: \(error)") }
        log("lobby")
        after(call.lobby, join)
    }

    func join() {
        window.title = "Zoom Meeting"
        history.setAccessibilityElement(true)
        history.setAccessibilityRole(.table)
        history.orientation = .vertical
        box.setAccessibilityLabel("Message everyone, Shift+Command+E")
        box.changed = { [weak self] in self?.sendButton.isEnabled = !$0.isEmpty }
        box.widthAnchor.constraint(equalToConstant: 300).isActive = true
        box.heightAnchor.constraint(equalToConstant: 40).isActive = true
        sendButton.isEnabled = false
        chat.orientation = .vertical
        let people = button("Open participants panel, closed, \(here.count + 1) participants", nil)
        let all = NSStackView(views: [
            NSTextField(labelWithString: "Pretend call for testing Notabo. Not Zoom."),
            NSStackView(views: [toggle, people, button("End", nil)]), chat,
        ])
        all.orientation = .vertical
        window.contentView = all
        // In front, without taking the keyboard from whoever is typing.
        window.orderFrontRegardless()
        log("joined")
        for (i, line) in call.lines.enumerated() { after(line.at) { self.say(i, line.who) } }
        for p in call.people {
            guard let leaves = p.leaves else { continue }
            after(leaves) {
                self.here.removeAll { $0 == p.name }
                people.setAccessibilityLabel(
                    "Open participants panel, closed, \(self.here.count + 1) participants")
                log("leaves", p.name)
            }
        }
        after(call.length, end)
    }

    func say(_ i: Int, _ who: String) {
        let p = try! AVAudioPlayer(contentsOf: folder.appendingPathComponent("line-\(i).wav"))
        p.delegate = self
        players[p] = who
        p.play()
        log("talks", who)
    }

    func audioPlayerDidFinishPlaying(_ p: AVAudioPlayer, successfully _: Bool) {
        log("stops", players.removeValue(forKey: p))
    }

    @objc func toggleChat() {
        let open = chat.arrangedSubviews.isEmpty
        if open {
            [history, box, sendButton].forEach(chat.addArrangedSubview)
        } else {
            chat.arrangedSubviews.forEach { $0.removeFromSuperview() }
        }
        toggle.setAccessibilityLabel(open ? "Close chat panel" : "Open chat panel ")
    }

    @objc func send() {
        history.addArrangedSubview(NSTextField(labelWithString: box.string))
        log("chat", box.string)
        box.string = ""
        sendButton.isEnabled = false
    }

    func end() {
        mic.stop()
        window.orderOut(nil)
        log("ended")
        after(3) { NSApp.terminate(nil) }
    }
}

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let meeting = Meeting()
after(0) { meeting.start() }
app.run()
