import Foundation
import Testing

@testable import AtlasVMKit

@Suite("A window the person cannot see")
struct HiddenWindowTests {
  let open = ChangeID.repeating("f1")

  func service(_ host: FakeHost, in folders: Folders) throws -> (ControlService, ChangeLedger) {
    let ledger = ChangeLedger(folder: try folders.folder("changes"))
    let incarnation = try #require(Incarnation.current())
    return (ControlService(ledger: ledger, host: host, incarnation: incarnation), ledger)
  }

  @Test("a window is open and seen, open and hidden, or closed, and only a closed one is not open")
  func states() {
    #expect(WindowState(open: true, seen: true) == .open)
    #expect(WindowState(open: true, seen: false) == .hidden)
    #expect(WindowState(open: false, seen: false) == .closed)
    #expect(WindowState(open: false, seen: true) == .closed, "a closed window is never seen")
    #expect(WindowState.open.isOpen && WindowState.hidden.isOpen && !WindowState.closed.isOpen)
  }

  @Test("a window behind other windows is said hidden on the line its station reads")
  func saidHidden() async throws {
    let folders = try Folders()
    let host = FakeHost(power: .running)
    let (service, _) = try service(host, in: folders)
    #expect(await service.answer(.window(open, input: true)).outcome == .done)

    await host.hideWindow()
    let hidden = await service.answer(.state)
    let line = await service.answer(line: Data(#"{"op":"state"}"#.utf8))

    #expect(hidden.window == .hidden)
    let said = try JSONSerialization.jsonObject(with: line) as? [String: Any]
    #expect(said?["window"] as? String == "hidden")
  }

  @Test("a hidden window still has its input: its runner does not give way, and its input off still closes it")
  func hiddenIsOpen() async throws {
    let folders = try Folders()
    let host = FakeHost(power: .stopped)
    let (service, _) = try service(host, in: folders)
    #expect(await service.answer(.window(open, input: true)).outcome == .done)
    await host.hideWindow()

    let retiring = await service.retire()
    let off = await service.answer(.window(.repeating("f2"), input: false))

    #expect(!retiring, "never with a window the person may still type in")
    #expect(off.outcome == .done)
    #expect(await host.calls == ["openWindow", "closeWindow"])
  }

  @Test("a window-on with the window open behind others brings it forward, and a later state says it seen")
  func opensForward() async throws {
    let folders = try Folders()
    let host = FakeHost(power: .running)
    let (service, _) = try service(host, in: folders)
    #expect(await service.answer(.window(open, input: true)).outcome == .done)
    await host.hideWindow()
    let fenceBefore = await service.answer(.state).fence

    let again = await service.answer(.window(.repeating("f3"), input: true))
    let after = await service.answer(.state)

    #expect(again.outcome == .done)
    #expect(after.window == .open)
    #expect(after.fence == (fenceBefore ?? 0) + 1, "a window brought forward may take input again")
    #expect(await host.calls == ["openWindow", "openWindow"])
  }

  @Test("a window-on's title reaches the window and is kept in no record, so asked again with another it is the same")
  func title() async throws {
    let folders = try Folders()
    let host = FakeHost(power: .running)
    let (service, ledger) = try service(host, in: folders)
    let line = #"{"op":"window","change":"\#(open.text)","input":true,"title":"work"}"#
    let operation = try JSONDecoder()
      .decode(ControlOperation.self, from: Data(line.utf8))

    let opened = await service.answer(operation)
    let renamed = await service.answer(.window(open, input: true, title: "play"))
    let untitled = await service.answer(.window(open, input: true))

    #expect(operation == .window(open, input: true, title: "work"))
    #expect(opened.outcome == .done && renamed.outcome == .done && untitled.outcome == .done)
    #expect(await host.titles == ["work"], "opened once, titled as asked")
    #expect(try ledger.record(open)?.operation == .window(open, input: true))
    let written = try JSONSerialization.jsonObject(with: JSONEncoder().encode(operation)) as? [String: Any]
    #expect(written?["title"] as? String == "work")
  }
}
