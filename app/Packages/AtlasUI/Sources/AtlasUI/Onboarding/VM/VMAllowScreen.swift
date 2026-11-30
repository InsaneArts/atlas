import SwiftUI

/// The person allows Atlas in the VM's own window, which guides each step beside the VM: this screen points there,
/// with the two permissions as steps, live as the guest says, the one to do now marked as in the VM's window, what
/// happens there once both are on (Atlas checking the VM's screen, then what macOS asks once more), and why the add
/// is held when it is. Show the VM's Window in the footer brings that window to the front; the screen moves on by
/// itself once both are allowed, checked, and nothing is asked.
struct VMAllowScreen: View {
  /// The two permissions.
  let state: OnboardingVMAllowScreenState

  /// The header, the two steps, and one status line: why the add is held, else what happens in the VM's window.
  var body: some View {
    ScreenColumn {
      OnboardingHeader(
        label: "VM",
        title: OnboardingScreen.vmAllowTitle,
        tail: OnboardingScreen.vmAllowTail,
        lede: "The VM’s window shows each step. Do them there."
      )
      StepList(steps: Self.steps(state))
        .padding(.top, OnboardingLayout.Rhythm.paragraph)
      if let line = Self.line(state) {
        StatusSlot(line: StatusLine(kind: line.kind, text: line.text))
      }
    }
  }

  /// The one line under the steps: why the add is held, which comes first; else what happens in the VM's window that
  /// the steps do not say, as work under way; none while neither.
  ///
  /// - Parameter state: The allow screen.
  /// - Returns: The line's kind and words, or nil.
  static func line(_ state: OnboardingVMAllowScreenState) -> (kind: StatusLine.Kind, text: String)? {
    if let problem = state.problem { return (.problem, problem) }
    return state.asking.map { (.working, $0) }
  }

  /// Screen & System Audio Recording, then Accessibility, each where the guest says it stands, the one to do now
  /// saying where.
  ///
  /// - Parameter state: The allow screen.
  /// - Returns: The two steps.
  static func steps(_ state: OnboardingVMAllowScreenState) -> [StepList.Step] {
    let titles = ["Screen & System Audio Recording", "Accessibility"]
    return zip(titles, state.steps)
      .map { title, step in
        StepList.Step(title: title, detail: step == .current ? "In the VM’s window" : "", state: step)
      }
  }
}

#if DEBUG
  #Preview("Allow") {
    VMAllowScreen(state: PreviewStates.onboardingVMAllowScreen)
      .onboardingSample()
  }

  #Preview("macOS asks once more") {
    VMAllowScreen(
      state: OnboardingVMAllowScreenState(
        steps: [.done, .done],
        asking: String("macOS asks once more. Click Allow in the VM’s window.")
      )
    )
    .onboardingSample()
  }
#endif
