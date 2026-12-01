import AsyncSupportTesting
import AtlasCommands
import AtlasCommandsTesting
import AtlasService
import AtlasServiceTesting
import Foundation
import Observation
import Testing
import os

@testable import AtlasApp
@testable import AtlasUI

@Suite("ViewerController")
struct ViewerControllerTests {
  @Test("Open Settings from the viewer uses the panel's route to Helper")
  func openingSettingsUsesThePanelsHelperRoute() throws {
    let parts = StandInParts()
    let coordinator = parts.coordinator()
    coordinator.openSettings()
    coordinator.settings?.controller.select(.about)
    var dependencies = ViewerController.scripted(ScriptedService()).dependencies
    dependencies.openSettings = coordinator.panelLinks().openSettings
    let viewer = ViewerController(dependencies: dependencies)
    viewer.send(.openSettings)
    #expect(coordinator.settings?.controller.session.route == .page(.helper))
    #expect(parts.settingsMade == 1)
  }

  @Test("a click on the sidebar's helper line opens Settings on Helper")
  func theHelperLineOpensHelperSettings() throws {
    let parts = StandInParts()
    let coordinator = parts.coordinator()
    coordinator.openSettings()
    coordinator.settings?.controller.select(.privacy)
    var dependencies = ViewerController.scripted(ScriptedService()).dependencies
    dependencies.openSettings = coordinator.panelLinks().openSettings
    let viewer = ViewerController(dependencies: dependencies)
    viewer.send(SidebarHelperLine.click)
    #expect(coordinator.settings?.controller.state.route == .page(.helper))
  }

  @Test("a reading shows the status and the picture, and control can be taken")
  func aReadingShowsTheStatusAndThePicture() async throws {
    let viewer = try await ViewerController.watching(ScriptedService())
    #expect(viewer.reading.frame != nil)
    #expect(viewer.reading.picture != nil)
    #expect(viewer.reading.ready)
    #expect(viewer.snapshot.canTakeControl)
    viewer.close()
  }

  @Test("menu Take Control presents a hidden paused viewer before resuming and acquires with a fresh picture")
  func menuTakeControlPresentsAHiddenPausedViewerBeforeResuming() async throws {
    let service = ScriptedService()
    let viewer = try await ViewerController.watching(service)
    defer { viewer.close() }
    let frame = try #require(viewer.reading.frame)
    viewer.togglePause()
    viewer.setVisible(false)
    viewer.control.lostFocus()
    try #require(viewer.state.footer.controls.control?.isEnabled == true)
    var presentations = 0

    viewer.toggleControl {
      presentations += 1
      #expect(viewer.session.paused)
      #expect(viewer.control.pictureWait == nil)
      viewer.control.gainedFocus()
      viewer.setVisible(true)
    }

    #expect(presentations == 1)
    try await settle("menu Take Control never acquired after showing the viewer") { viewer.control.lease == "lease" }
    #expect(viewer.shown)
    #expect(viewer.control.focused)
    #expect(!viewer.session.paused)
    let fresh = try #require(viewer.reading.frame)
    #expect(fresh.id != frame.id)
    #expect(service.log.filter { $0.hasPrefix("acquire ") } == ["acquire \(fresh.id)"])

    viewer.toggleControl { presentations += 1 }
    #expect(viewer.control.lease == nil, "Give Back still releases control")
    #expect(presentations == 1, "Give Back does not present the window")
  }

  @Test("Stop Agent and Resume Agent ask the service and say how it went")
  func stoppingAndResumingTheAgent() async throws {
    let service = ScriptedService()
    let viewer = ViewerController.scripted(service)
    await viewer.setStopped(true)
    #expect(service.log == ["stop"])
    #expect(viewer.session.notice == "Agents stopped.")
    await viewer.setStopped(false)
    #expect(service.log == ["stop", "resume"])
    #expect(viewer.session.notice == ViewerWords.agentResumed)
    service.resumeOutcome = StopOutcome(warnings: ["The VM did not confirm this Resume; agents stay stopped."])
    await viewer.setStopped(false)
    #expect(
      viewer.session.notice == "The VM did not confirm this Resume; agents stay stopped.",
      "a Resume that still holds agents says why"
    )
    service.fail = ["hold"]
    await viewer.setStopped(true)
    #expect(viewer.session.notice == "hold failed", "a refusal says why")
    viewer.close()
  }

  @Test("a Stop that left background jobs running says so, with what the service warned of")
  func aStopThatLeftJobsRunningSaysSo() async throws {
    let service = ScriptedService()
    service.stopOutcome = StopOutcome(
      warnings: ["Atlas could not stop 1 background job"],
      refused: [StopOutcome.Job(id: "7c2e91a04b3f", reason: .identity)]
    )
    let viewer = ViewerController.scripted(service)
    await viewer.setStopped(true)
    #expect(
      viewer.session.notice
        == "Agents stopped, but 1 background job couldn't be stopped. It may still run in the helper. "
        + "Atlas could not stop 1 background job."
    )
    viewer.close()
  }

  @Test("a Stop that failed on one desktop names it and the one it stopped, never saying agents stopped everywhere")
  func aStopThatFailedOnOneDesktopNamesIt() async throws {
    let service = ScriptedService()
    var outcome = StopOutcome(warnings: ["work could not be told"])
    outcome.held = false
    outcome.stopped = ["main"]
    outcome.failed = ["work"]
    outcome.uncertain = ["work"]
    service.stopOutcome = outcome
    let viewer = ViewerController.scripted(service)
    await viewer.setStopped(true)
    #expect(
      viewer.session.notice
        == "Agents stopped on main, but Atlas couldn't stop them on work. work could not be told."
    )
    viewer.close()
  }

  @Test("pausing drops a reading under way, and resuming reads once")
  func pausingDropsAReadingStillUnderWayAndResumingReadsOnce() async throws {
    let service = ScriptedService()
    service.hold = ["status"]
    service.picture = png()
    let viewer = ViewerController.scripted(service)
    viewer.setVisible(true)
    try await settle("the first reading never started") { service.held["status"] != nil }
    viewer.togglePause()
    viewer.togglePause()
    viewer.togglePause()
    service.resume("status")
    try await settle("the held reading never ended") { service.answered == 1 }
    #expect(viewer.reading.frame == nil, "the paused window shows no late picture")
    #expect(viewer.session.paused)
    viewer.togglePause()
    try await settle("no picture arrived after resuming") { viewer.reading.frame != nil }
    viewer.close()
  }

  @Test("recovering clears a recovery set aside, restarts the helper an unknown outcome left, and says so")
  func recoveringSaysSo() async throws {
    let service = ScriptedService()
    service.reply = [
      "ready": true, "canObserve": true,
      "overview": ["mode": "recovering", "reason": "Unknown outcome", "pending": 1],
    ]
    let commands = ScriptedCommands(["restart": #"{"ok": true}"#])
    let clock = ManualClock()
    let viewer = try await ViewerController.watching(service, commands: commands, clock: clock)
    viewer.cancelAlert()
    #expect(viewer.snapshot.recovery == .setAside)
    let recovering = Task { await viewer.recover() }
    let hold = Duration.seconds(Motion.Duration.doneHold.seconds)
    try await clock.untilSleeping(for: hold, "Recover never held on Recovered")
    clock.advance(by: hold)
    await recovering.value
    #expect(commands.ran == [Action.restart.arguments])
    #expect(viewer.session.recoveryLater == nil)
    #expect(viewer.session.notice == Words.recovered)
    viewer.close()
  }

  @Test("a recovery set aside is forgotten once nothing needs it, so a later one alerts again")
  func aRecoverySetAsideIsForgotten() async throws {
    let service = ScriptedService()
    service.reply = [
      "ready": true, "canObserve": true, "overview": ["mode": "recovering", "reason": "Unknown outcome"],
    ]
    let viewer = try await ViewerController.watching(service)
    viewer.cancelAlert()
    #expect(viewer.snapshot.recovery == .setAside)
    service.reply = ["ready": true, "canObserve": true, "overview": ["mode": "observing"]]
    await viewer.readingLoop.readStatus()
    #expect(viewer.session.recoveryLater == nil)
    viewer.close()
  }

  @Test("Not Now dismisses the recovery alert at once, not at the next reading")
  func notNowDismissesAtOnce() async throws {
    let service = ScriptedService()
    service.reply = [
      "ready": true, "canObserve": true, "overview": ["mode": "recovering", "reason": "Unknown outcome"],
    ]
    let viewer = try await ViewerController.watching(service)
    let redrawn = OSAllocatedUnfairLock(initialState: false)
    withObservationTracking {
      _ = viewer.state.alert
    } onChange: {
      redrawn.withLock { $0 = true }
    }
    viewer.cancelAlert()
    #expect(redrawn.withLock { $0 }, "the window redraws without waiting for a reading")
    viewer.close()
  }

  @Test("Switch to the Helper… shows in the window what locking the screen said, a failure included")
  func switchingSaysHowItWent() async {
    let viewer = ViewerController.scripted(ScriptedService(), switchToHelper: { "The screen could not lock" })
    viewer.send(.askSwitch)
    await viewer.confirmAlert()
    #expect(viewer.session.notice == "The screen could not lock")
    #expect(viewer.state.alert == nil)
  }

  @Test(
    "the helper's facts read the connected agents once the window first shows and by Check Again, never with each reading"
  )
  func theHelpersFactsReadAgentsOnceShownAndByCheckAgain() async throws {
    let service = ScriptedService()
    let reads = CallCount()
    let clock = ManualClock()
    let viewer = ViewerController.scripted(
      service,
      clock: clock,
      connectedAgents: {
        reads.count += 1
        return [AgentID.codex]
      }
    )
    service.picture = png()
    #expect(reads.count == 0, "a window not yet shown reads nothing")
    viewer.setVisible(true)
    try await settle("the agents were never read") { viewer.helperFacts.agents == [.codex] }
    try await settle("the first picture never arrived") { viewer.reading.frame != nil }
    await viewer.readingLoop.read(viewer.readingLoop.generation)
    viewer.setVisible(false)
    viewer.setVisible(true)
    #expect(reads.count == 1, "a reading, or showing the window again, leaves them be")
    let checking = Task { await viewer.checkAgain() }
    try await settle("Check Again never read the agents") { reads.count == 2 }
    // Check Again holds its least time on the window's clock before it ends.
    try await clock.untilSleeping(for: .seconds(Motion.Duration.leastWork.seconds), "Check Again never held")
    clock.advance(by: .seconds(Motion.Duration.leastWork.seconds))
    try await checking.value("Check Again never ended")
    #expect(reads.count == 2)
    #expect(viewer.state.sidebar.helper.menu.first?.items.contains { $0.title == "Agents: Codex" } == true)
    viewer.close()
  }

  @Test(
    "only the newest read of the helper's facts can replace known agents, including when it fails",
    arguments: [true, false],
    [true, false]
  )
  func theHelpersFactsKeepOnlyTheNewestRead(newestSucceeds: Bool, olderAnswersFirst: Bool) async throws {
    let olderReply = ReleaseSignal()
    let newerReply = ReleaseSignal()
    let reads = CallCount()
    let viewer = ViewerController.scripted(
      ScriptedService(),
      connectedAgents: {
        reads.count += 1
        if reads.count == 1 {
          await olderReply.wait()
          return [.codex]
        }
        await newerReply.wait()
        return newestSucceeds ? [.pi] : nil
      }
    )
    defer {
      olderReply.open()
      newerReply.open()
      viewer.close()
    }
    viewer.helperFacts.agents = [.claude]
    let older = Task { await viewer.readHelperFacts() }
    try await settle("the older read never started") { reads.count == 1 }
    let newer = Task { await viewer.readHelperFacts() }
    try await settle("the newer read never started") { reads.count == 2 }
    if olderAnswersFirst {
      olderReply.open()
      await older.value
      #expect(viewer.helperFacts.agents == [.claude], "a superseded reply cannot replace known facts")
      newerReply.open()
      await newer.value
    } else {
      newerReply.open()
      await newer.value
      olderReply.open()
      await older.value
    }
    #expect(viewer.helperFacts.agents == (newestSucceeds ? [.pi] : [.claude]))
  }

  @Test("the small screen's corner is kept for the next window")
  func theCornerIsRemembered() async throws {
    let preferences = ViewerPreferences.memory()
    let first = ViewerController.scripted(ScriptedService(), preferences: preferences)
    #expect(first.state.miniCorner == .bottomTrailing)
    first.send(.moveCorner(.topLeading))
    #expect(first.state.miniCorner == .topLeading)
    let next = ViewerController.scripted(ScriptedService(), preferences: preferences)
    #expect(next.state.miniCorner == .topLeading)
  }

  @Test("hiding the sidebar is remembered for the next window")
  func hidingTheSidebarIsRemembered() {
    let preferences = ViewerPreferences.memory()
    let first = ViewerController.scripted(ScriptedService(), preferences: preferences)
    defer { first.close() }
    #expect(first.state.sidebar.mode == .full)
    first.send(.toggleSidebar)
    #expect(first.state.sidebar.mode == .hidden)
    let next = ViewerController.scripted(ScriptedService(), preferences: preferences)
    defer { next.close() }
    #expect(next.state.sidebar.mode == .hidden)
    next.send(.toggleSidebar)
    #expect(!preferences.loadSidebarHidden())
  }

  @Test("the sidebar's search opens with the focus, keeps its query, and closes empty; Ended opens and folds")
  func theSearchAndEndedFollowTheSidebar() {
    let viewer = ViewerController.scripted(ScriptedService())
    defer { viewer.close() }
    viewer.send(.openSearch)
    #expect(viewer.state.sidebar.search == ViewerSearchState(isOpen: true, focusRequests: 1))
    viewer.send(.search("opie"))
    #expect(viewer.state.sidebar.search.query == "opie")
    viewer.send(.closeSearch)
    #expect(!viewer.state.sidebar.search.isOpen && viewer.state.sidebar.search.query.isEmpty)
    viewer.send(.toggleEnded)
    #expect(viewer.state.sidebar.sessions.endedShown)
    viewer.send(.toggleEnded)
    #expect(!viewer.state.sidebar.sessions.endedShown)
  }

  @Test("Check Again holds for 0.6 seconds on the window's clock, however quickly the helper answers")
  func checkAgainHoldsItsLeastTime() async throws {
    let service = ScriptedService()
    let clock = ManualClock()
    let viewer = try await ViewerController.watching(service, clock: clock)
    let least = Duration.seconds(Motion.Duration.leastWork.seconds)
    let checking = Task { await viewer.checkAgain() }
    try await clock.untilSleeping(for: least, "Check Again never held")
    try await settle("Check Again never read the status") { service.statusCalls >= 2 }
    clock.advance(by: least - .milliseconds(1))
    await Task.yield()
    #expect(viewer.session.checkingAgain, "it holds its whole 0.6 seconds")
    clock.advance(by: .milliseconds(1))
    try await checking.value("Check Again never ended")
    #expect(!viewer.session.checkingAgain)
    viewer.close()
  }
}
