import AppKit
import AtlasUI
import AtlasVMKit
import SwiftUI

/// The guide beside the VM in a new VM's setup window: it draws what Atlas last told it of the setup, and the
/// administrator for macOS's prompt, and types the name and password into the VM only when the person presses Fill
/// In. Nothing else makes it type: no request, no timer. Its window's close ends a fill under way at once.
@MainActor
final class VMGuideController {
  private var guide: SetupGuide?
  private var admin: AdminHint?
  /// Whether the last Fill In found a character it could not type.
  private var cannotFill = false
  /// Whether the window may take a key now: still open as this run's setup window, the VM's view taking keys.
  private let typable: @MainActor () -> Bool
  /// Gives the VM's view the keys, as a fill begins.
  private let focus: @MainActor () -> Void
  /// Presses one key in the VM.
  private let press: @MainActor (KeyStroke) -> Void
  private let host: NSHostingView<VMGuideView>
  /// The fill under way, until it ends or is revoked, and which fill it is.
  private var filling: Task<Void, Never>?
  private var fills = 0

  /// The pause between two keys, so the VM's keyboard takes each in turn.
  private static let between = Duration.milliseconds(12)

  /// The guide of a setup window whose administrator is `admin`, none when no password is kept, pressing keys in
  /// the VM with `press` while `typable` holds, the VM's view given the keys by `focus` as a fill begins.
  init(
    admin: AdminHint?,
    typable: @escaping @MainActor () -> Bool,
    focus: @escaping @MainActor () -> Void,
    press: @escaping @MainActor (KeyStroke) -> Void
  ) {
    self.admin = admin
    self.typable = typable
    self.focus = focus
    self.press = press
    host = NSHostingView(rootView: VMGuideView(state: VMGuideState(guide: nil, admin: admin)) { _ in })
    draw()
  }

  /// The guide's view.
  var view: NSView { host }

  /// Draw `guide`, as Atlas told it now; a fill under way ends once nothing is to be turned on, or macOS asks.
  func show(_ guide: SetupGuide) {
    self.guide = guide
    if !guide.mayFillIn {
      revoke()
    }
    draw()
  }

  /// End the fill under way at once, before its next key: the window closed, or is no longer the setup window.
  func revoke() {
    filling?.cancel()
    filling = nil
  }

  /// What the person did in the guide.
  private func send(_ event: VMGuideEvent) {
    switch event {
    case .fillIn:
      fillIn()
    case .showPassword where admin?.revealed == false, .hidePassword where admin?.revealed == true:
      admin?.toggle()
      cannotFill = false
      draw()
    case .showPassword, .hidePassword:
      break
    }
  }

  /// Type the administrator's name, Tab and password into the VM while a permission is to be turned on there: the
  /// person's press alone, one fill at a time, each key only while the window may take it. Never Return. A character
  /// it cannot type stops it before any key, and the card says so.
  private func fillIn() {
    guard filling == nil, let admin, guide?.mayFillIn == true else { return }
    focus()
    guard typable() else { return }
    guard let strokes = admin.strokes else {
      cannotFill = true
      draw()
      return
    }
    let typable = typable
    let press = press
    fills += 1
    let fill = fills
    filling = Task { [weak self] in
      _ = await StrokeSending.send(strokes, allowed: typable, press: press) {
        try await Task.sleep(for: Self.between)
      }
      // A fill revoked meanwhile leaves a later one's mark alone.
      if self?.fills == fill {
        self?.filling = nil
      }
    }
  }

  /// Draw the guide as it stands now.
  private func draw() {
    let state = VMGuideState(guide: guide, admin: admin, cannotFill: cannotFill)
    host.rootView = VMGuideView(state: state) { [weak self] event in
      self?.send(event)
    }
  }
}
