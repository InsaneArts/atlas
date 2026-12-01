extension ActivityLog {
  /// The log as read from the records of `desktop`, a desktop other than the one viewed, its sessions keyed as the app
  /// knows them there (``HostSessionList/key(_:on:)``): each row's session and each session named.
  ///
  /// - Parameter desktop: The desktop's ID.
  /// - Returns: The log.
  public func keyed(on desktop: String) -> ActivityLog {
    var keyed = self
    for index in keyed.entries.indices {
      keyed.entries[index].session = keyed.entries[index].session
        .map { HostSessionList.key($0, on: desktop) }
    }
    let pairs = sessions.map { (HostSessionList.key($0.key, on: desktop), $0.value) }
    keyed.sessions = Dictionary(pairs) { first, _ in first }
    return keyed
  }
}
