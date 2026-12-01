import AsyncSupportTesting
import AtlasCommands
import AtlasCommandsTesting
import AtlasUI
import Foundation
import Observation
import Testing

@testable import AtlasApp

@Suite("ApprovalController")
struct ApprovalControllerTests {
  /// The request's ID.
  private static let id = String(repeating: "a", count: 48)
  /// The moment the tests take for now.
  private static let now = Date(timeIntervalSince1970: 1_700_000_000)
  /// How long an answer kept holds before the window closes.
  private static let hold = Duration.seconds(Motion.Duration.doneHold.seconds)

  /// How often the window closed; observable, so a test's `settle` hears each close.
  @Observable
  final class Closes {
    /// How often the window closed.
    var count = 0
    /// What the window asked of the rest of the app as it left, in order: the front given back, and its close.
    var asked: [Leaving] = []
  }

  /// What the window asks of the rest of the app as it leaves.
  enum Leaving: Equatable {
    /// The front goes away: to the Atlas VM of the VM whose window opens, by its desktop ID, or back to Atlas.
    case handBack(String?)
    /// The window closes.
    case close
  }

  /// Whether a card reads as done: its done title and message, and Done after a check.
  private static func readsAsDone(_ card: AlertCardState<ApprovalChoice>) -> Bool {
    if case .done = card.phase { return true }
    return false
  }

  /// A reply reading a request of `kind`, `seconds` from now to answer.
  private static func request(
    kind: String = "add",
    seconds: Int = 600,
    answered: String? = nil,
    end: Bool = false
  ) -> String {
    let until = Int64(now.timeIntervalSince1970 * 1000) + Int64(seconds) * 1000
    let vm = String(repeating: "b", count: 24)
    let answer = answered.map { #", "answered": "\#($0)""# } ?? ""
    return #"{"ok": true, "request": {"id": "\#(id)", "kind": "\#(kind)", "name": "work", "vm": "\#(vm)", "#
      + #""settings": "~/.config/atlas.toml", "session": "a terminal", "until": \#(until), "#
      + #""end": \#(end)\#(answer)}}"#
  }

  /// A controller over scripted commands, its time `now`.
  private static func controller(
    _ commands: ScriptedCommands,
    closes: Closes,
    clock: ManualClock
  ) -> ApprovalController {
    ApprovalController(
      id: id,
      commands: commands,
      links: ApprovalLinks(
        close: {
          closes.count += 1
          closes.asked.append(.close)
        },
        handBack: { closes.asked.append(.handBack($0)) },
        now: { now },
        clock: clock
      )
    )
  }

  /// The answers the scripted command line was asked to keep, as their last argument.
  private static func answers(_ commands: ScriptedCommands) -> [String] {
    commands.ran
      .filter { $0.prefix(2) == ["lifecycle", "answer"] }
      .compactMap(\.last)
  }

  @Test("a request read shows what it asks, for which VM, from which session")
  func aRequestShows() async {
    let commands = ScriptedCommands(["lifecycle request": Self.request()])
    let controller = Self.controller(commands, closes: Closes(), clock: ManualClock())
    await controller.start()
    #expect(commands.ran.first == ["lifecycle", "request", "--id", Self.id])
    #expect(controller.state == ApprovalState(operation: .add, desktop: "work", session: "a terminal", phase: .asking))
  }

  @Test("Allow sends --allow once however often it is pressed, holds, then closes")
  func allowSendsOnce() async throws {
    let commands = ScriptedCommands([
      "lifecycle request": Self.request(kind: "remove"),
      "lifecycle answer": #"{"ok": true, "answer": "allowed"}"#,
    ])
    let closes = Closes()
    let clock = ManualClock()
    let controller = Self.controller(commands, closes: closes, clock: clock)
    await controller.start()
    let first = Task { await controller.answer(allow: true) }
    let second = Task { await controller.answer(allow: true) }
    try await clock.untilSleeping(for: Self.hold, "the kept answer never held")
    #expect(controller.phase == .answered(allowed: true))
    #expect(Self.readsAsDone(controller.state.card), "a removal allowed says so before the window closes")
    clock.advance(by: Self.hold)
    await first.value
    await second.value
    #expect(Self.answers(commands) == ["--allow"])
    #expect(closes.count == 1)
  }

  @Test("an allowed add closes at once and never reads as done: no hold, no check, no Done")
  func anAllowedAddClosesAtOnce() async throws {
    let commands = ScriptedCommands([
      "lifecycle request": Self.request(),
      "lifecycle answer": #"{"ok": true, "answer": "allowed"}"#,
    ])
    let closes = Closes()
    let controller = Self.controller(commands, closes: closes, clock: ManualClock())
    var shown: [AlertCardState<ApprovalChoice>] = []
    commands.whileRunning { _ in shown.append(controller.state.card) }
    await controller.start()
    shown.append(controller.state.card)
    // Nobody moves the clock: an add that held, as every other answer does, would never close.
    try await Task { await controller.answer(allow: true) }
      .value("an allowed add held before it closed")
    shown.append(controller.state.card)
    #expect(closes.count == 1)
    #expect(Self.answers(commands) == ["--allow"])
    #expect(shown.count == 4, "reading, asking, allowing, closing")
    #expect(!shown.contains(where: Self.readsAsDone), "nothing between Allow and the close reads as finished")
    #expect(controller.mayQuit(), "nothing is left to answer, so the app may end")
  }

  @Test("a refused add holds, saying nothing changes, as every refusal does")
  func aRefusedAddHolds() async throws {
    let commands = ScriptedCommands([
      "lifecycle request": Self.request(),
      "lifecycle answer": #"{"ok": true, "answer": "refused"}"#,
    ])
    let closes = Closes()
    let clock = ManualClock()
    let controller = Self.controller(commands, closes: closes, clock: clock)
    await controller.start()
    let refusing = Task { await controller.answer(allow: false) }
    try await clock.untilSleeping(for: Self.hold, "the refusal never held")
    #expect(controller.state.card.phase == .done(title: "Not allowed", message: "Nothing changes.", button: "Done"))
    #expect(closes.count == 0)
    clock.advance(by: Self.hold)
    await refusing.value
    #expect(closes.count == 1)
  }

  @Test("an allowed maintenance gives the front to the VM's Atlas VM, which opens its window, never to Atlas over it")
  func anAllowedMaintenanceGivesTheFrontToTheVM() async throws {
    let commands = ScriptedCommands([
      "lifecycle request": Self.request(kind: "maintain"),
      "lifecycle answer": #"{"ok": true, "answer": "allowed"}"#,
    ])
    let closes = Closes()
    let clock = ManualClock()
    let controller = Self.controller(commands, closes: closes, clock: clock)
    await controller.start()
    let allowing = Task { await controller.answer(allow: true) }
    try await clock.untilSleeping(for: Self.hold, "the kept answer never held")
    clock.advance(by: Self.hold)
    await allowing.value
    #expect(closes.asked == [.handBack(String(repeating: "b", count: 24)), .close])
  }

  @Test("an end of maintenance, or a maintenance refused, opens no window, so the front goes back to Atlas")
  func noWindowNoVMFront() async throws {
    for (request, answer) in [
      (Self.request(kind: "maintain", end: true), "allowed"),
      (Self.request(kind: "maintain"), "refused"),
    ] {
      let commands = ScriptedCommands([
        "lifecycle request": request,
        "lifecycle answer": #"{"ok": true, "answer": "\#(answer)"}"#,
      ])
      let closes = Closes()
      let clock = ManualClock()
      let controller = Self.controller(commands, closes: closes, clock: clock)
      await controller.start()
      let answering = Task { await controller.answer(allow: answer == "allowed") }
      try await clock.untilSleeping(for: Self.hold, "the kept answer never held")
      clock.advance(by: Self.hold)
      await answering.value
      #expect(closes.asked == [.handBack(nil), .close])
    }
  }

  @Test("however an answered window closes, the front goes back first to the Atlas that keeps running, once")
  func theFrontGoesBackBeforeTheClose() async throws {
    let commands = ScriptedCommands([
      "lifecycle request": Self.request(),
      "lifecycle answer": #"{"ok": true, "answer": "allowed"}"#,
    ])
    let allowed = Closes()
    let adding = Self.controller(commands, closes: allowed, clock: ManualClock())
    await adding.start()
    #expect(allowed.asked.isEmpty, "nothing while the person may still answer")
    await adding.answer(allow: true)
    #expect(allowed.asked == [.handBack(nil), .close])
    #expect(adding.mayQuit())
    #expect(allowed.asked == [.handBack(nil), .close], "the app ending hands nothing back again")

    commands.answer("lifecycle answer", #"{"ok": true, "answer": "refused"}"#)
    let refused = Closes()
    let clock = ManualClock()
    let refusing = Self.controller(commands, closes: refused, clock: clock)
    await refusing.start()
    refusing.send(.close)
    try await clock.untilSleeping(for: Self.hold, "the refusal never held")
    #expect(refused.asked.isEmpty, "not while the answer still shows")
    refusing.send(.close)
    try await settle("Done never closed the window") { refused.count == 1 }
    #expect(refused.asked == [.handBack(nil), .close])
  }

  @Test("Quit while an answer still shows hands the front back as the app ends, and the close hands back no more")
  func quittingHandsTheFrontBack() async throws {
    let commands = ScriptedCommands([
      "lifecycle request": Self.request(),
      "lifecycle answer": #"{"ok": true, "answer": "refused"}"#,
    ])
    let closes = Closes()
    let clock = ManualClock()
    let controller = Self.controller(commands, closes: closes, clock: clock)
    await controller.start()
    #expect(!controller.mayQuit(), "Quit while it asks refuses first")
    try await clock.untilSleeping(for: Self.hold, "the refusal never held")
    #expect(closes.asked.isEmpty)
    #expect(controller.mayQuit())
    #expect(closes.asked == [.handBack(nil)])
    clock.advance(by: Self.hold)
    try await settle("the window never closed") { closes.count == 1 }
    #expect(closes.asked == [.handBack(nil), .close])
  }

  @Test("a window with nothing left to answer hands the front back as it closes too")
  func anExpiredWindowHandsTheFrontBack() async {
    let commands = ScriptedCommands(["lifecycle request": Self.request(seconds: -1)])
    let closes = Closes()
    let controller = Self.controller(commands, closes: closes, clock: ManualClock())
    await controller.start()
    #expect(controller.phase == .expired)
    #expect(closes.asked.isEmpty)
    controller.send(.close)
    #expect(closes.asked == [.handBack(nil), .close])
  }

  @Test("closing the window before an answer refuses the request, then closes")
  func closingRefuses() async throws {
    let commands = ScriptedCommands([
      "lifecycle request": Self.request(),
      "lifecycle answer": #"{"ok": true, "answer": "refused"}"#,
    ])
    let closes = Closes()
    let clock = ManualClock()
    let controller = Self.controller(commands, closes: closes, clock: clock)
    await controller.start()
    controller.send(.close)
    try await clock.untilSleeping(for: Self.hold, "the refusal never held")
    #expect(controller.phase == .answered(allowed: false))
    controller.send(.close)
    try await settle("Done never closed the window") { closes.count == 1 }
    #expect(Self.answers(commands) == ["--refuse"])
  }

  @Test("a request whose time runs out shows expired and is never answered")
  func expiryShows() async throws {
    let commands = ScriptedCommands([
      "lifecycle request": Self.request(seconds: 60),
      "lifecycle answer": #"{"ok": true, "answer": "allowed"}"#,
    ])
    let closes = Closes()
    let clock = ManualClock()
    let controller = Self.controller(commands, closes: closes, clock: clock)
    await controller.start()
    try await clock.untilSleeping(for: .seconds(60), "the request's expiry never waited")
    clock.advance(by: .seconds(60))
    await afterQueuedWork()
    #expect(controller.phase == .expired)
    await controller.answer(allow: true)
    #expect(Self.answers(commands).isEmpty)
    controller.send(.close)
    #expect(closes.count == 1)
  }

  @Test(
    "a request answered before reopens as answered, past its time too, and is never answered again",
    arguments: [
      ("allowed", ApprovalEarlierAnswer.allowed),
      ("refused", .refused),
      ("used", .used),
    ]
  )
  func answeredEarlier(word: String, answer: ApprovalEarlierAnswer) async {
    let commands = ScriptedCommands([
      "lifecycle request": Self.request(seconds: -1, answered: word),
      "lifecycle answer": #"{"ok": true, "answer": "allowed"}"#,
    ])
    let closes = Closes()
    let controller = Self.controller(commands, closes: closes, clock: ManualClock())
    await controller.start()
    #expect(controller.phase == .answeredEarlier(answer))
    await controller.answer(allow: true)
    controller.send(.close)
    #expect(Self.answers(commands).isEmpty)
    #expect(closes.count == 1)
  }

  @Test("a request already past its time shows expired at once")
  func pastItsTime() async {
    let commands = ScriptedCommands(["lifecycle request": Self.request(seconds: -1)])
    let controller = Self.controller(commands, closes: Closes(), clock: ManualClock())
    await controller.start()
    #expect(controller.phase == .expired)
  }

  @Test("a request the command line refuses to read says why, with Close alone")
  func aRefusedReadSaysWhy() async {
    let commands = ScriptedCommands(["lifecycle request": #"{"ok": false, "error": "No such request."}"#])
    let controller = Self.controller(commands, closes: Closes(), clock: ManualClock())
    await controller.start()
    #expect(controller.phase == .failed("No such request."))
    #expect(controller.state.card.buttons.map(\.id) == [.close])
  }

  @Test("an answer the command line did not take says why and never closes by itself")
  func aRefusedAnswerSaysWhy() async {
    let commands = ScriptedCommands([
      "lifecycle request": Self.request(),
      "lifecycle answer": #"{"ok": false, "error": "This request was answered already."}"#,
    ])
    let closes = Closes()
    let controller = Self.controller(commands, closes: closes, clock: ManualClock())
    await controller.start()
    await controller.answer(allow: true)
    #expect(controller.phase == .failed("This request was answered already."))
    #expect(closes.count == 0)
  }
}
