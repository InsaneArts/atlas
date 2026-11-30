extension VMFacts {
  /// Where the four steps of making the VM stand: install macOS, start the VM, set up Atlas inside, connect to Atlas.
  /// The first not done is the current one.
  public var makingSteps: [StepProgress] {
    Self.inOrder([
      steps.contains(.created),
      steps.contains(.started),
      steps.contains(.installed),
      steps.contains(.closed),
    ])
  }

  /// Where the two permissions stand in the VM's window: Screen & System Audio Recording, then Accessibility. The first
  /// not allowed is the current one.
  public var allowSteps: [StepProgress] {
    let both = steps.contains(.allowed) || setup == .resuming || setup == .done
    return Self.inOrder([both || recordingAllowed, both || accessibilityAllowed])
  }

  /// Whether macOS asks once more in the VM's window, whether Atlas may see its screen without asking each time,
  /// while the add still waits there: never once the add found its setup done and went on.
  public var asksAgain: Bool {
    asking && !hasGoneOn
  }

  /// Whether both permissions are allowed and Atlas in the VM is still checking its screen, with nothing asked yet,
  /// while the add still waits there: the setup is not done until it has.
  public var checksScreen: Bool {
    checking && !asking && !hasGoneOn
  }

  /// Whether the add found the VM's setup done and went on from its window.
  private var hasGoneOn: Bool {
    steps.contains(.allowed) || setup == .resuming || setup == .done
  }

  /// Each of `done` done, and the first that is not current, the rest waiting.
  ///
  /// - Parameter done: Whether each step is done, in order.
  /// - Returns: Where each stands.
  static func inOrder(_ done: [Bool]) -> [StepProgress] {
    let current = done.firstIndex(of: false)
    return done.indices.map { index in
      if done[index] { return .done }
      return index == current ? .current : .waiting
    }
  }
}
