import SwiftUI

/// The person allows Atlas in the VM's own window, which guides each step beside the VM: this screen points there,
/// with the two permissions as steps, live as the guest says, the one to do now marked as in the VM's window, and why
/// the add is held when it is. Show the VM's Window in the footer brings that window to the front; the screen moves on
/// by itself once both are allowed.
struct VMAllowScreen: View {
  /// The two permissions.
  let state: OnboardingVMAllowScreenState

  /// The header, the two steps and the status line when held.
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
      if let problem = state.problem {
        StatusSlot(line: StatusLine(kind: .problem, text: problem))
      }
    }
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
#endif
