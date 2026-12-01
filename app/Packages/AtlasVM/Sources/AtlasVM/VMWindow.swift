import AppKit
import AtlasUI
import AtlasVMKit
import Virtualization

/// A VM's window, with its input: shown only while the person's hands are on the VM. A new VM's setup window has
/// the guide beside the VM, in the window's own chrome, and grows by its width so the VM's screen keeps its size.
/// Its close, by the person or by Atlas, ends Fill In at once. It opens in front of other apps' windows, on the Space
/// the person is on, and comes forward again whenever Atlas VM is made active.
@MainActor
final class VMWindow: NSObject, NSWindowDelegate {
  private let window: NSWindow
  private let machine: VZVirtualMachine
  private let view: VZVirtualMachineView
  /// The guide of a setup window; none for any other.
  private var guide: VMGuideController?
  /// Whether it closed, or began to: from then nothing is typed in it.
  private var closed = false

  /// The VM's screen in the window, in points: its display's shape.
  private static let screen = NSSize(width: 1280, height: 800)

  /// A window on `machine`, shown at once: for a new VM's setup when `setup`, with the guide beside the VM and
  /// `admin` in it for macOS's prompt.
  init(machine: VZVirtualMachine, title: String, setup: Bool, admin: AdminHint?) {
    self.machine = machine
    view = VZVirtualMachineView()
    view.virtualMachine = machine
    view.capturesSystemKeys = true
    // The guest's display keeps its mode while the window shows it, scaled:
    // a mode changed by the window would be a new display to its station.
    view.automaticallyReconfiguresDisplay = false
    let width = Self.screen.width + (setup ? VMGuideLayout.width : 0)
    var style: NSWindow.StyleMask = [.titled, .closable, .miniaturizable, .resizable]
    if setup {
      style.insert(.fullSizeContentView)
    }
    window = NSWindow(
      contentRect: NSRect(x: 0, y: 0, width: width, height: Self.screen.height),
      styleMask: style,
      backing: .buffered,
      defer: false
    )
    super.init()
    window.title = title
    window.isReleasedWhenClosed = false
    // Opened on the Space the person is on, beside a full-screen app too, never on one they cannot see.
    window.collectionBehavior = [.moveToActiveSpace, .fullScreenAuxiliary]
    window.delegate = self
    if setup {
      let guide = VMGuideController(admin: admin) { [weak self] in
        self?.typable ?? false
      } focus: { [weak self] in
        self?.focusVM()
      } press: { [weak self] stroke in
        guard let self, typable else { return }
        KeyTyper.press(stroke, in: view)
      }
      self.guide = guide
      lay(guide.view)
    } else {
      window.contentView = view
    }
    window.center()
    NotificationCenter.default
      .addObserver(
        self,
        selector: #selector(becameActive(_:)),
        name: NSApplication.didBecomeActiveNotification,
        object: nil
      )
    bringForward()
  }

  /// Bring it in front of other apps' windows, restored when minimized, and ask macOS to make Atlas VM active: a
  /// request, granted when the app in front gave way to it, as Atlas does once the person allowed what opens it. It
  /// is in front whether or not that is granted.
  func bringForward() {
    guard !closed else { return }
    front()
    NSApplication.shared
      .activate()
  }

  /// Atlas VM was made active, as Atlas makes it to show this window: it comes forward, restored when minimized.
  @objc private func becameActive(_ notification: Notification) {
    guard !closed else { return }
    front()
  }

  /// In front of other apps' windows and key, Atlas VM shown again first when it was hidden, and the window restored
  /// when minimized.
  private func front() {
    if NSApplication.shared.isHidden {
      NSApplication.shared
        .unhideWithoutActivation()
    }
    if window.isMiniaturized {
      window.deminiaturize(nil)
    }
    window.orderFrontRegardless()
    window.makeKey()
  }

  /// The VM's view on the left, scaled to keep its shape below the title bar, and the guide on the right, the
  /// window's whole height, its title bar's room added so the VM's screen keeps its size.
  private func lay(_ panel: NSView) {
    window.titlebarAppearsTransparent = true
    let content = NSView()
    window.contentView = content
    let bar = window.frame.height - window.contentLayoutRect.height
    window.setContentSize(NSSize(width: Self.screen.width + VMGuideLayout.width, height: Self.screen.height + bar))
    view.translatesAutoresizingMaskIntoConstraints = false
    panel.translatesAutoresizingMaskIntoConstraints = false
    content.addSubview(view)
    content.addSubview(panel)
    let area = NSLayoutGuide()
    content.addLayoutGuide(area)
    let fill = [
      view.widthAnchor.constraint(equalTo: area.widthAnchor),
      view.heightAnchor.constraint(equalTo: area.heightAnchor),
    ]
    for constraint in fill {
      constraint.priority = .defaultHigh
    }
    NSLayoutConstraint.activate(
      [
        panel.topAnchor.constraint(equalTo: content.topAnchor),
        panel.bottomAnchor.constraint(equalTo: content.bottomAnchor),
        panel.trailingAnchor.constraint(equalTo: content.trailingAnchor),
        panel.widthAnchor.constraint(equalToConstant: VMGuideLayout.width),
        area.leadingAnchor.constraint(equalTo: content.leadingAnchor),
        area.trailingAnchor.constraint(equalTo: panel.leadingAnchor),
        area.topAnchor.constraint(equalTo: content.safeAreaLayoutGuide.topAnchor),
        area.bottomAnchor.constraint(equalTo: content.bottomAnchor),
        view.centerXAnchor.constraint(equalTo: area.centerXAnchor),
        view.centerYAnchor.constraint(equalTo: area.centerYAnchor),
        view.widthAnchor.constraint(lessThanOrEqualTo: area.widthAnchor),
        view.heightAnchor.constraint(lessThanOrEqualTo: area.heightAnchor),
        view.widthAnchor.constraint(equalTo: view.heightAnchor, multiplier: Self.screen.width / Self.screen.height),
      ] + fill
    )
  }

  /// Whether a key may be typed in the VM now: the window not closed, on screen and key, and the VM's view taking
  /// its keys.
  private var typable: Bool {
    !closed && window.isVisible && !window.isMiniaturized && window.isKeyWindow && window.firstResponder === view
  }

  /// Give the VM's view the window's keys, as Fill In begins where the person clicked in the VM.
  private func focusVM() {
    guard !closed else { return }
    window.makeFirstResponder(view)
  }

  /// Whether it shows `machine`.
  func shows(_ machine: VZVirtualMachine) -> Bool { self.machine === machine }

  /// Whether it is open: on screen, minimized, or out of sight with Atlas VM hidden, as Hide Others leaves it, from
  /// where the person brings it back with its input; only its close makes it closed. Open, it is seen only when
  /// Atlas VM is not hidden, it is on the Space the person is on, not minimized, and some of it is not covered by
  /// other windows.
  var state: WindowState {
    let hidden = NSApplication.shared.isHidden
    return WindowState(
      open: window.isVisible || window.isMiniaturized || (hidden && !closed),
      seen: !hidden && window.isVisible && !window.isMiniaturized && window.isOnActiveSpace
        && window.occlusionState.contains(.visible)
    )
  }

  /// Draw where the setup stands, as Atlas told it now: whether this window has a guide to draw it.
  func show(_ guide: SetupGuide) -> Bool {
    guard !closed, let controller = self.guide else { return false }
    controller.show(guide)
    return true
  }

  /// Close it, any fill under way ended first.
  func close() {
    stopTyping()
    window.close()
  }

  /// The person closing it, or Atlas: any fill under way ends before its next key.
  func windowWillClose(_ notification: Notification) {
    stopTyping()
  }

  /// No more keys in it, from now.
  private func stopTyping() {
    closed = true
    guide?.revoke()
  }
}
