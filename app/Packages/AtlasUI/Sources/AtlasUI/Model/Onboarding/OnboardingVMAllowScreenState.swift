/// The person allowing Atlas in the VM's own window: Screen & System Audio Recording, then Accessibility.
public struct OnboardingVMAllowScreenState: Equatable, Sendable {
  /// Where each of the two permissions stands, in order.
  public var steps: [StepState]
  /// What the two steps do not say of the VM's window, under them: that Atlas checks the VM's screen, or what macOS
  /// asks once more and what to click there; nil while nothing is to be said.
  public var asking: String?
  /// Why the add is held, under the steps; nil while it goes on.
  public var problem: String?

  /// Creates the allow screen's state.
  ///
  /// - Parameters:
  ///   - steps: Where each of the two permissions stands, in order.
  ///   - asking: What the steps do not say of the VM's window; nil, by default, while nothing is to be said.
  ///   - problem: Why the add is held; nil, by default, while it goes on.
  public init(steps: [StepState], asking: String? = nil, problem: String? = nil) {
    self.steps = steps
    self.asking = asking
    self.problem = problem
  }
}
