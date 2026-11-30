#if DEBUG
  import Testing

  @testable import AtlasUI

  @MainActor
  @Suite("The VM's install screen, waiting")
  struct VMInstallWaitingTests {
    /// What Atlas waits for once the add is asked again.
    private static let words = "Waiting for you to allow it…"

    @Test("while Atlas waits before the add goes on, the install says so in one line under the steps")
    func theInstallSaysItWaits() {
      let waiting = OnboardingVMInstallScreenState(steps: [.done, .current, .waiting, .waiting], waiting: Self.words)

      let line = VMInstallScreen.line(waiting)

      #expect(line?.kind == .working && line?.text == Self.words)
      #expect(VMInstallScreen.line(PreviewStates.onboardingVMInstallScreen) == nil, "none while the add goes on")
    }

    @Test("why the add is held comes first, as one line is all the screen keeps room for")
    func heldComesFirst() {
      let stopped = "Setting up the VM stopped."
      let held = OnboardingVMInstallScreenState(
        steps: [.current, .waiting, .waiting, .waiting],
        waiting: Self.words,
        problem: stopped
      )

      #expect(VMInstallScreen.line(held)?.kind == .problem)
      #expect(VMInstallScreen.line(held)?.text == stopped)
    }

    @Test("nothing runs while Atlas waits: the step to go on with is its title alone, with no bar and no words")
    func nothingRunsWhileWaiting() {
      let installing = OnboardingVMInstallScreenState(
        steps: [.current, .waiting, .waiting, .waiting],
        installed: 0.4,
        waiting: Self.words
      )
      let starting = PreviewStates.onboardingVMInstallWaitingScreen

      #expect(VMInstallScreen.steps(installing).allSatisfy { $0.meter == nil && $0.detail.isEmpty })
      #expect(VMInstallScreen.steps(starting).allSatisfy { $0.meter == nil && $0.detail.isEmpty })
      #expect(VMInstallScreen.steps(starting).map(\.state) == [.done, .current, .waiting, .waiting])
    }
  }
#endif
