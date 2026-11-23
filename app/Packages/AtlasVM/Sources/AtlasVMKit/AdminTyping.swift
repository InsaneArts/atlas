/// What Fill In types into the VM for macOS's administrator prompt: the
/// name, Tab, then the password, each character by the key that types it on
/// a layout of Atlas VM's own, and only those keys. Never Return: the person
/// sends the prompt.
enum AdminTyping {
  /// The keys that type `name`, Tab, then `password` on `map`; none when a
  /// character of either has no key there.
  static func strokes(name: String, password: String, on map: KeyChart) -> [KeyStroke]? {
    var strokes: [KeyStroke] = []
    for character in name {
      guard let stroke = map.stroke(for: character) else { return nil }
      strokes.append(stroke)
    }
    strokes.append(.tab)
    for character in password {
      guard let stroke = map.stroke(for: character) else { return nil }
      strokes.append(stroke)
    }
    return strokes
  }
}
