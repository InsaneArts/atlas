import AppKit
import AtlasUI
import SwiftUI

/// The main window: resizable to any size, with no least size of its own, the sidebar under its window buttons and the
/// content card beside it, which give way to its size as the controller fits them (``ViewerController/fitWindow(to:)``),
/// titled with the helper's name for the Window menu. It reads only while on screen, gives control back whenever it closes, hides or
/// loses focus, takes the keyboard back from the search field on a press anywhere else in it (``FieldFocus``), reads
/// the picture sheet's and the replay's keys (``ActionKeys``) and Escape for the sidebar over the card
/// (``WindowKeys``), hands VoiceOver the states that ask
/// something of the person (``ViewerController/askingStatus``), and answers the main menu's View, File, Edit and
/// Helper items (`ViewerWindow+Menus`) as the window itself, which the responder chain reaches. Built on the one
/// shell (``WindowShell``), and opened and closed by the coordinator (``WindowPresenting``).
final class ViewerWindow: NSWindow, NSWindowDelegate, WindowPresenting {
  /// The name its frame is saved under. Shipped, so it never changes.
  static let autosaveName = "AtlasViewer"
  /// 1200 by 800: the window's size the first time, until the person moves or resizes it.
  static let firstSize = NSSize(width: 1200, height: 800)
  /// 0.9: the share of a small display's room the window takes the first time, at most.
  static let firstShare: CGFloat = 0.9
  /// 6: between the sidebar's foot row and the desktops' menu over it, as between ⋯ and its menu in the panel.
  static let menuGap: CGFloat = 6

  /// The window's controller.
  let controller: ViewerController
  /// Runs once the window has closed.
  let closed: @MainActor (ViewerWindow) -> Void
  /// Open until closed, minimised included.
  private(set) var isPresented = false
  /// The empty toolbar that gives the title bar its height, so the window buttons line up with the card's header;
  /// taken off in full screen, where it would become the auto-hiding full-screen toolbar.
  private let rowToolbar = NSToolbar(identifier: "viewer")
  /// Takes the keyboard back from the search field on a press anywhere else in the window.
  private let fieldFocus = FieldFocus()

  /// Creates the window, hidden until ``present()``.
  ///
  /// - Parameters:
  ///   - controller: The window's controller.
  ///   - closed: Runs once the window has closed.
  init(controller: ViewerController, closed: @escaping @MainActor (ViewerWindow) -> Void) {
    self.controller = controller
    self.closed = closed
    super.init(
      contentRect: NSRect(origin: .zero, size: Self.openingSize(on: NSScreen.main)),
      styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
      backing: .buffered,
      defer: false
    )
    // The title is for the Window menu alone.
    title = ViewerWords.windowTitle
    titleVisibility = .hidden
    titlebarAppearsTransparent = true
    titlebarSeparatorStyle = .none
    // An empty toolbar gives the title bar its height, so the window buttons line up with the card's header.
    toolbar = rowToolbar
    toolbarStyle = .unified
    isReleasedWhenClosed = false
    // The system's zoom in and shrink out, as a document opens and closes; AppKit honours Reduce Motion.
    animationBehavior = .documentWindow
    collectionBehavior.insert(.fullScreenPrimary)
    // The frame it was left at comes back now, so the content is fitted to it before it is first drawn and never
    // opens with the sidebar only to hide it.
    setFrameAutosaveName(Self.autosaveName)
    controller.fitWindow(to: frame.size)
    delegate = self
    let fieldReport = fieldFocus.report
    let feed = controller.readingLoop.feed
    WindowShell.host(in: self) { [weak self] in
      ViewerView(
        state: controller.drawnState(),
        send: { self?.handle($0) },
        input: { DesktopInput(controller: controller) },
        livePicture: { LayerPictureView(live: $0, feed: feed) }
      )
      .environment(\.focusedFieldReport, fieldReport)
    }
    followTitle()
    followAnnouncements()
    followDesktops()
  }

  /// What the person did in the window: the sidebar's foot row and the header's popup open the desktops' menu here,
  /// everything else goes to the controller.
  ///
  /// - Parameter event: The event.
  func handle(_ event: ViewerEvent) {
    switch event {
    case .showDesktops(let frame): openDesktops(over: frame)
    case .pickDesktop(let frame): openDesktops(below: frame)
    default: controller.send(event)
    }
  }

  /// Opens the desktops' menu over the sidebar's foot row, its leading edge on the row's.
  ///
  /// - Parameter frame: The row's frame in the window, top left first.
  private func openDesktops(over frame: CGRect) {
    guard let menu = desktopsMenu() else { return }
    // SwiftUI's frames run down from the top: the menu's foot sits just over the row.
    openMenu(menu, top: frame.minY - Self.menuGap - menu.size.height, leading: frame.minX)
  }

  /// Opens the desktops' menu under the header's popup, its trailing edge on the popup's, so it stays in the window.
  ///
  /// - Parameter frame: The popup's frame in the window, top left first.
  private func openDesktops(below frame: CGRect) {
    guard let menu = desktopsMenu() else { return }
    openMenu(menu, top: frame.maxY + Self.menuGap, leading: frame.maxX - menu.size.width)
  }

  /// The desktops, each with its dot and state, the one shown checked, then Desktop Settings…, which opens Settings on
  /// the desktops; a desktop picked is shown from then on. Nil while one desktop is set up.
  ///
  /// - Returns: The menu, or nil.
  private func desktopsMenu() -> NSMenu? {
    let helper = controller.state.sidebar.helper
    guard helper.picksDesktop else { return nil }
    return DesktopMenu.menu(
      helper.desktops,
      view: { [weak self] desktop in self?.controller.send(.view(desktop: desktop)) },
      openSettings: { [weak self] in self?.controller.send(.openSettings) }
    )
  }

  /// Pops `menu` up with its top left at `top` and `leading`, in SwiftUI's window coordinates, which run down from the
  /// top; a view that is not flipped runs up from the bottom.
  ///
  /// - Parameters:
  ///   - menu: The menu.
  ///   - top: Its top edge.
  ///   - leading: Its leading edge.
  private func openMenu(_ menu: NSMenu, top: CGFloat, leading: CGFloat) {
    guard let content = contentView else { return }
    let point = NSPoint(x: leading, y: content.isFlipped ? top : content.bounds.height - top)
    menu.popUp(positioning: nil, at: point, in: content)
  }

  /// Follows each move of the desktop shown, from this window, the panel or anywhere else
  /// (``ViewerController/followDesktops()``).
  private func followDesktops() {
    StateTracking.follow { [weak self] in
      self.map { $0.controller.actions.desktops.moves }
    } apply: { [weak self] _ in
      self?.controller.followDesktops()
    }
    // The main menu's Helper menu reads Desktop while a VM is shown.
    StateTracking.follow { [weak self] in
      self.map { DesktopNoun.shown($0.controller.actions.desktops.list) }
    } apply: { noun in
      MainMenu.name(noun, in: NSApp.mainMenu)
    }
  }

  /// Titles the window with the helper's name once it is known, so the Window menu tells it from the setup window.
  private func followTitle() {
    StateTracking.follow { [weak self] in
      self.map { window in
        let reading = window.controller.reading
        return reading.hasStatus
          ? ViewerWords.windowTitle(helper: ViewerPresenter.account(reading.status)) : ViewerWords.windowTitle
      }
    } apply: { [weak self] title in
      if self?.title != title { self?.title = title }
    }
  }

  /// Hands VoiceOver each state that asks something of the person, once it holds
  /// (``ViewerController/announceSoon(_:)``).
  private func followAnnouncements() {
    StateTracking.follow { [weak self] () -> String?? in
      guard let self else { return nil }
      return .some(controller.askingStatus)
    } apply: { [weak self] (text: String?) in
      self?.controller.announceSoon(text)
    }
  }

  /// Brings the window forward, where it was left, and reads while it is on screen. The app shows its Dock
  /// icon first (``DockIcon``). Opening, its content is fitted to its frame, then lays out and draws before it shows, so the zoom carries
  /// the last picture the panel read rather than Connecting. Ordered front is not on screen: while the screen
  /// is locked or asleep the window is occluded, and reading starts with the occlusion change once it shows.
  func present() {
    if !isPresented && !setFrameUsingName(Self.autosaveName) { center() }
    controller.fitWindow(to: frame.size)
    if !isVisible {
      contentView?.layoutSubtreeIfNeeded()
      displayIfNeeded()
    }
    isPresented = true
    fieldFocus.watch(self)
    if isMiniaturized { deminiaturize(nil) }
    makeKeyAndOrderFront(nil)
    NSApp.activate()
    if isKeyWindow { controller.control.gainedFocus() } else { controller.control.lostFocus() }
    followScreen()
  }

  /// Dispatches the window's own keys first; all other events reach the native responder.
  ///
  /// - Parameter event: The window event being dispatched.
  override func sendEvent(_ event: NSEvent) {
    if event.type == .keyDown, windowKey(event) == nil { return }
    super.sendEvent(event)
  }

  /// A key the window answers itself, over the sidebar shown over the card, or over the picture sheet or the replay:
  /// its event goes to the controller, and the key goes no further.
  ///
  /// - Parameter event: The key.
  /// - Returns: The key, to pass on, or nil once handled.
  private func windowKey(_ event: NSEvent) -> NSEvent? {
    guard event.window === self, !(firstResponder is NSText) else { return event }
    let snapshot = controller.snapshot
    guard ViewerPresenter.alert(snapshot) == nil else { return event }
    let held = event.modifierFlags.intersection([.command, .control, .option])
    if snapshot.session.overlayShown {
      if let dismiss = WindowKeys.overlayEvent(
        keyCode: event.keyCode,
        hasModifiers: !held.isEmpty,
        holdingControl: snapshot.holdingControl
      ) {
        controller.send(dismiss)
        return nil
      }
      return event
    }
    if snapshot.session.place == .activity {
      let shown = ViewerPresenter.shownOverlays(snapshot)
      let key = ActionKeys.event(
        keyCode: event.keyCode,
        hasModifiers: !held.isEmpty,
        sheet: shown.sheet,
        replaying: shown.replay
      )
      guard let key else { return event }
      controller.send(key)
      return nil
    }
    return event
  }

  /// Reads only while the window is on screen: off screen (minimised, covered, on another Space, or behind a locked
  /// or sleeping screen) it stops reading and gives control back; on screen again, it reads again.
  func followScreen() {
    controller.setVisible(WindowVisibility.shows(isVisible: isVisible, occlusionState: occlusionState))
  }

  /// Full screen hides the window buttons the sidebar keeps clear of. The empty toolbar comes off first: kept, it
  /// becomes the full-screen toolbar that slides away with the menu bar, so the content lays out alone from the top.
  ///
  /// - Parameter notification: The window's notification.
  func windowWillEnterFullScreen(_ notification: Notification) {
    toolbar = nil
    controller.setFullScreen(true)
  }

  /// Out of full screen, the window buttons and the toolbar that lines them up with the card's header are back.
  ///
  /// - Parameter notification: The window's notification.
  func windowDidExitFullScreen(_ notification: Notification) {
    toolbar = rowToolbar
    controller.setFullScreen(false)
  }

  /// Full screen did not happen after all: the toolbar goes back, as on leaving it.
  ///
  /// - Parameter window: The window.
  func windowDidFailToEnterFullScreen(_ window: NSWindow) {
    toolbar = rowToolbar
    controller.setFullScreen(false)
  }

  /// Closes the window.
  func dismiss() { close() }

  /// The window's size the first time: ``firstSize``, or on a small display at most ``firstShare`` of its room.
  ///
  /// - Parameter screen: The display it opens on; none keeps ``firstSize``.
  /// - Returns: The size.
  static func openingSize(on screen: NSScreen?) -> NSSize {
    guard let room = screen?.visibleFrame.size else { return firstSize }
    return NSSize(
      width: min(firstSize.width, (room.width * firstShare).rounded(.down)),
      height: min(firstSize.height, (room.height * firstShare).rounded(.down))
    )
  }

  /// The window changed size: the content fits it, changing only as the window crosses a threshold.
  ///
  /// - Parameter notification: The window's notification.
  func windowDidResize(_ notification: Notification) {
    controller.fitWindow(to: frame.size)
  }

  /// The person began resizing the window: what would move under the pointer holds still until they let go.
  ///
  /// - Parameter notification: The window's notification.
  func windowWillStartLiveResize(_ notification: Notification) {
    controller.setLiveResizing(true)
  }

  /// The person let go of the window's edge: the thumbnails read again.
  ///
  /// - Parameter notification: The window's notification.
  func windowDidEndLiveResize(_ notification: Notification) {
    controller.setLiveResizing(false)
  }

  /// The window went on or off screen: reading follows (``followScreen()``).
  ///
  /// - Parameter notification: The window's notification.
  func windowDidChangeOcclusionState(_ notification: Notification) { followScreen() }

  /// The window takes the keyboard.
  ///
  /// - Parameter notification: The window's notification.
  func windowDidBecomeKey(_ notification: Notification) {
    controller.control.gainedFocus()
  }

  /// The window lost the keyboard: control goes back.
  ///
  /// - Parameter notification: The window's notification.
  func windowDidResignKey(_ notification: Notification) {
    controller.control.lostFocus()
  }

  /// The window is closing: control goes back and reading stops; the app settles its Dock icon once `closed` runs.
  ///
  /// - Parameter notification: The window's notification.
  func windowWillClose(_ notification: Notification) {
    isPresented = false
    fieldFocus.stop()
    controller.close()
    // Unstructured, so `closed` runs once AppKit has finished closing the window, not during its notification.
    Task { closed(self) }
  }
}
