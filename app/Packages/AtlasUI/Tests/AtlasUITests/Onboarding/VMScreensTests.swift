#if DEBUG
  import Testing

  @testable import AtlasUI

  @MainActor
  @Suite("The VM's setup screens")
  struct VMScreensTests {
    @Test("installing macOS carries a thin bar and its percentage; done and waiting steps are their titles alone")
    func installing() {
      let steps = VMInstallScreen.steps(PreviewStates.onboardingVMInstallingScreen)

      #expect(steps[0].meter == StepMeter(fraction: 0.77))
      #expect(steps[0].meter?.percentage == "77%")
      #expect(steps.dropFirst().allSatisfy { $0.detail.isEmpty && $0.meter == nil })
    }

    @Test("starting, copying Atlas in and connecting each say what they do while they run, and only then")
    func runningWords() {
      let words = (1...3)
        .map { running in
          let steps = (0..<4)
            .map { index -> StepState in
              index < running ? .done : index == running ? .current : .waiting
            }
          return VMInstallScreen.steps(OnboardingVMInstallScreenState(steps: steps))
        }

      #expect(words[0][1].detail == "The first start takes a minute or two.")
      #expect(words[1][2].detail == "Copying Atlas into the VM")
      #expect(words[2][3].detail == "Connecting to Atlas in the VM")
      for (running, steps) in zip(1...3, words) {
        #expect(steps.indices.filter { !steps[$0].detail.isEmpty } == [running])
        #expect(steps.allSatisfy { $0.meter == nil })
      }
    }

    @Test("an install held by a problem shows no bar, and one not yet measured shows its track alone")
    func heldAndUnknown() {
      let held = VMInstallScreen.steps(PreviewStates.onboardingVMFailedScreen)
      let unknown = VMInstallScreen.steps(
        OnboardingVMInstallScreenState(steps: [.current, .waiting, .waiting, .waiting])
      )

      #expect(held[0].meter == nil)
      #expect(unknown[0].meter == StepMeter(fraction: nil))
      #expect(unknown[0].meter?.percentage == nil)
    }

    @Test("a running step's percentage is rounded down, so it reads 100% only once done")
    func percentage() {
      #expect(StepMeter(fraction: 0.999).percentage == "99%")
      #expect(StepMeter(fraction: 1).percentage == "100%")
      #expect(StepMeter(fraction: -1).percentage == "0%")
      #expect(StepMeter(fraction: .nan).percentage == nil)
    }

    @Test("the allow screen marks the step to do now as in the VM's window, and its main button shows that window")
    func allow() {
      let steps = VMAllowScreen.steps(OnboardingVMAllowScreenState(steps: [.done, .current]))
      let footer = PreviewStates.onboardingVMAllow.footer

      #expect(steps.map(\.detail) == ["", "In the VM’s window"])
      #expect(footer.next?.title == .showVMWindow)
      #expect(footer.next?.title.words == "Show the VM’s Window")
      #expect(footer.next?.event == .showVMWindow)
      #expect(footer.next?.isEnabled == true)
    }

    @Test("the allow screen says what happens in the VM's window in one line under the steps, and why it is held first")
    func allowNote() {
      let words = "macOS asks once more. Click Allow in the VM’s window."
      let asking = OnboardingVMAllowScreenState(steps: [.done, .done], asking: words)
      let stopped = "Setting up the VM stopped."
      let held = OnboardingVMAllowScreenState(steps: [.done, .done], asking: words, problem: stopped)
      let quiet = OnboardingVMAllowScreenState(steps: [.done, .current])

      let line = VMAllowScreen.line(asking)

      #expect(line?.kind == .working && line?.text == words, "never two ticks with nothing said")
      #expect(VMAllowScreen.line(held)?.kind == .problem)
      #expect(VMAllowScreen.line(held)?.text == stopped)
      #expect(VMAllowScreen.line(quiet) == nil)
      #expect(VMAllowScreen.steps(asking).map(\.detail) == ["", ""])
    }
  }
#endif
