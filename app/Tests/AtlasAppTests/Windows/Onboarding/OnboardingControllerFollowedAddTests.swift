import AsyncSupportTesting
import AtlasCommands
import AtlasCommandsTesting
import AtlasOnboarding
import AtlasUI
import Foundation
import Testing

@testable import AtlasApp

/// A window that did not ask for the add it shows: opened from Settings' card while the add was under way, as when
/// the window that asked was lost.
@Suite("OnboardingController followed add")
struct OnboardingControllerFollowedAddTests {
  /// A fresh Mac that can make a VM, with no settings yet: what a first setup reads once its VM's add is gone.
  private static let fresh = """
    {"ok": true, "role": "controller", "me": {"name": "me"}, "app": {"installed": true, "signed": true},
     "configured": false, "candidates": [], "desktops": {"vm": {"available": true}}}
    """

  /// The screens a controller showed, one as each of its commands started: none while it loads.
  final class Shown {
    /// The screens, in order.
    var screens: [OnboardingScreen.ID] = []
  }

  /// A window opened from Settings' card while the add `status` names goes on, with what else `atlas` answers.
  ///
  /// - Parameters:
  ///   - status: What `atlas onboarding status` answers first.
  ///   - answers: What other commands answer, by their first two arguments.
  ///   - clock: The window's clock.
  ///   - shown: Where the screens it shows are kept, one as each command starts.
  /// - Returns: The commands and the controller, opened as the card opens it.
  private func opened(
    _ status: String,
    answers: [String: String] = [:],
    clock: ManualClock = ManualClock(),
    shown: Shown = Shown()
  ) -> (ScriptedCommands, OnboardingController) {
    let commands = ScriptedCommands(answers.merging(["onboarding status": status]) { _, status in status })
    let controller = OnboardingController.scripted(commands, clock: clock)
    commands.whileRunning { _ in
      if let screen = OnboardingSamples.screen(controller.state) { shown.screens.append(screen) }
    }
    controller.addDesktop()
    return (commands, controller)
  }

  /// Reads the facts again, now answering `status`, and waits for that reading to start.
  ///
  /// - Parameters:
  ///   - status: What `atlas onboarding status` answers from now on.
  ///   - controller: The window's controller.
  ///   - commands: Its commands.
  /// - Throws: The failed requirement, when the facts are never read again.
  private func read(
    _ status: String,
    _ controller: OnboardingController,
    _ commands: ScriptedCommands
  ) async throws {
    let before = commands.statusReadings
    commands.answer("onboarding status", status)
    controller.refresh()
    try await settle("the facts were never read again") { commands.statusReadings > before }
  }

  @Test("a window opened mid-add follows the add to its end: once the VM is made it goes on to its check")
  func aReopenedWindowGoesOnToTheCheck() async throws {
    let clock = ManualClock()
    let shown = Shown()
    let (commands, controller) = opened(
      AddReplies.setUp(adding: AddReplies.adding(AddReplies.installing)),
      answers: [
        "desktop list": AddReplies.list(AddReplies.ended("created")),
        "onboarding finish": #"{"ok": true, "ready": true, "desktop": "vm-2"}"#,
      ],
      clock: clock,
      shown: shown
    )
    try await controller.whileOpen { _ in
      try await controller.untilLoaded()
      #expect(controller.snapshot.step == .installVM)
      let allowing = AddReplies.adding(steps: AddReplies.made + ["shown"], setup: "waiting")
      try await read(AddReplies.setUp(adding: allowing), controller, commands)
      try await settle("the permissions never showed") { controller.snapshot.step == .allowVM }
      let set = AddReplies.adding(steps: AddReplies.made + ["shown", "allowed", "hidden", "ready"], setup: "done")
      try await read(AddReplies.setUp(adding: set), controller, commands)
      try await settle("the check never showed") { controller.snapshot.step == .finishing }
      #expect(commands.listReadings == 0, "no follow reading was due yet, the clock standing still")
      // The add has ended: the facts name no VM being added any more.
      try await read(AddReplies.setUp(), controller, commands)
      try await settle("the window never took the VM as added") { controller.snapshot.choices.added == "vm-2" }
      #expect(controller.snapshot.step == .finishing, "its check, as in the window that asked for the add")
      #expect(controller.snapshot.checkedVM == "vm-2")
      #expect(commands.listReadings == 1, "one follow reading, asked for as the status stopped naming the add")
      try await controller.untilSettled(commands, clock: clock)
      try await settle("the check never passed") { controller.snapshot.finish == .passed }
      #expect(commands.ran.contains(Action.finishVM("vm-2").arguments))
      controller.send(.continueFinishing)
      try await settle("the agents never came") { controller.snapshot.step == .agents }
      #expect(commands.listReadings == 1, "and an add that ended is followed no more")
    }
    #expect(!shown.screens.contains(.desktop), "never back to the choice of a desktop")
    #expect(!shown.screens.contains(.vmDownload), "nor to the download")
    #expect(!commands.ran.contains { $0.prefix(2) == ["desktop", "add"] }, "and no second add is asked")
  }

  @Test("an add that went away with no VM made says why on the download with Try Again, never the choice")
  func aGoneAddSaysWhy() async throws {
    let shown = Shown()
    let (commands, controller) = opened(
      AddReplies.setUp(adding: AddReplies.adding(AddReplies.installing)),
      answers: ["desktop list": AddReplies.list(nil), "desktop add": AddReplies.refused],
      shown: shown
    )
    try await controller.whileOpen { _ in
      try await controller.untilLoaded()
      try await read(AddReplies.setUp(), controller, commands)
      try await settle("the window never said the add was gone") { controller.snapshot.addFailure != nil }
      #expect(controller.snapshot.step == .downloadVM)
      let download = OnboardingPresenter.vmDownload(controller.snapshot)
      #expect(download.problem == "Atlas couldn’t make the VM: it is no longer being added.")
      #expect(download.isHeld && download.caption == nil)
      #expect(controller.state.footer.next?.event == .retryAdding)
      #expect(controller.state.footer.back != nil, "Back goes to the choice, when the person asks for it")
      controller.send(.retryAdding)
      try await settle("Try Again never asked") { commands.ran.contains(Action.addVM(name: nil).arguments) }
    }
    #expect(!shown.screens.contains(.desktop), "the choice never showed by itself")
  }

  @Test("a follow reading sees the add's end by itself: the VM listed as made, before any full reading says so")
  func aFollowReadingSeesTheEnd() async throws {
    let clock = ManualClock()
    let set = AddReplies.adding(steps: AddReplies.made + ["shown"], setup: "waiting")
    let (commands, controller) = opened(
      AddReplies.setUp(adding: set),
      answers: ["desktop list": AddReplies.list(set)],
      clock: clock
    )
    try await controller.whileOpen { _ in
      try await controller.untilLoaded()
      // Past the moment the window's own ask is watched closely, the next reading is a follow reading.
      try await clock.pauses(for: ReadingPace.closeWatch + ReadingPace.minimumGap, of: commands)
      let full = commands.statusReadings
      commands.answer("onboarding status", AddReplies.setUp())
      commands.answer("desktop list", AddReplies.list(AddReplies.ended("created")))
      try await clock.nextReading(of: commands)
      try await settle("the window never took the VM as added") { controller.snapshot.choices.added == "vm-2" }
      #expect(controller.snapshot.step == .finishing)
      #expect(controller.followedAdd == nil)
      // Its end asks for a full reading at once, as the rest of the facts changed with it.
      try await settle("the full reading never followed") { commands.statusReadings == full + 1 }
      await afterQueuedWork()
      #expect(controller.snapshot.step == .finishing && controller.snapshot.vm == nil)
    }
  }

  @Test("a VM being removed counts as gone, the same way")
  func aRemovedVMIsGone() async throws {
    let (commands, controller) = opened(
      AddReplies.setUp(adding: AddReplies.adding(steps: AddReplies.made + ["shown"], setup: "waiting")),
      answers: ["desktop list": AddReplies.list(AddReplies.ended("removing"))]
    )
    try await controller.whileOpen { _ in
      try await controller.untilLoaded()
      try await read(AddReplies.setUp(), controller, commands)
      try await settle("the window never said the add was gone") { controller.snapshot.addFailure != nil }
      #expect(controller.snapshot.step == .downloadVM)
      #expect(controller.snapshot.choices.added == nil)
    }
  }

  @Test("a reading that misses the add, or a list that cannot be read, changes nothing on screen")
  func anUnsettledEndChangesNothing() async throws {
    let installing = AddReplies.setUp(adding: AddReplies.adding(AddReplies.installing))
    let (commands, controller) = opened(installing)
    try await controller.whileOpen { _ in
      try await controller.untilLoaded()
      // No list at all: the command fails.
      try await read(AddReplies.setUp(), controller, commands)
      try await settle("the list was never asked") { commands.listReadings == 1 }
      await afterQueuedWork()
      #expect(controller.snapshot.step == .installVM)
      #expect(OnboardingPresenter.vmInstall(controller.snapshot).installed == 0.19)
      // A list that still shows it being added: the reading missed it.
      commands.answer("desktop list", AddReplies.list(AddReplies.adding(AddReplies.installing)))
      try await read(AddReplies.setUp(), controller, commands)
      try await settle("the list was never asked again") { commands.listReadings == 2 }
      await afterQueuedWork()
      #expect(controller.snapshot.step == .installVM)
      #expect(controller.snapshot.addFailure == nil && controller.snapshot.choices.added == nil)
      // The facts name it again: nothing more is asked.
      try await read(installing, controller, commands)
      await afterQueuedWork()
      #expect(commands.listReadings == 2)
      #expect(controller.snapshot.step == .installVM)
    }
  }

  @Test("an add that failed stays on its screen, saying why with Try Again, in a window that did not ask for it")
  func aFailedAddStaysOnItsScreen() async throws {
    let failed = AddReplies.adding(
      AddReplies.installing,
      running: false,
      failure: "The VM’s disk could not be made."
    )
    let (commands, controller) = opened(AddReplies.setUp(adding: failed))
    try await controller.whileOpen { _ in
      try await controller.untilLoaded()
      #expect(controller.snapshot.step == .installVM)
      let problem = OnboardingPresenter.vmInstall(controller.snapshot).problem
      #expect(problem == "Atlas couldn’t make the VM: the VM’s disk could not be made.")
      #expect(controller.state.footer.next?.event == .retryAdding)
      #expect(commands.listReadings == 0)
    }
  }

  @Test("on a first setup too: a VM whose add went away says why on the download, never the welcome or the choice")
  func aFirstSetupsGoneAddSaysWhy() async throws {
    let adding = """
      {"ok": true, "role": "controller", "me": {"name": "me"}, "app": {"installed": true, "signed": true},
       "configured": false, "candidates": [], "desktops": {"vm": {"available": true}},
       "vm": \(AddReplies.adding(AddReplies.installing))}
      """
    let commands = ScriptedCommands(["onboarding status": adding, "desktop list": AddReplies.list(nil)])
    let controller = OnboardingController.scripted(commands)
    try await controller.whileOpen { _ in
      try await controller.untilLoaded()
      #expect(controller.snapshot.step == .installVM, "a window opened by itself follows the first setup's VM")
      try await read(Self.fresh, controller, commands)
      try await settle("the window never said the add was gone") { controller.snapshot.addFailure != nil }
      #expect(controller.snapshot.step == .downloadVM)
      #expect(controller.state.footer.next?.event == .retryAdding)
    }
  }

  @Test("on a first setup the facts themselves show the VM once added: its check, with nothing more asked")
  func aFirstSetupsAddedVMNeedsNoList() async throws {
    let status = { (vm: String) in
      """
      {"ok": true, "role": "controller", "me": {"name": "me"}, "app": {"installed": true, "signed": true},
       "configured": true, "finished": false, "candidates": [], "desktops": {"vm": {"available": true}},
       "vm": \(vm)}
      """
    }
    let added = #"{"id": "2c3d", "name": "vm-2", "kind": "vm", "listed": true, "lifecycle": "created", "ready": false}"#
    let commands = ScriptedCommands(["onboarding status": status(AddReplies.adding(AddReplies.installing))])
    let controller = OnboardingController.scripted(commands)
    try await controller.whileOpen { _ in
      try await controller.untilLoaded()
      try await read(status(added), controller, commands)
      try await settle("the check never showed") { controller.snapshot.step == .finishing }
      #expect(commands.listReadings == 0)
      #expect(controller.followedAdd == nil, "added, it is followed by the facts alone")
    }
  }
}
