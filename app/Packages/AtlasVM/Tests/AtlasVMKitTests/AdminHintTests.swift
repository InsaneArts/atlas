import Foundation
import Testing

@testable import AtlasVMKit

@Suite("The administrator in a setup window's guide")
struct AdminHintTests {
  let password = "bcdefghjknprstuvbcde"

  @Test("the administrator is held only in a new VM's setup window, its password hidden until the person shows it")
  func heldOnlyForSetup() throws {
    #expect(AdminHint(setup: false, password: password) == nil, "a maintenance window holds none")
    #expect(AdminHint(setup: true, password: nil) == nil, "none without the password its creation kept")
    var hint = try #require(AdminHint(setup: true, password: password))

    let hidden = hint.shown
    hint.toggle()
    let revealed = hint.shown
    hint.toggle()

    #expect(AdminHint.name == "atlas-admin")
    #expect(hidden == nil)
    #expect(revealed == ["bcdef", "ghjkn", "prstu", "vbcde"])
    #expect(hint.shown == nil, "Hide hides it again")
  }

  @Test("a hint never says its password when it is described, shown or not")
  func neverDescribed() throws {
    var hint = try #require(AdminHint(setup: true, password: password))
    hint.toggle()
    let strokes = try #require(hint.strokes)

    let described = [
      "\(hint)", String(describing: hint), String(reflecting: hint), "\(strokes)", String(reflecting: strokes),
    ]

    for said in described {
      #expect(!said.contains(password), "\(said)")
      #expect(!said.contains("bcdef"), "\(said)")
    }
  }

  @Test("Fill In selects each field's text, then types the name, Tab and the password by U.S. keys, never Return")
  func fillInTypesNameTabPassword() throws {
    let hint = try #require(AdminHint(setup: true, password: password))

    let strokes = try #require(hint.strokes)

    // a t l a s - a d m i n, as the U.S. layout's keys name them.
    let name: [UInt16] = [0, 17, 37, 0, 1, 27, 0, 2, 46, 34, 45]
    // b c d e f g h j k n p r s t u v b c d e.
    let typed: [UInt16] = [11, 8, 2, 14, 3, 5, 4, 38, 40, 45, 35, 15, 1, 17, 32, 9, 11, 8, 2, 14]
    let select = KeyStroke.selectAll.code
    #expect(strokes.map(\.code) == [select] + name + [KeyStroke.tab.code, select] + typed)
    #expect(strokes.allSatisfy { !$0.shift })
    #expect(strokes.filter(\.command) == [.selectAll, .selectAll], "each field's text selected first, nothing else")
    #expect(
      strokes.allSatisfy {
        !KeyStroke.sending
          .contains($0.code)
      },
      "no Return, no Enter"
    )
  }

  @Test("a guide that names a keyboard layout reads as one that does not: nothing the guest says chooses the keys")
  func noGuestValueChoosesTheKeys() throws {
    let window = ChangeID.repeating("b1")
    let bare =
      #"{"op":"guide","window":"\#(window.text)","steps":{"recording":false,"accessibility":false},"restarting":false}"#
    let naming =
      #"{"op":"guide","window":"\#(window.text)","steps":{"recording":false,"accessibility":false},"restarting":false,"layout":"com.apple.keylayout.French","keys":{"a":12}}"#
    let decoder = JSONDecoder()
    let hint = try #require(AdminHint(setup: true, password: password))

    let read = try decoder.decode(ControlOperation.self, from: Data(naming.utf8))
    let written = try JSONSerialization.jsonObject(with: JSONEncoder().encode(read)) as? [String: Any]

    #expect(read == (try decoder.decode(ControlOperation.self, from: Data(bare.utf8))))
    #expect(written?["layout"] == nil && written?["keys"] == nil)
    #expect(hint.strokes?.dropFirst().first == KeyStroke(code: 0), "a by the U.S. a key")
  }

  @Test("a character no key types stops Fill In before any key, and a chart's Return or Enter is never a key to type")
  func nothingInPart() throws {
    let unmappable = try #require(AdminHint(setup: true, password: "bcdefghjknprstuv€bcd"))
    let noHyphen = KeyChart(["a": KeyStroke(code: 0)])
    let returning = KeyChart(["a": KeyStroke(code: 36), "b": KeyStroke(code: 76)])

    #expect(unmappable.strokes == nil)
    #expect(AdminTyping.strokes(name: AdminHint.name, password: password, on: noHyphen) == nil)
    #expect(returning.stroke(for: "a") == nil)
    #expect(returning.stroke(for: "b") == nil)
  }
}
