/// Which key types each character on one keyboard layout, with Shift or
/// not.
struct KeyChart: Sendable {
  private let keys: [Character: KeyStroke]

  /// The layout whose keys type each character as `keys` says. Return and
  /// Enter are never among them.
  init(_ keys: [Character: KeyStroke]) {
    self.keys = keys.filter {
      !KeyStroke.sending
        .contains($0.value.code)
    }
  }

  /// The key that types `character`; none when no key types it here.
  func stroke(for character: Character) -> KeyStroke? {
    keys[character]
  }

  /// The keys of the U.S. layout, as their virtual key codes name them: its
  /// letters, digits and hyphen, what a VM made by Atlas types with until
  /// its person picks another.
  static let us: KeyChart = {
    let lower: [(Character, UInt16)] = [
      ("a", 0), ("s", 1), ("d", 2), ("f", 3), ("h", 4), ("g", 5), ("z", 6), ("x", 7), ("c", 8), ("v", 9),
      ("b", 11), ("q", 12), ("w", 13), ("e", 14), ("r", 15), ("y", 16), ("t", 17), ("o", 31), ("u", 32),
      ("i", 34), ("p", 35), ("l", 37), ("j", 38), ("k", 40), ("n", 45), ("m", 46),
    ]
    let plain: [(Character, UInt16)] = [
      ("1", 18), ("2", 19), ("3", 20), ("4", 21), ("6", 22), ("5", 23), ("9", 25), ("7", 26), ("-", 27),
      ("8", 28), ("0", 29),
    ]
    var keys: [Character: KeyStroke] = [:]
    for (character, code) in lower + plain {
      keys[character] = KeyStroke(code: code)
    }
    for (character, code) in lower {
      keys[Character(character.uppercased())] = KeyStroke(code: code, shift: true)
    }
    return KeyChart(keys)
  }()
}
