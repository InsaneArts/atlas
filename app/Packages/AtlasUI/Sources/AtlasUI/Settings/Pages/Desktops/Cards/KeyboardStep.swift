/// An arrow key, as a step through a grid of controls.
enum KeyboardStep: Sendable, CaseIterable {
  /// The left arrow: the control before.
  case left
  /// The right arrow: the control after.
  case right
  /// The up arrow: the control a row up.
  case up
  /// The down arrow: the control a row down.
  case down
}
