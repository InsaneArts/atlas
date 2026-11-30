import AsyncSupportTesting
import AtlasCommands
import AtlasCommandsTesting
import AtlasOnboarding
import AtlasOnboardingTesting
import AtlasUI
import Foundation
import Testing

@testable import AtlasApp

/// Go On and Try Again ask for the add again, and the person answers in the approval window: until they have, every
/// one of the VM's screens says that Atlas waits for them.
@Suite("OnboardingPresenter waiting for the answer")
struct OnboardingPresenterWaitingTests {
  /// What every screen says while Atlas waits for the answer.
  private static let words = "Waiting for you to allow it…"

  /// A snapshot of a window opened from Settings' card, the VM beside Second Login at `steps`.
  ///
  /// - Parameters:
  ///   - steps: The steps of its add done.
  ///   - extra: More of the VM's part of the reply, such as its setup or what the guest allows.
  ///   - running: Whether the add's process runs, by its record.
  ///   - addingHere: Whether this window runs the add now.
  /// - Returns: The snapshot.
  /// - Throws: When the reply is not a status.
  private func snapshot(
    steps: [String],
    extra: [String: Any] = [:],
    running: Bool,
    addingHere: Bool
  ) throws -> OnboardingSnapshot {
    var vm: [String: Any] = [
      "id": "2c3d", "name": "vm-2", "kind": "vm", "lifecycle": "adding", "steps": steps,
      "adder": ["running": running],
    ]
    vm.merge(extra) { _, new in new }
    var choices = OnboardingChoices()
    choices.adding = true
    choices.started = true
    var snapshot = OnboardingSamples.snapshot(
      try facts([
        "ok": true, "role": "controller", "configured": true, "finished": true, "candidates": [],
        "helper": OnboardingSamples.helper(), "desktops": ["vm": ["available": true]], "adding": vm,
      ]),
      choices
    )
    snapshot.addingHere = addingHere
    return snapshot
  }

  @Test("Go On from the install says Atlas waits for the answer, in one line, until the add's process runs")
  func theInstallSaysItWaits() throws {
    let asked = try snapshot(steps: ["agent", "created"], running: false, addingHere: true)
    #expect(asked.step == .installVM)
    let install = OnboardingPresenter.vmInstall(asked)
    #expect(install.waiting == Self.words)
    #expect(install.problem == nil, "it is no longer held: it was asked to go on")
    #expect(OnboardingPresenter.state(asked).footer.next?.isEnabled == false, "Continue waits, as while it runs")
    let allowed = try snapshot(steps: ["agent", "created"], running: true, addingHere: true)
    #expect(OnboardingPresenter.vmInstall(allowed).waiting == nil, "allowed, the steps say what runs")
    let held = try snapshot(steps: ["agent", "created"], running: false, addingHere: false)
    #expect(OnboardingPresenter.vmInstall(held).waiting == nil)
    #expect(OnboardingPresenter.vmInstall(held).problem == "Setting up the VM stopped.")
  }

  @Test("Go On from the permissions says the same, before anything macOS asks in the VM's window")
  func thePermissionsSayItWaits() throws {
    let shown = AddReplies.made + ["shown"]
    let guest: [String: Any] = ["screenCapture": true, "accessibility": true, "asking": true]
    let asking: [String: Any] = ["setup": "waiting", "allowed": guest]
    let asked = try snapshot(steps: shown, extra: asking, running: false, addingHere: true)
    #expect(asked.step == .allowVM)
    #expect(OnboardingPresenter.vmAllow(asked).asking == Self.words)
    #expect(OnboardingPresenter.vmAllow(asked).problem == nil)
    let allowed = try snapshot(steps: shown, extra: asking, running: true, addingHere: true)
    #expect(OnboardingPresenter.vmAllow(allowed).asking != Self.words, "allowed, the VM's window has the word again")
    let held = try snapshot(steps: shown, extra: asking, running: false, addingHere: false)
    #expect(OnboardingPresenter.vmAllow(held).asking != Self.words)
    #expect(OnboardingPresenter.vmAllow(held).problem == "Setting up the VM stopped.")
  }

  @Test("the download, the install and the permissions use the same words while Atlas waits for the answer")
  func everyScreenUsesTheSameWords() throws {
    let download = try snapshot(steps: ["agent"], running: false, addingHere: true)
    let install = try snapshot(steps: ["agent", "created"], running: false, addingHere: true)
    let allow = try snapshot(steps: AddReplies.made + ["shown"], running: false, addingHere: true)
    #expect(OnboardingPresenter.vmDownload(download).caption == Self.words)
    #expect(OnboardingPresenter.vmInstall(install).waiting == Self.words)
    #expect(OnboardingPresenter.vmAllow(allow).asking == Self.words)
    #expect(OnboardingWords.vmAwaitingAnswer == Self.words)
  }

  @Test("pressing Go On on the install shows the line at once, and it goes once the add is allowed")
  func goOnShowsTheLine() async throws {
    let gate = ReleaseSignal()
    defer { gate.open() }
    let made = AddReplies.adding(steps: ["agent", "created"], running: false)
    let commands = ScriptedCommands([
      "onboarding status": AddReplies.setUp(adding: made), "desktop add": AddReplies.refused,
    ])
    commands.whileRunning { arguments in
      if arguments.prefix(2) == ["desktop", "add"] { await gate.wait() }
    }
    let controller = OnboardingController.scripted(commands)
    try await controller.whileOpen { _ in
      controller.addDesktop()
      try await controller.untilLoaded()
      guard case .screen(.vmInstall(let held)) = controller.state.content else {
        Issue.record("the stopped add shows on the install")
        return
      }
      #expect(held.waiting == nil && held.problem == "Setting up the VM stopped.")
      controller.send(.goOnAdding)
      guard case .screen(.vmInstall(let asked)) = controller.state.content else {
        Issue.record("Go On stays on the install")
        return
      }
      #expect(asked.waiting == Self.words && asked.problem == nil)
      let before = commands.statusReadings
      commands.answer("onboarding status", AddReplies.setUp(adding: AddReplies.adding(steps: ["agent", "created"])))
      controller.refresh()
      try await settle("the facts were never read again") { commands.statusReadings > before }
      try await settle("the line never went") {
        guard case .screen(.vmInstall(let going)) = controller.state.content else { return false }
        return going.waiting == nil
      }
    }
  }
}
