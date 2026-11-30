import AtlasOnboarding
import AtlasOnboardingTesting
import AtlasUI
import Testing

@testable import AtlasApp

@Suite("OnboardingPresenter allow in the VM")
struct OnboardingPresenterAllowTests {
  /// A snapshot of settings that list a VM whose setup window is open, its guest allowing as `allowed` says.
  ///
  /// - Parameters:
  ///   - allowed: What the guest allows, and whether macOS asks once more.
  ///   - adderRunning: Whether the add's process still runs.
  /// - Returns: The snapshot.
  /// - Throws: When the reply is not a status.
  private func snapshot(allowed: [String: Any], adderRunning: Bool = true) throws -> OnboardingSnapshot {
    let vm: [String: Any] = [
      "name": "vm", "lifecycle": "adding", "adder": ["running": adderRunning],
      "steps": ["agent", "created", "started", "installed", "closed", "shown"],
      "setup": "waiting", "allowed": allowed,
    ]
    let facts = try AtlasOnboardingTesting.facts([
      "ok": true, "role": "controller", "configured": true, "candidates": [], "vm": vm,
      "desktops": ["vm": ["available": true]],
    ])
    return OnboardingSamples.snapshot(facts)
  }

  @Test("while macOS asks once more in the VM, the allow screen says so in one line under its two ticks")
  func macOSAsksOnceMore() throws {
    let asking = try snapshot(allowed: ["screenCapture": true, "accessibility": true, "asking": true])

    let screen = OnboardingPresenter.vmAllow(asking)

    #expect(screen.steps == [.done, .done])
    #expect(screen.asking == "macOS asks once more. Click Allow in the VM’s window.")
    #expect(screen.problem == nil)
    #expect(OnboardingPresenter.state(asking).footer.next?.event == .showVMWindow)
  }

  @Test("the allow screen says nothing of it while macOS asks nothing, or the guest's Atlas does not say")
  func nothingAsked() throws {
    let allowing = try snapshot(allowed: ["screenCapture": true, "accessibility": false, "asking": false])
    let older = try snapshot(allowed: ["screenCapture": true, "accessibility": true])

    #expect(OnboardingPresenter.vmAllow(allowing).asking == nil)
    #expect(OnboardingPresenter.vmAllow(allowing).steps == [.done, .current])
    #expect(OnboardingPresenter.vmAllow(older).asking == nil)
  }

  /// What the allow screen says under its steps for each of `allowed`, in order.
  ///
  /// - Parameter allowed: What the guest allows at each reading.
  /// - Returns: The line at each reading.
  /// - Throws: When a reply is not a status.
  private func lines(_ allowed: [[String: Any]]) throws -> [String?] {
    try allowed.map { OnboardingPresenter.vmAllow(try snapshot(allowed: $0)).asking }
  }

  @Test("both on, then checking, then macOS asks, then nothing: the screen says each in turn under its two ticks")
  func theOrderWithMacOSAsking() throws {
    let said = try lines([
      ["screenCapture": true, "accessibility": false, "asking": false, "checking": false],
      ["screenCapture": true, "accessibility": true, "asking": false, "checking": true],
      ["screenCapture": true, "accessibility": true, "asking": true, "checking": false],
      ["screenCapture": true, "accessibility": true, "asking": false, "checking": false],
    ])

    #expect(
      said == [
        nil,
        "Atlas is checking the VM’s screen.",
        "macOS asks once more. Click Allow in the VM’s window.",
        nil,
      ]
    )
  }

  @Test("both on, then checking, then nothing when macOS asks nothing")
  func theOrderWithNothingAsked() throws {
    let said = try lines([
      ["screenCapture": true, "accessibility": true, "asking": false, "checking": true],
      ["screenCapture": true, "accessibility": true, "asking": false, "checking": false],
    ])

    #expect(said == [OnboardingWords.vmChecksScreen, nil])
  }

  @Test("an add that stopped while macOS asks says why it is held, and keeps what macOS asks beside it")
  func heldWhileAsking() throws {
    let stopped = try snapshot(
      allowed: ["screenCapture": true, "accessibility": true, "asking": true],
      adderRunning: false
    )

    let screen = OnboardingPresenter.vmAllow(stopped)

    #expect(screen.problem == OnboardingWords.vmStopped)
    #expect(screen.asking == OnboardingWords.vmAsksAgain)
  }
}
