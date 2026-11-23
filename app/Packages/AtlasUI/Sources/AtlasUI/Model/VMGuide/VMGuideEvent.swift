/// What the person did in the guide beside a new VM's setup window.
public enum VMGuideEvent: Hashable, Sendable {
  /// Fill In: type the administrator's name, Tab and password into the VM, where the person clicked the Name field.
  case fillIn
  /// Show the password, to type it by hand.
  case showPassword
  /// Hide, the password shown.
  case hidePassword
}
