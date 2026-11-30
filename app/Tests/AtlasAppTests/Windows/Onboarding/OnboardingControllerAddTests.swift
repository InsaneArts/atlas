import AsyncSupportTesting
import AtlasCommands
import AtlasCommandsTesting
import AtlasOnboarding
import AtlasUI
import Foundation
import Testing

@testable import AtlasApp

@Suite("OnboardingController add")
struct OnboardingControllerAddTests {
  /// How long full readings stay close after the window's own ask, with one gap to spare: past it, they are back at
  /// their fallback, and only follow readings keep up with the add.
  private static let watched = ReadingPace.closeWatch + ReadingPace.minimumGap

  /// A setup window as Settings' card makes it, with what its tests hold on to.
  private struct Window {
    /// Its commands.
    let commands: ScriptedCommands
    /// Its controller.
    let controller: OnboardingController
    /// Its clock.
    let clock: ManualClock
    /// When each of its readings started, and in which lane.
    let log: ReadingLog
  }

  /// A window whose commands answer both readings as the add stands (``answer(_:adding:)``), logging each reading,
  /// with the commands `held` picks waiting at `gate`.
  ///
  /// - Parameters:
  ///   - adding: The VM being added, or nil while none is.
  ///   - gate: Where the commands `held` picks wait; none by default.
  ///   - held: Picks the commands that wait at the gate: the add's own by default, as while the approval window asks.
  /// - Returns: The window, not opened yet.
  private func window(
    adding: String?,
    heldAt gate: ReleaseSignal? = nil,
    holding held: @escaping @MainActor ([String]) -> Bool = { $0.prefix(2) == ["desktop", "add"] }
  ) -> Window {
    let clock = ManualClock()
    let log = ReadingLog(clock: clock)
    let commands = ScriptedCommands(["desktop add": AddReplies.refused])
    answer(commands, adding: adding)
    commands.whileRunning { arguments in
      log.note(arguments)
      if let gate, held(arguments) { await gate.wait() }
    }
    return Window(
      commands: commands,
      controller: OnboardingController.scripted(commands, clock: clock),
      clock: clock,
      log: log
    )
  }

  /// Answers both lanes' readings from now on as the add stands: the status names `adding`, and the list of desktops
  /// shows it.
  ///
  /// - Parameters:
  ///   - commands: The window's commands.
  ///   - adding: The VM being added, or nil while none is.
  private func answer(_ commands: ScriptedCommands, adding: String?) {
    commands.answer("onboarding status", AddReplies.setUp(adding: adding))
    commands.answer("desktop list", AddReplies.list(adding))
  }

  /// Opens the window as Settings' card does and continues with a VM, so its add is asked: with a gate on the add's
  /// command, it stays asked, as while the approval window waits for the person.
  ///
  /// - Parameter window: The window, open.
  /// - Throws: The failed requirement, when the add was never asked.
  private func askForTheAdd(_ window: Window) async throws {
    window.controller.addDesktop()
    try await window.controller.untilLoaded()
    window.controller.send(.continueDesktop)
    try await settle("the add was never asked") {
      window.commands.ran.contains(Action.addVM(name: nil).arguments)
    }
  }

  /// Lets the window read for `time` once its own ask is no longer watched closely, and returns the readings of that
  /// time alone.
  ///
  /// - Parameters:
  ///   - time: How long to let pass.
  ///   - window: The window, open and loaded.
  /// - Returns: The readings that started in that time, in order.
  /// - Throws: The failed requirement, when the window never pauses or never reads again.
  private func readings(for time: Duration, of window: Window) async throws -> [ReadingLog.Reading] {
    try await window.clock.pauses(for: Self.watched, of: window.commands)
    let start = window.clock.now.offset
    try await window.clock.pauses(for: time, of: window.commands)
    return window.log.after(start)
  }

  /// Checks one minute's readings of an add: the full ones at their fallback, as with no add, and `between` follow
  /// readings after each, `every` apart.
  ///
  /// - Parameters:
  ///   - readings: The readings, in order.
  ///   - between: How many follow readings come between two full ones.
  ///   - every: How long after the reading before it each follow reading starts.
  private func expectTwoLanes(_ readings: [ReadingLog.Reading], between: Int, every: Duration) {
    let full = readings.filter { $0.isFull }
    #expect(full.count >= 5, "a minute of full readings: \(readings)")
    #expect(ReadingLog.gaps(full).allSatisfy { $0 == ReadingPace.fallbackEvery }, "the add never speeds them up")
    for (earlier, later) in zip(full, full.dropFirst()) {
      let follow = readings.filter { !$0.isFull && $0.at > earlier.at && $0.at < later.at }
      #expect(follow.count == between, "\(follow.count) follow readings between two full ones")
    }
    for (before, reading) in zip(readings, readings.dropFirst()) where !reading.isFull {
      #expect(reading.at - before.at == every)
    }
  }

  @Test("while the add moves by itself, follow readings come every gap and the full ones stay at their fallback")
  func movingIsFollowedClosely() async throws {
    let window = window(adding: AddReplies.adding(AddReplies.installing))
    try await window.controller.whileOpen { _ in
      window.controller.addDesktop()
      try await window.controller.untilLoaded()
      expectTwoLanes(try await readings(for: .seconds(60), of: window), between: 6, every: ReadingPace.minimumGap)
      answer(window.commands, adding: AddReplies.adding(steps: AddReplies.made))
      expectTwoLanes(try await readings(for: .seconds(60), of: window), between: 6, every: ReadingPace.minimumGap)
    }
  }

  @Test("while the add waits in the VM's window, follow readings come every three seconds, the full ones as ever")
  func waitingIsFollowedLessOften() async throws {
    let shown = AddReplies.adding(steps: AddReplies.made + ["shown"], setup: "waiting")
    let window = window(adding: shown)
    try await window.controller.whileOpen { _ in
      window.controller.addDesktop()
      try await window.controller.untilLoaded()
      #expect(window.controller.snapshot.step == .allowVM)
      expectTwoLanes(try await readings(for: .seconds(60), of: window), between: 3, every: ReadingPace.waitingEvery)
    }
  }

  @Test("while the approval window waits for the answer, follow readings come every three seconds too")
  func theApprovalIsFollowedLessOften() async throws {
    let gate = ReleaseSignal()
    defer { gate.open() }
    let window = window(adding: nil, heldAt: gate)
    try await window.controller.whileOpen { _ in
      try await askForTheAdd(window)
      expectTwoLanes(try await readings(for: .seconds(60), of: window), between: 3, every: ReadingPace.waitingEvery)
    }
  }

  @Test("once the add has ended no follow reading comes: only full ones, at their fallback")
  func anEndedAddIsFollowedNoMore() async throws {
    let window = window(adding: AddReplies.adding(AddReplies.installing))
    try await window.controller.whileOpen { _ in
      window.controller.addDesktop()
      try await window.controller.untilLoaded()
      try await window.clock.pauses(for: Self.watched, of: window.commands)
      try await window.clock.nextReading(of: window.commands)
      #expect(window.commands.listReadings > 0)
      answer(window.commands, adding: AddReplies.adding(AddReplies.installing, running: false))
      try await window.clock.nextReading(of: window.commands)
      try await settle("the window never saw the add stop") { window.controller.snapshot.vmAdd == .stopped }
      let stopped = window.clock.now.offset
      try await window.clock.pauses(for: .seconds(40), of: window.commands)
      let later = window.log.after(stopped)
      #expect(later.count >= 4 && later.allSatisfy { $0.isFull }, "\(later)")
      #expect(ReadingLog.gaps(later).allSatisfy { $0 == ReadingPace.fallbackEvery })
    }
  }

  @Test("with no add at all there is no follow reading, and full ones come as they always did")
  func noAddNoFollowReading() async throws {
    let window = window(adding: nil)
    try await window.controller.whileOpen { _ in
      window.controller.addDesktop()
      try await window.controller.untilLoaded()
      #expect(window.controller.snapshot.step == .chooseDesktop)
      let later = try await readings(for: .seconds(40), of: window)
      #expect(later.count == 4 && later.allSatisfy { $0.isFull }, "\(later)")
      #expect(window.commands.listReadings == 0)
    }
  }

  @Test("a follow reading changes the VM being added and nothing else of the facts")
  func aFollowReadingChangesOnlyTheVM() async throws {
    let window = window(adding: AddReplies.adding(AddReplies.installing))
    let further = #"{"phase": "installing", "received": null, "total": null, "fraction": 0.6}"#
    try await window.controller.whileOpen { _ in
      window.controller.addDesktop()
      try await window.controller.untilLoaded()
      try await window.clock.pauses(for: Self.watched, of: window.commands)
      let before = window.controller.snapshot.facts
      let (full, follow) = (window.commands.statusReadings, window.commands.listReadings)
      // Only the list says more: the status is not read again before its fallback.
      window.commands.answer("desktop list", AddReplies.list(AddReplies.adding(further)))
      try await window.clock.nextReading(of: window.commands)
      try await settle("the follow reading never landed") {
        window.controller.snapshot.vm?.progress?.installed == 0.6
      }
      #expect(window.commands.statusReadings == full && window.commands.listReadings == follow + 1)
      let after = window.controller.snapshot.facts
      #expect(after != before)
      #expect(after.following(before.adding, choices: window.controller.snapshot.choices) == before)
      #expect(OnboardingPresenter.vmInstall(window.controller.snapshot).installed == 0.6)
    }
  }

  @Test("a full reading asked for while a follow reading runs waits for it, and starts as soon as it ends")
  func aRefreshWaitsForTheFollowReading() async throws {
    let gate = ReleaseSignal()
    defer { gate.open() }
    let window = window(adding: AddReplies.adding(AddReplies.installing), heldAt: gate) { arguments in
      arguments == Action.listDesktops.arguments
    }
    try await window.controller.whileOpen { _ in
      window.controller.addDesktop()
      try await window.controller.untilLoaded()
      try await window.clock.pauses(for: Self.watched, of: window.commands)
      #expect(window.commands.listReadings == 1, "the first follow reading, held under way")
      let full = window.commands.statusReadings
      window.controller.refresh()
      window.clock.advance(by: ReadingPace.fallbackEvery)
      await afterQueuedWork()
      #expect(window.commands.statusReadings == full, "never two readings at once")
      let asked = window.clock.now.offset
      gate.open()
      try await settle("the full reading never came") { window.commands.statusReadings == full + 1 }
      await afterQueuedWork()
      #expect(window.log.readings.last?.at == asked, "at once, with no pause after the reading that was under way")
    }
  }

  @Test("a follow reading due while a full reading runs waits for it, and starts as soon as it ends")
  func aFollowReadingWaitsForTheFullReading() async throws {
    let gate = ReleaseSignal()
    defer { gate.open() }
    let held = CallCount()
    let window = window(adding: AddReplies.adding(AddReplies.installing), heldAt: gate) { arguments in
      arguments == Action.onboardingStatus.arguments && held.count > 0
    }
    try await window.controller.whileOpen { _ in
      window.controller.addDesktop()
      try await window.controller.untilLoaded()
      try await window.clock.pauses(for: Self.watched, of: window.commands)
      // The next full reading, due at its fallback, is held under way.
      held.count = 1
      let full = window.commands.statusReadings
      while window.commands.statusReadings == full {
        try await window.clock.nextReading(of: window.commands)
      }
      let follow = window.commands.listReadings
      window.clock.advance(by: ReadingPace.minimumGap * 2)
      await afterQueuedWork()
      #expect(window.commands.listReadings == follow, "never two readings at once")
      gate.open()
      try await settle("the follow reading never came") { window.commands.listReadings == follow + 1 }
      await afterQueuedWork()
      #expect(window.commands.statusReadings == full + 1)
      #expect(window.log.readings.last?.at == window.clock.now.offset, "at once, as it was due meanwhile")
    }
  }

  @Test("a refresh during an add gets its full reading at once, between two follow readings")
  func aRefreshDuringAnAddReadsAtOnce() async throws {
    let window = window(adding: AddReplies.adding(AddReplies.installing))
    try await window.controller.whileOpen { _ in
      window.controller.addDesktop()
      try await window.controller.untilLoaded()
      try await window.clock.pauses(for: Self.watched, of: window.commands)
      try await window.clock.nextReading(of: window.commands)
      #expect(window.log.readings.last?.isFull == false, "a follow reading, the full one not being due")
      let full = window.commands.statusReadings
      let now = window.clock.now.offset
      window.controller.send(.checkAgain)
      try await settle("the refresh never read") { window.commands.statusReadings == full + 1 }
      await afterQueuedWork()
      #expect(window.log.readings.last?.at == now && window.log.readings.last?.isFull == true)
    }
  }

  @Test("the window comes back to the front once as the add it asked for leaves the approval window, never again")
  func theWindowComesForwardOnceAnAdd() async throws {
    let gate = ReleaseSignal()
    defer { gate.open() }
    let window = window(adding: nil, heldAt: gate)
    let (commands, controller, clock) = (window.commands, window.controller, window.clock)
    try await controller.whileOpen { _ in
      try await askForTheAdd(window)
      for _ in 0..<3 { try await clock.nextReading(of: commands) }
      #expect(controller.frontAsks == 0, "not while the approval window still asks")
      // Allowed: the add's record names the process that makes the VM.
      answer(commands, adding: AddReplies.adding())
      try await clock.nextReading(of: commands)
      try await settle("the window never came forward") { controller.frontAsks == 1 }
      answer(commands, adding: AddReplies.adding(AddReplies.installing))
      for _ in 0..<4 { try await clock.nextReading(of: commands) }
      #expect(controller.frontAsks == 1, "later readings bring nothing forward")
      gate.open()
      try await settle("the add never ended") { !controller.snapshot.addingHere }
      try await clock.nextReading(of: commands)
      #expect(controller.frontAsks == 1, "nor does the end of an add that already came forward")
    }
  }

  @Test("a follow reading finds the add this window asked for once it is allowed, before any full reading names it")
  func aFollowReadingFindsTheAdd() async throws {
    let gate = ReleaseSignal()
    defer { gate.open() }
    let window = window(adding: nil, heldAt: gate)
    let (commands, controller, clock) = (window.commands, window.controller, window.clock)
    try await controller.whileOpen { _ in
      try await askForTheAdd(window)
      try await clock.pauses(for: Self.watched, of: commands)
      #expect(OnboardingPresenter.vmDownload(controller.snapshot).caption == "Waiting for you to allow it…")
      let full = commands.statusReadings
      // Allowed: the list shows the VM being added; the status is not read again before its fallback.
      commands.answer("desktop list", AddReplies.list(AddReplies.adding()))
      try await clock.nextReading(of: commands)
      try await settle("the add was never found") { controller.snapshot.vm?.name == "vm-2" }
      #expect(commands.statusReadings == full, "by the follow reading alone")
      #expect(controller.frontAsks == 1, "and the window comes forward at that reading")
      #expect(controller.followedAdd?.id == "2c3d")
      #expect(OnboardingPresenter.vmDownload(controller.snapshot).caption == "Getting ready…")
      commands.answer("desktop list", AddReplies.list(AddReplies.adding(AddReplies.installing)))
      try await clock.nextReading(of: commands)
      try await settle("the install never showed") { controller.snapshot.step == .installVM }
    }
  }

  @Test("an add refused in the approval window brings the window back once as its command ends, and so does the next")
  func aRefusedAddComesForwardAsItEnds() async throws {
    let window = window(adding: nil)
    let (commands, controller) = (window.commands, window.controller)
    try await controller.whileOpen { _ in
      try await askForTheAdd(window)
      try await settle("the add never ended") { controller.snapshot.addFailure != nil }
      #expect(controller.frontAsks == 1)
      #expect(controller.state.footer.next?.event == .retryAdding)
      controller.send(.retryAdding)
      try await settle("Try Again never asked") {
        commands.ran.count { $0 == Action.addVM(name: nil).arguments } == 2 && !controller.snapshot.addingHere
      }
      #expect(controller.frontAsks == 2, "once for each add asked")
    }
  }

  @Test("Go On comes forward only once the facts say the new add's process runs, not on the ended one's record")
  func goOnComesForwardOnceItsProcessRuns() async throws {
    let gate = ReleaseSignal()
    defer { gate.open() }
    let window = window(adding: AddReplies.adding(AddReplies.installing, running: false), heldAt: gate)
    let (commands, controller, clock) = (window.commands, window.controller, window.clock)
    try await controller.whileOpen { _ in
      controller.addDesktop()
      try await controller.untilLoaded()
      #expect(controller.state.footer.next?.event == .goOnAdding)
      controller.send(.goOnAdding)
      try await settle("Go On never asked") { commands.ran.contains(Action.addVM(name: "vm-2").arguments) }
      for _ in 0..<3 { try await clock.nextReading(of: commands) }
      #expect(controller.frontAsks == 0, "its record is there, but the approval window still asks")
      answer(commands, adding: AddReplies.adding(AddReplies.installing))
      try await clock.nextReading(of: commands)
      try await settle("the window never came forward") { controller.frontAsks == 1 }
    }
  }

  @Test("a window opened while macOS installs shows the install from its first reading, never the download")
  func aWindowOpenedMidInstallShowsTheInstall() async throws {
    let window = window(adding: AddReplies.adding(AddReplies.installing))
    let (commands, controller) = (window.commands, window.controller)
    try await controller.whileOpen { _ in
      controller.addDesktop()
      #expect(OnboardingSamples.screen(controller.state) == nil, "before the first reading, only the loading screen")
      try await controller.untilLoaded()
      #expect(controller.snapshot.step == .installVM)
      guard case .screen(.vmInstall(let install)) = controller.state.content else {
        Issue.record("the first reading shows the install")
        return
      }
      #expect(install.installed == 0.19)
      #expect(install.steps == [.current, .waiting, .waiting, .waiting])
      #expect(commands.ran == [Action.onboardingStatus.arguments], "one reading, and no second add is asked")
    }
  }

  @Test("a reading Atlas VM did not answer keeps the install on screen, never back to the download")
  func anUnansweredReadingKeepsTheInstall() async throws {
    let window = window(adding: AddReplies.adding(AddReplies.installing))
    let (commands, controller, clock) = (window.commands, window.controller, window.clock)
    try await controller.whileOpen { _ in
      controller.addDesktop()
      try await controller.untilLoaded()
      // Atlas VM says nothing of making the VM, to the status and to the list alike.
      answer(commands, adding: AddReplies.adding())
      controller.refresh()
      try await settle("the facts were never read again") { commands.statusReadings >= 2 }
      await afterQueuedWork()
      #expect(controller.snapshot.step == .installVM)
      #expect(OnboardingPresenter.vmInstall(controller.snapshot).installed == 0.19)
      try await clock.pauses(for: Self.watched, of: commands)
      try await clock.nextReading(of: commands)
      #expect(commands.listReadings > 0, "a follow reading that says nothing keeps it too")
      #expect(controller.snapshot.step == .installVM)
      #expect(OnboardingPresenter.vmInstall(controller.snapshot).installed == 0.19)
    }
  }

  @Test("until a list has shown the add's VM as the only one its install is followed unhurried, from then on closely")
  func theInstallIsFollowedCloselyOnceKnownAlone() async throws {
    let window = window(adding: AddReplies.adding(AddReplies.installing))
    try await window.controller.whileOpen { _ in
      window.controller.addDesktop()
      try await window.controller.untilLoaded()
      #expect(!window.controller.snapshot.addAlone, "no list has been read yet")
      while window.commands.listReadings == 0 {
        try await window.clock.nextReading(of: window.commands)
      }
      let read = window.log.readings.suffix(2)
      #expect(read.last?.isFull == false && read.first?.isFull == true)
      #expect(ReadingLog.gaps(Array(read)) == [ReadingPace.waitingEvery])
      #expect(window.controller.snapshot.addAlone)
      #expect(try await window.clock.nextReading(of: window.commands) == ReadingPace.minimumGap)
      #expect(window.log.readings.last?.isFull == false)
    }
  }

  @Test("beside a VM already made an install is followed every three seconds, and closely once that VM is gone")
  func besideAnotherVMAnInstallIsFollowedLessOften() async throws {
    let installing = AddReplies.adding(AddReplies.installing)
    let window = window(adding: installing)
    window.commands.answer("desktop list", AddReplies.list(installing, beside: AddReplies.madeBefore))
    try await window.controller.whileOpen { _ in
      window.controller.addDesktop()
      try await window.controller.untilLoaded()
      #expect(window.controller.snapshot.step == .installVM)
      expectTwoLanes(try await readings(for: .seconds(60), of: window), between: 3, every: ReadingPace.waitingEvery)
      #expect(!window.controller.snapshot.addAlone)
      // The other VM is removed meanwhile: the next list shows the add's VM alone.
      window.commands.answer("desktop list", AddReplies.list(installing))
      expectTwoLanes(try await readings(for: .seconds(60), of: window), between: 6, every: ReadingPace.minimumGap)
      #expect(window.controller.snapshot.addAlone)
      // And another is listed again: back to three seconds.
      window.commands.answer("desktop list", AddReplies.list(installing, beside: AddReplies.madeBefore))
      expectTwoLanes(try await readings(for: .seconds(60), of: window), between: 3, every: ReadingPace.waitingEvery)
    }
  }

  @Test("an add asked to go on from the Allow screen never brings the window forward, over the VM's own window")
  func anAddResumedAtAllowStaysBehind() async throws {
    let gate = ReleaseSignal()
    defer { gate.open() }
    let shown = AddReplies.made + ["shown"]
    let window = window(adding: AddReplies.adding(steps: shown, setup: "waiting", running: false), heldAt: gate)
    let (commands, controller, clock) = (window.commands, window.controller, window.clock)
    try await controller.whileOpen { _ in
      controller.addDesktop()
      try await controller.untilLoaded()
      #expect(controller.snapshot.step == .allowVM)
      #expect(controller.state.footer.next?.event == .goOnAdding)
      controller.send(.goOnAdding)
      try await settle("Go On never asked") { commands.ran.contains(Action.addVM(name: "vm-2").arguments) }
      for _ in 0..<3 { try await clock.nextReading(of: commands) }
      // Allowed: the add goes on. It found its window closed, so its record is back before the window for a moment.
      answer(commands, adding: AddReplies.adding(steps: AddReplies.made))
      for _ in 0..<3 { try await clock.nextReading(of: commands) }
      #expect(controller.snapshot.addRunsByFacts && controller.snapshot.step == .installVM)
      #expect(controller.frontAsks == 0, "the VM's window is opening: this one stays behind")
      answer(commands, adding: AddReplies.adding(steps: shown, setup: "waiting"))
      for _ in 0..<4 { try await clock.nextReading(of: commands) }
      #expect(controller.snapshot.step == .allowVM)
      #expect(controller.frontAsks == 0)
      gate.open()
      try await settle("the add never ended") { !controller.snapshot.addingHere }
      try await clock.nextReading(of: commands)
      #expect(controller.frontAsks == 0, "nor as its command ends")
    }
  }

  @Test("an add first seen past the approval at its allow stage drops what the window owed, and never pays it later")
  func whatIsOwedIsDroppedAtAllow() async throws {
    let gate = ReleaseSignal()
    defer { gate.open() }
    let window = window(adding: nil, heldAt: gate)
    let (commands, controller, clock) = (window.commands, window.controller, window.clock)
    try await controller.whileOpen { _ in
      try await askForTheAdd(window)
      for _ in 0..<3 { try await clock.nextReading(of: commands) }
      answer(commands, adding: AddReplies.adding(steps: AddReplies.made + ["shown"], setup: "waiting"))
      for _ in 0..<3 { try await clock.nextReading(of: commands) }
      #expect(controller.snapshot.step == .allowVM)
      #expect(controller.frontAsks == 0, "the VM's own window is open by now")
      // A later reading that finds the add back before its window pays nothing either.
      answer(commands, adding: AddReplies.adding(AddReplies.installing))
      for _ in 0..<3 { try await clock.nextReading(of: commands) }
      gate.open()
      try await settle("the add never ended") { !controller.snapshot.addingHere }
      #expect(controller.frontAsks == 0)
    }
  }
}
