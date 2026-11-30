extension OnboardingFacts {
  /// These facts with `vm` in place of the VM the window follows, and nothing else changed: what a reading of the
  /// desktops alone says of a VM's add, between two full readings. How far making the VM got is kept when the new
  /// reading does not say (``VMFacts/keepingProgress(of:)``).
  ///
  /// - Parameters:
  ///   - vm: The VM as read now, or nil once the window follows none.
  ///   - choices: What the person has chosen in the window, which says which VM it follows.
  /// - Returns: The facts, only that VM changed.
  public func following(_ vm: VMFacts?, choices: OnboardingChoices) -> OnboardingFacts {
    var facts = self
    let read = vm?.keepingProgress(of: followedVM(choices))
    if choices.adding {
      facts.adding = read
    } else {
      facts.vm = read
    }
    return facts
  }
}
