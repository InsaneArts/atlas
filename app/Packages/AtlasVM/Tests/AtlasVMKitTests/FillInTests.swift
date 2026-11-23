import Foundation
import Testing

@testable import AtlasVMKit

@Suite("Fill In's keys, sent only while the window may take them")
@MainActor
struct FillInTests {
  /// The setup window as a fill meets it: whether it may still take keys, and the keys it took.
  final class Window {
    var open = true
    var pressed: [KeyStroke] = []
  }

  let strokes = [
    KeyStroke(code: 0), KeyStroke(code: 1), KeyStroke(code: 2), KeyStroke(code: 3), KeyStroke(code: 4),
    KeyStroke(code: 5), KeyStroke(code: 6), KeyStroke(code: 7),
  ]

  @Test("every key is sent, in order, while the window stays open")
  func allSent() async {
    let window = Window()

    let whole = await StrokeSending.send(
      strokes,
      allowed: { window.open },
      press: { window.pressed.append($0) },
      pause: {}
    )

    #expect(whole)
    #expect(window.pressed == strokes)
  }

  @Test("closing the window mid-fill sends no further key")
  func closedMidFill() async {
    let window = Window()

    let whole = await StrokeSending.send(
      strokes,
      allowed: { window.open },
      press: { stroke in
        window.pressed.append(stroke)
        // The person closes the window right after the third key.
        if window.pressed.count == 3 {
          window.open = false
        }
      },
      pause: {}
    )

    #expect(!whole)
    #expect(window.pressed == Array(strokes.prefix(3)))
  }

  @Test("a fill cancelled mid-way, as its window's close cancels it, sends no further key")
  func cancelledMidFill() async {
    let window = Window()
    let strokes = strokes

    let fill = Task { @MainActor in
      await StrokeSending.send(
        strokes,
        allowed: { true },
        press: { stroke in
          window.pressed.append(stroke)
          if window.pressed.count == 2 {
            withUnsafeCurrentTask { $0?.cancel() }
          }
        },
        pause: { try Task.checkCancellation() }
      )
    }
    let whole = await fill.value

    #expect(!whole)
    #expect(window.pressed == Array(strokes.prefix(2)))
  }

  @Test("a window that may not take keys from the start takes none")
  func neverAllowed() async {
    let window = Window()
    window.open = false

    let whole = await StrokeSending.send(
      strokes,
      allowed: { window.open },
      press: { window.pressed.append($0) },
      pause: {}
    )

    #expect(!whole)
    #expect(window.pressed.isEmpty)
  }
}
