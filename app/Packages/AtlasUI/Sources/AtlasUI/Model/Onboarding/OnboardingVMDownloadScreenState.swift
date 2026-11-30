/// macOS coming down from Apple for the VM.
public struct OnboardingVMDownloadScreenState: Equatable, Sendable {
  /// How much is downloaded, from 0 to 1; nil while it is not known.
  public var fraction: Double?
  /// What the line under the meter says: how much is downloaded of the whole, such as "12.4 GB of 25.6 GB", or, before
  /// any is, what Atlas does now, such as "Checking this Mac…", so the meter never sits empty without words. Nil only
  /// once the add is held with nothing downloaded, when ``problem`` says why.
  public var caption: String?
  /// Whether the add is held, its process ended or failed: the meter keeps its length in grey.
  public var isHeld: Bool
  /// Why the add is held, under the meter; nil while it goes on.
  public var problem: String?

  /// Creates the download's state.
  ///
  /// - Parameters:
  ///   - fraction: How much is downloaded, from 0 to 1; nil while it is not known.
  ///   - caption: What the line under the meter says: the amount downloaded, or what Atlas does before any is.
  ///   - isHeld: Whether the add is held; false by default.
  ///   - problem: Why the add is held; nil, by default, while it goes on.
  public init(fraction: Double?, caption: String?, isHeld: Bool = false, problem: String? = nil) {
    self.fraction = fraction
    self.caption = caption
    self.isHeld = isHeld
    self.problem = problem
  }
}
