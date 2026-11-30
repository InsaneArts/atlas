extension FollowedAdd {
  /// How a followed add stands, by a reading of the desktops alone.
  public enum Standing: Equatable, Sendable {
    /// It goes on: the VM as it is now.
    case goingOn(VMFacts)
    /// The VM is made and listed: its check comes next, as after an add the window asked for.
    case added(VMFacts)
    /// It was not made and is no longer being added: its record is gone, or the VM is being removed.
    case gone
  }
}
