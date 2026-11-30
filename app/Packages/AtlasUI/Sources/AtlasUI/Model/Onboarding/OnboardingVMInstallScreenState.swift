/// Atlas making the VM: install macOS, start the VM, set up Atlas inside, connect to Atlas.
public struct OnboardingVMInstallScreenState: Equatable, Sendable {
  /// Where each of the four steps stands, in order.
  public var steps: [StepState]
  /// How much of macOS is installed into the VM, from 0 to 1, while it installs; nil while it is not known.
  public var installed: Double?
  /// What Atlas waits for before the add goes on, under the steps, such as the person's answer once the add is
  /// asked again; nil while it waits for nothing.
  public var waiting: String?
  /// Why the add is held, under the steps; nil while it goes on.
  public var problem: String?

  /// Creates the install's state.
  ///
  /// - Parameters:
  ///   - steps: Where each of the four steps stands, in order.
  ///   - installed: How much of macOS is installed, from 0 to 1; nil, by default, while it is not known.
  ///   - waiting: What Atlas waits for before the add goes on; nil, by default, while it waits for nothing.
  ///   - problem: Why the add is held; nil, by default, while it goes on.
  public init(steps: [StepState], installed: Double? = nil, waiting: String? = nil, problem: String? = nil) {
    self.steps = steps
    self.installed = installed
    self.waiting = waiting
    self.problem = problem
  }
}
