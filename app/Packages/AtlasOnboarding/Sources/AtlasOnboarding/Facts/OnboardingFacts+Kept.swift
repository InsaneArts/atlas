extension OnboardingFacts {
  /// These facts, each VM being added keeping how far making it got from `previous` when this reading does not say
  /// (``VMFacts/keepingProgress(of:)``): a reading Atlas VM did not answer in time never takes the window back from
  /// the install to the download, nor empties the download's meter.
  ///
  /// - Parameter previous: The facts read before.
  /// - Returns: These facts, how far each making got read now or carried over.
  public func keepingProgress(of previous: OnboardingFacts) -> OnboardingFacts {
    var kept = self
    kept.vm = vm?.keepingProgress(of: previous.vm)
    kept.adding = adding?.keepingProgress(of: previous.adding)
    return kept
  }
}
