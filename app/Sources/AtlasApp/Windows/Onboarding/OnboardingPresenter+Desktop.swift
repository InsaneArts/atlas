import AtlasOnboarding
import AtlasUI

/// The choice of where agents work and the VM's path: the rows of the choice, the download, the install and the
/// permissions, each with why the add is held when it is, and their footers.
extension OnboardingPresenter {
  /// The choice: Second Login, VM and Cloud in order, the one picked filled, a kind this Mac cannot have now dimmed with
  /// why.
  ///
  /// - Parameter snapshot: What the controller holds.
  /// - Returns: The choice's rows.
  static func desktop(_ snapshot: OnboardingSnapshot) -> OnboardingDesktopScreenState {
    let picked = snapshot.shownDesktop
    return OnboardingDesktopScreenState(
      items: DesktopChoice.all(snapshot.facts, adding: snapshot.choices.adding)
        .map { choice in
          OnboardingDesktopItem(
            id: choice.kind.shown,
            standing: choice.lack.map { .notYet(OnboardingWords.lack($0)) } ?? .choice(isPicked: choice.kind == picked)
          )
        }
    )
  }

  /// The download: how much of macOS is down, held in grey with why once the add stopped or failed. While the add goes
  /// on, the line under the meter always says something (``downloadCaption(_:)``), so the meter never sits empty
  /// without words.
  ///
  /// - Parameter snapshot: What the controller holds.
  /// - Returns: The download's screen.
  static func vmDownload(_ snapshot: OnboardingSnapshot) -> OnboardingVMDownloadScreenState {
    let problem = vmProblem(snapshot)
    return OnboardingVMDownloadScreenState(
      fraction: snapshot.vm?.progress?.downloaded,
      caption: problem == nil ? downloadCaption(snapshot) : OnboardingWords.downloaded(snapshot.vm?.progress),
      isHeld: problem != nil,
      problem: problem
    )
  }

  /// What the line under the download's meter says while the add goes on: that Atlas waits for the person's answer
  /// until the add this window asked for has left the approval window; then how much is down of the whole; and before
  /// any is, what Atlas does, as Atlas VM says it.
  ///
  /// - Parameter snapshot: What the controller holds.
  /// - Returns: The line.
  static func downloadCaption(_ snapshot: OnboardingSnapshot) -> String {
    if let waiting = vmWaiting(snapshot) { return waiting }
    let progress = snapshot.vm?.progress
    return OnboardingWords.downloaded(progress) ?? OnboardingWords.beforeDownload(progress?.phase)
  }

  /// What Atlas waits for before the add goes on, said in one line on each of the VM's screens: the person's answer in
  /// the approval window, from this window asking for the add, or asking it to go on, until that add has left the
  /// approval window. Nil while it waits for nothing.
  ///
  /// - Parameter snapshot: What the controller holds.
  /// - Returns: The line, or nil.
  static func vmWaiting(_ snapshot: OnboardingSnapshot) -> String? {
    snapshot.awaitsAnswer ? OnboardingWords.vmAwaitingAnswer : nil
  }

  /// Making the VM: its four steps as the add has done them, how much of macOS is installed while it goes on, what
  /// Atlas waits for once the add is asked again, and why it is held.
  ///
  /// - Parameter snapshot: What the controller holds.
  /// - Returns: The install's screen.
  static func vmInstall(_ snapshot: OnboardingSnapshot) -> OnboardingVMInstallScreenState {
    let problem = vmProblem(snapshot)
    return OnboardingVMInstallScreenState(
      steps: (snapshot.vm ?? VMFacts()).makingSteps.map(\.stepState),
      installed: problem == nil ? snapshot.vm?.progress?.installed : nil,
      waiting: vmWaiting(snapshot),
      problem: problem
    )
  }

  /// The permissions in the VM's window, as the guest says it allows them, what their ticks do not say of that window
  /// meanwhile (``vmInWindow(_:)``), and why the add is held.
  ///
  /// - Parameter snapshot: What the controller holds.
  /// - Returns: The allow screen.
  static func vmAllow(_ snapshot: OnboardingSnapshot) -> OnboardingVMAllowScreenState {
    let vm = snapshot.vm ?? VMFacts()
    return OnboardingVMAllowScreenState(
      steps: vm.allowSteps.map(\.stepState),
      // Asked to go on from here, nothing happens in the VM's window until the person answers: that comes first.
      asking: vmWaiting(snapshot) ?? vmInWindow(vm),
      problem: vmProblem(snapshot)
    )
  }

  /// What the two permissions' ticks do not say of the VM's window, so the screen never sits on two ticks with nothing
  /// said: what macOS asks once more there, else that Atlas is checking the VM's screen once both are on; nil while
  /// neither.
  ///
  /// - Parameter vm: The VM's facts.
  /// - Returns: The line, or nil.
  static func vmInWindow(_ vm: VMFacts) -> String? {
    if vm.asksAgain { return OnboardingWords.vmAsksAgain }
    return vm.checksScreen ? OnboardingWords.vmChecksScreen : nil
  }

  /// Why the VM's add is held: its process ended, or it failed and why; nil while it goes on.
  ///
  /// - Parameter snapshot: What the controller holds.
  /// - Returns: The line, or nil.
  static func vmProblem(_ snapshot: OnboardingSnapshot) -> String? {
    switch snapshot.vmAdd {
    case .running: nil
    case .stopped: OnboardingWords.vmStopped
    case .failed(let reason): OnboardingWords.vmFailed(reason)
    }
  }

  /// The choice's footer: Back to the welcome, and Continue, ready at once, as Second Login is always picked when
  /// nothing else is. Opened from Settings' Add a Desktop…, it has no welcome to go back to, and Continue waits while
  /// nothing can be picked.
  ///
  /// - Parameters:
  ///   - snapshot: What the controller holds.
  ///   - step: The choice.
  /// - Returns: The footer.
  static func desktopFooter(_ snapshot: OnboardingSnapshot, step: OnboardingStep) -> OnboardingFooterState {
    let idle = snapshot.working == nil
    return OnboardingFooterState(
      back: snapshot.choices.adding
        ? nil : OnboardingFooterAction(title: .back, event: .back, isEnabled: idle, isDefault: false),
      next: OnboardingFooterAction(
        title: .continue,
        event: .continueDesktop,
        isEnabled: idle && snapshot.shownDesktop != nil,
        isDefault: true
      ),
      track: step.track(onVM: snapshot.onVM)
    )
  }

  /// The VM's footer while its add works: Continue dimmed until the VM is made, or on the permissions Show the VM's
  /// Window, which brings the window that guides them to the front; Go On once its process ended, Try Again once it
  /// failed. Back goes to the choice only from a download before anything of the VM was made.
  ///
  /// - Parameters:
  ///   - snapshot: What the controller holds.
  ///   - step: The download, the install or the permissions.
  /// - Returns: The footer.
  static func vmFooter(_ snapshot: OnboardingSnapshot, step: OnboardingStep) -> OnboardingFooterState {
    let add = snapshot.vmAdd
    let next =
      switch add {
      case .running where step == .allowVM:
        OnboardingFooterAction(title: .showVMWindow, event: .showVMWindow, isEnabled: true, isDefault: true)
      case .running:
        OnboardingFooterAction(title: .continue, event: .continueFinishing, isEnabled: false, isDefault: false)
      case .stopped: OnboardingFooterAction(title: .goOn, event: .goOnAdding, isEnabled: true, isDefault: true)
      case .failed: OnboardingFooterAction(title: .tryAgain, event: .retryAdding, isEnabled: true, isDefault: true)
      }
    let unmade = step == .downloadVM && snapshot.vm == nil && add != .running
    return OnboardingFooterState(
      back: unmade ? OnboardingFooterAction(title: .back, event: .back, isEnabled: true, isDefault: false) : nil,
      next: next,
      track: step.track(onVM: true)
    )
  }
}
