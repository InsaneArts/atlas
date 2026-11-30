extension VMAdd {
  /// How closely the setup window follows the add of `vm` while it stands so. Not at all once the add does not run.
  /// As work that waits for the person while the approval window still asks, and from the VM's window opening on,
  /// where nothing moves until they allow Atlas there, which can take many minutes. As work that moves by itself in
  /// between: macOS coming down and being installed, the VM made, started and connected.
  ///
  /// That close pace is only for a VM that is this account's only one. Each reading of the desktops asks every VM
  /// already made how it is, its keeper judged first by a process of its own, so beside another VM even an add that
  /// moves by itself is followed no closer than one that waits.
  ///
  /// - Parameters:
  ///   - vm: The VM, once its add has a record.
  ///   - answered: Whether the person has answered the approval window of this run of the add; true for an add the
  ///     window did not ask for, whose process the facts say runs.
  ///   - alone: Whether the last list of this account's desktops showed no VM other than the one being added; false
  ///     until a list has said so.
  /// - Returns: The work the readings follow, or nil for none.
  public func work(of vm: VMFacts?, answered: Bool, alone: Bool) -> ReadingPace.Work? {
    guard self == .running else { return nil }
    guard answered, alone, let vm else { return .waiting }
    switch vm.stage {
    case .download, .install: return .moving
    case .allow, .check: return .waiting
    }
  }
}
