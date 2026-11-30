extension VMFacts {
  /// Whether the VM's own window in Atlas VM is where the person goes on, or may be: from its add's allow stage on,
  /// where that window opens for them to allow Atlas in the VM and to type there. Another window brought to the front
  /// then would cover it, or take the keyboard from it.
  public var windowMayBeOpen: Bool {
    switch stage {
    case .download, .install: false
    case .allow, .check: true
    }
  }
}
