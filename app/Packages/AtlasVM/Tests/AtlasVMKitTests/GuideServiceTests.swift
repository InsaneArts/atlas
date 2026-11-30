import Foundation
import Testing

@testable import AtlasVMKit

@Suite("A setup window's guide, told through the control service")
struct GuideServiceTests {
  let opener = ChangeID.repeating("a1")
  let guide = SetupGuide(recording: true, accessibility: false)

  func service(_ host: FakeHost, in folders: Folders) throws -> ControlService {
    let ledger = ChangeLedger(folder: try folders.folder("changes"))
    let incarnation = try #require(Incarnation.current())
    return ControlService(ledger: ledger, host: host, incarnation: incarnation)
  }

  @Test("a guide is drawn only when it names the window-on that opened the setup window open now")
  func onlyTheAddsWindow() async throws {
    let folders = try Folders()
    let host = FakeHost(power: .running)
    let service = try service(host, in: folders)
    #expect(await service.answer(.window(opener, input: true, setup: true)).outcome == .done)

    let theAdds = await service.answer(.guide(window: opener, guide))
    let another = await service.answer(.guide(window: .repeating("a2"), guide))
    let named = await service.answer(.guide(window: .repeating("a1"), guide))

    #expect(theAdds.ok && theAdds.op == "guide")
    #expect(!another.ok, "a client without the add's window-on is refused")
    #expect(named.ok)
    #expect(await host.guides == [guide, guide])
    #expect(theAdds.change == nil && theAdds.outcome == nil, "no change, nothing kept")
  }

  @Test("a guide for a window gone, a maintenance window, or none at all is refused and drawn nowhere")
  func noSetupWindow() async throws {
    let folders = try Folders()
    let host = FakeHost(power: .running)
    let service = try service(host, in: folders)
    let maintenance = ChangeID.repeating("a3")

    let before = await service.answer(.guide(window: opener, guide))
    _ = await service.answer(.window(opener, input: true, setup: true))
    _ = await service.answer(.window(.repeating("a4"), input: false))
    let closed = await service.answer(.guide(window: opener, guide))
    _ = await service.answer(.window(maintenance, input: true))
    let maintained = await service.answer(.guide(window: maintenance, guide))

    #expect(!before.ok && !closed.ok && !maintained.ok)
    #expect(await host.guides.isEmpty)
  }

  @Test("a guide from another run of Atlas VM's window-on is refused: it is kept only in the run that opened it")
  func onlyThisRun() async throws {
    let folders = try Folders()
    let host = FakeHost(power: .running)
    let first = try service(host, in: folders)
    _ = await first.answer(.window(opener, input: true, setup: true))

    let later = try service(host, in: folders)
    let told = await later.answer(.guide(window: opener, guide))

    #expect(!told.ok)
    #expect(await host.guides.isEmpty)
  }

  @Test("a guide reads and writes as the add sends it: its steps and the restart, and nothing more")
  func lines() throws {
    let line = #"""
      {"op":"guide","window":"\#(opener.text)","steps":{"recording":true,"accessibility":false},"restarting":false}
      """#
    let bare = #"""
      {"op":"guide","window":"\#(opener.text)","steps":{"recording":false,"accessibility":false},"restarting":true}
      """#
    let decoder = JSONDecoder()

    let read = try decoder.decode(ControlOperation.self, from: Data(line.utf8))
    let readBare = try decoder.decode(ControlOperation.self, from: Data(bare.utf8))
    let written = try JSONSerialization.jsonObject(with: JSONEncoder().encode(readBare)) as? [String: Any]

    #expect(read == .guide(window: opener, guide))
    #expect(readBare == .guide(window: opener, SetupGuide(recording: false, accessibility: false, restarting: true)))
    #expect(Set(written?.keys.map { $0 } ?? []) == ["op", "window", "steps", "restarting"])
    #expect(read.change == nil, "no change of its own")
    #expect(ControlHello.ours.capabilities.contains("guide"))
  }

  @Test("a guide says macOS asks once more only when the add says so, and one that says nothing reads as not asking")
  func asking() async throws {
    let asked = #"""
      {"op":"guide","window":"\#(opener.text)","steps":{"recording":true,"accessibility":true},"restarting":false,"asking":true}
      """#
    let unsaid = #"""
      {"op":"guide","window":"\#(opener.text)","steps":{"recording":true,"accessibility":true},"restarting":false}
      """#
    let decoder = JSONDecoder()

    let read = try decoder.decode(ControlOperation.self, from: Data(asked.utf8))
    let older = try decoder.decode(ControlOperation.self, from: Data(unsaid.utf8))
    let written = try JSONSerialization.jsonObject(with: JSONEncoder().encode(read)) as? [String: Any]
    let plain = try JSONSerialization.jsonObject(with: JSONEncoder().encode(older)) as? [String: Any]

    #expect(read == .guide(window: opener, SetupGuide(recording: true, accessibility: true, asking: true)))
    #expect(older == .guide(window: opener, SetupGuide(recording: true, accessibility: true)))
    #expect(written?["asking"] as? Bool == true)
    #expect(plain?["asking"] == nil, "written only when set")

    // Drawn as told, through the service, and nothing of the VM touched.
    let folders = try Folders()
    let host = FakeHost(power: .running)
    let service = try service(host, in: folders)
    _ = await service.answer(.window(opener, input: true, setup: true))
    let told = await service.answer(read)
    #expect(told.ok)
    #expect(await host.guides.last?.asking == true)
    #expect(await host.calls == ["openWindow"])
  }

  /// A guide line as the add sends it once both are allowed, with `more` after its restart.
  private func bothOn(_ more: String = "") -> String {
    #"{"op":"guide","window":"\#(opener.text)","steps":{"recording":true,"accessibility":true},"restarting":false\#(more)}"#
  }

  @Test("told both on, then checking, then asking, then neither, the guide is done only at the last")
  func theOrderTheAddTells() throws {
    let lines = [bothOn(#","checking":true"#), bothOn(#","asking":true"#), bothOn()]
    let decoder = JSONDecoder()

    let told = try lines.map { line -> SetupGuide in
      guard case .guide(_, let guide) = try decoder.decode(ControlOperation.self, from: Data(line.utf8)) else {
        throw CocoaError(.coderInvalidValue)
      }
      return guide
    }
    let checking = try JSONSerialization.jsonObject(
      with: JSONEncoder().encode(ControlOperation.guide(window: opener, told[0]))
    )

    #expect(told.map(\.checking) == [true, false, false])
    #expect(told.map(\.asking) == [false, true, false])
    #expect(told.map(\.isDone) == [false, false, true])
    #expect((checking as? [String: Any])?["checking"] as? Bool == true, "written back as it was told")
    let older = try decoder.decode(ControlOperation.self, from: Data(bothOn().utf8))
    #expect(older == .guide(window: opener, SetupGuide(recording: true, accessibility: true)))
  }

  @Test("no request makes Atlas VM type into the VM: Fill In is the person's press alone")
  func noRequestTypes() async throws {
    let folders = try Folders()
    let host = FakeHost(power: .running)
    let service = try service(host, in: folders)
    _ = await service.answer(.window(opener, input: true, setup: true))
    let asked = ["fill", "fill-in", "type", "keys", "admin", "password"]
      .map { #"{"op":"\#($0)","window":"\#(opener.text)"}"# }

    var replies: [ControlReply] = []
    for line in asked {
      let data = await service.answer(line: Data(line.utf8))
      replies.append(try JSONDecoder().decode(ControlReply.self, from: data))
    }
    _ = await service.answer(.guide(window: opener, SetupGuide(recording: false, accessibility: false)))

    #expect(replies.allSatisfy { !$0.ok })
    #expect(await host.calls == ["openWindow"], "a guide only draws: nothing of the VM, its keys included")
  }
}
