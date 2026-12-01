import AtlasCommands
import AtlasService
import AtlasUI
import Foundation

/// What the main window's controller holds, as one plain value for ``ViewerPresenter``.
struct ViewerSnapshot {
  /// What the last reading showed.
  var reading = ViewerReading()
  /// What the window is doing.
  var session = ViewerSession()
  /// The lease this window holds while in control.
  var lease: String?
  /// Whether this window's acquisition is under way, its one retry included.
  var acquiring = false
  /// Text the input method is composing, not yet sent.
  var composing = ""
  /// How often a picture is read while watching.
  var rate = ViewerPictureRate.live
  /// The time the window last read the clock, in seconds of uptime.
  var now: TimeInterval = 0
  /// The helper's commands running now, from any window.
  var running: Set<HelperActions.Command> = []
  /// Whether this process's graphical session is on this Mac's console.
  var isOnConsole = false
  /// Stop and Resume requests unanswered from any window, so Resume waits.
  var agentRequests = 0
  /// The helper's sound, as every window shows it.
  var sound = HelperSoundButton()
  /// Whether control work is under way anywhere in the app: an acquisition awaiting its reply, or a release.
  var controlBusy = false
  /// The agents connected to Atlas, as last read for the helper's facts; nil when unknown.
  var agents: [AgentID]?
  /// When the helper's account logged in; nil when unknown.
  var loggedInAt: Date?
  /// The time zone the helper's and sessions' facts tell their times in.
  var timeZone = TimeZone.current
  /// The locale the facts tell their times in, and the lists their times and days.
  var locale = Locale.current
  /// What the Activity pane holds.
  var panes = ViewerPanes()
  /// The date and time now, which the panes tell Now, today and the last hour by.
  var date = Date()
  /// The calendar the panes tell days and hours by; its time zone is ``timeZone``'s.
  var calendar = Calendar(identifier: .gregorian)
  /// The questions Atlas asks the person and what they allowed, as `asks.json` last said; nil before it was read.
  var asks: AskList?
  /// The desktops the service serves and the one shown, as last read; nil before it was read.
  var desktops: DesktopList?
  /// The title of the desktop a pick is moving to, until the service answers; nil while none runs.
  var switchingTo: String?

  /// Whether this window holds control.
  var holdingControl: Bool { lease != nil }

  /// How the window names the desktop it shows.
  var noun: DesktopNoun { DesktopNoun.shown(desktops) }

  /// ``calendar`` in ``timeZone``.
  var zonedCalendar: Calendar {
    var zoned = calendar
    zoned.timeZone = timeZone
    return zoned
  }
}
