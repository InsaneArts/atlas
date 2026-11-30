import SwiftUI

/// The guide beside the VM in a new VM's setup window, in the window's own chrome: the two permissions as steps, live
/// as Atlas tells them, the one to turn on now with what to do in the VM, and the administrator's card for macOS's
/// prompt; while Atlas restarts in the VM, a spinner and what comes next; once both are allowed, a spinner while
/// Atlas checks the VM's screen; while macOS asks once more in the VM, what to click there; and only once Atlas has
/// checked and nothing is asked, that the window closes by itself.
public struct VMGuideView: View {
  /// Where the permissions stand, and the administrator.
  let state: VMGuideState
  /// Receives the guide's events.
  let send: @MainActor (VMGuideEvent) -> Void

  /// Creates the guide.
  ///
  /// - Parameters:
  ///   - state: Where the permissions stand, and the administrator.
  ///   - send: Receives the guide's events.
  public init(state: VMGuideState, send: @escaping @MainActor (VMGuideEvent) -> Void) {
    self.state = state
    self.send = send
  }

  /// The label, the title and its line, the steps, then what the guide says under them.
  public var body: some View {
    VStack(alignment: .leading, spacing: .zero) {
      GroupLabel(text: "Setup")
        .padding(.bottom, VMGuideLayout.label)
      Text("Allow Atlas")
        .textStyle(.title3, weight: .semibold)
        .foregroundStyle(Color.textPrimary)
        .accessibilityAddTraits(.isHeader)
      Text("Turn on two switches in the VM.")
        .textStyle(.body)
        .foregroundStyle(Color.textSecondary)
        .padding(.top, VMGuideLayout.title)
      StepList(steps: Self.steps(state))
        .padding(.top, VMGuideLayout.steps)
      under
    }
    .padding(.top, VMGuideLayout.top)
    .padding(.horizontal, VMGuideLayout.inset)
    .padding(.bottom, VMGuideLayout.inset)
    .frame(width: VMGuideLayout.width, alignment: .leading)
    .frame(maxHeight: .infinity, alignment: .top)
    .background(Color.ground)
    .overlay(alignment: .leading) {
      SeparatorLine(axis: .vertical)
    }
  }

  /// What macOS asks once more in the VM, and what to click there.
  static let asking = (
    title: "macOS asks once more.",
    line: "Click Allow in the VM, so Atlas can see the screen without asking each time."
  )

  /// What the guide says once both are allowed, Atlas has checked the VM's screen and nothing is asked.
  static let done = (title: "Atlas is allowed.", line: "This window closes by itself.")

  /// What the guide says while Atlas restarts in the VM.
  static let restarting = "Atlas is restarting in the VM to use Screen Recording. Accessibility is next."

  /// What the guide says once both are allowed, while Atlas checks the VM's screen to see whether macOS asks once
  /// more.
  static let checking = "Atlas is checking the VM’s screen."

  /// What the guide says under the steps: first what macOS asks once more, while it does; then the footnote and the
  /// card while a permission is turned on, the restart's spinner and words, the check's spinner and words, or that
  /// Atlas is allowed.
  @ViewBuilder private var under: some View {
    if state.isAsking {
      said(Self.asking.title, Self.asking.line)
    }
    switch state.saying {
    case .allowing:
      Note(
        text: "System Settings opens at this page by itself. Atlas notices each switch on its own.",
        alignment: .leading
      )
      .padding(.top, VMGuideLayout.note)
      .padding(.horizontal, VMGuideLayout.lineInset)
      if let admin = state.card {
        VMGuideAdminCard(admin: admin, send: send)
          .padding(.top, VMGuideLayout.block)
      }
    case .restarting:
      working(Self.restarting)
    case .checking:
      working(Self.checking)
    case .done:
      said(Self.done.title, Self.done.line)
    case nil:
      EmptyView()
    }
  }

  /// A spinner and what Atlas does in the VM meanwhile, under the steps.
  ///
  /// - Parameter text: What Atlas does.
  /// - Returns: The spinner and the words.
  private func working(_ text: String) -> some View {
    HStack(alignment: .top, spacing: VMGuideLayout.spinnerGap) {
      Spinner(size: IconSize.xsPlus, arc: Color.textSecondary, track: Color.fillTrack)
        .padding(.top, Spacing.half)
      Text(text)
        .textStyle(.body)
        .foregroundStyle(Color.textPrimary)
        .fixedSize(horizontal: false, vertical: true)
    }
    .padding(.top, VMGuideLayout.block)
    .padding(.horizontal, VMGuideLayout.lineInset)
    .accessibilityElement(children: .combine)
  }

  /// Two lines under the steps, read as one: what stands, then what follows from it.
  ///
  /// - Parameters:
  ///   - title: What stands.
  ///   - line: What follows from it.
  /// - Returns: The two lines.
  private func said(_ title: String, _ line: String) -> some View {
    VStack(alignment: .leading, spacing: .zero) {
      Text(title)
        .foregroundStyle(Color.textPrimary)
      Text(line)
        .foregroundStyle(Color.textSecondary)
        .fixedSize(horizontal: false, vertical: true)
    }
    .textStyle(.body)
    .padding(.top, VMGuideLayout.block)
    .padding(.horizontal, VMGuideLayout.lineInset)
    .accessibilityElement(children: .combine)
  }

  /// Screen & System Audio Recording, then Accessibility, each where Atlas last told: Allowed once on, what to do in
  /// the VM for the one to turn on now, Next for Accessibility while Atlas restarts, else its title alone. Before Atlas
  /// tells, both wait with their titles alone.
  ///
  /// - Parameter state: The guide.
  /// - Returns: The two steps.
  static func steps(_ state: VMGuideState) -> [StepList.Step] {
    let titles = ["Screen & System Audio Recording", "Accessibility"]
    return titles.indices.map { index in
      let standing = state.standings.indices.contains(index) ? state.standings[index] : .later
      return switch standing {
      case .allowed: StepList.Step(title: titles[index], detail: "Allowed", state: .done)
      case .current: StepList.Step(title: titles[index], detail: "In System Settings, turn on Atlas.", state: .current)
      case .next: StepList.Step(title: titles[index], detail: "Next", state: .waiting)
      case .later: StepList.Step(title: titles[index], detail: "", state: .waiting)
      }
    }
  }
}

#if DEBUG
  #Preview("Allowing") {
    VMGuideView(state: PreviewStates.vmGuideAllowing) { _ in }
      .frame(height: VMGuideLayout.width * 2)
  }

  #Preview("Password shown") {
    VMGuideView(state: PreviewStates.vmGuideShown) { _ in }
      .frame(height: VMGuideLayout.width * 2)
  }

  #Preview("Restarting") {
    VMGuideView(state: PreviewStates.vmGuideRestarting) { _ in }
      .frame(height: VMGuideLayout.width * 2)
  }

  #Preview("Checking") {
    VMGuideView(state: PreviewStates.vmGuideChecking) { _ in }
      .frame(height: VMGuideLayout.width * 2)
  }

  #Preview("Asking") {
    VMGuideView(state: PreviewStates.vmGuideAsking) { _ in }
      .frame(height: VMGuideLayout.width * 2)
  }

  #Preview("Done") {
    VMGuideView(state: PreviewStates.vmGuideDone) { _ in }
      .frame(height: VMGuideLayout.width * 2)
  }
#endif
