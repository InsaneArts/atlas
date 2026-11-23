import SwiftUI

/// Atlas making the VM, in four steps joined by a rail, the one running lit with what it does now: installing macOS
/// with a thin bar and its percentage, the first start's minute or two, Atlas copied in, then connected; a step done or
/// waiting is its title alone. Then why the add is held when it is. Continue waits in the footer until the VM is made,
/// or Go On or Try Again takes its place.
struct VMInstallScreen: View {
  /// The four steps.
  let state: OnboardingVMInstallScreenState

  /// The header, the steps and the status line when held.
  var body: some View {
    ScreenColumn {
      OnboardingHeader(label: "VM", title: OnboardingScreen.vmInstallTitle, tail: OnboardingScreen.vmInstallTail)
      StepList(steps: Self.steps(state))
        .padding(.top, OnboardingLayout.Rhythm.paragraph)
      if let problem = state.problem {
        StatusSlot(line: StatusLine(kind: .problem, text: problem))
      }
    }
  }

  /// Install macOS, start the VM, set up Atlas inside, connect to Atlas, each where the add puts it, the one running
  /// with its detail line.
  ///
  /// - Parameter state: The install.
  /// - Returns: The four steps.
  static func steps(_ state: OnboardingVMInstallScreenState) -> [StepList.Step] {
    let titles = ["Install macOS", "Start the VM", "Set up Atlas inside", "Connect to Atlas"]
    let running = [
      "", "The first start takes a minute or two.", "Copying Atlas into the VM", "Connecting to Atlas in the VM",
    ]
    return zip(titles.indices, state.steps)
      .map { index, step in
        guard step == .current else { return StepList.Step(title: titles[index], detail: "", state: step) }
        // Held, the install goes no further: its title alone.
        let meter = index == titles.startIndex && state.problem == nil ? StepMeter(fraction: state.installed) : nil
        return StepList.Step(title: titles[index], detail: running[index], state: step, meter: meter)
      }
  }
}

#if DEBUG
  #Preview("Install") {
    VMInstallScreen(state: PreviewStates.onboardingVMInstallScreen)
      .onboardingSample()
  }

  #Preview("Install, macOS installing") {
    VMInstallScreen(state: PreviewStates.onboardingVMInstallingScreen)
      .onboardingSample()
  }

  #Preview("Install, failed") {
    VMInstallScreen(state: PreviewStates.onboardingVMFailedScreen)
      .onboardingSample()
  }
#endif
