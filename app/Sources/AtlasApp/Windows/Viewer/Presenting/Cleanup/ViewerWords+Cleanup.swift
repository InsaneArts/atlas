import AtlasService

/// Cleaning up a session's work: the button, the alert that asks first with a line for each thing it does, what each
/// step did once it ran, and the notice after. Every word comes from a step's kind, app names, state and reason, never
/// from a path.
extension ViewerWords {
  /// The alert's title.
  static let cleanupTitle = "Clean up this session's work?"
  /// The item in a session's menu and the Session menu.
  static let cleanUpSession = "Clean Up This Session's Work…"
  /// The alert's red button.
  static let cleanupButton = "Clean Up"
  /// What the alert says while its cleanup runs.
  static let cleaningUp = "Cleaning Up…"
  /// A session's line while its work is cleaned up.
  static let cleaningUpLine = "Cleaning up…"
  /// The alert's warning while the session acted in the last few minutes, or its host still runs.
  static let mayStillBeWorking = "This session may still be working."
  /// The alert's one line when every step is left from a cleanup that did not finish before.
  static let finishLastCleanup = "Finishes the last cleanup"
  /// The notice when the session left nothing to clean up after all.
  static let nothingToCleanUp = "Nothing left to clean up for this session."
  /// The notice once every step is done, or kept on purpose.
  static let cleanedUp = "Cleaned up this session's work."
  /// The notice when a step failed or did not run.
  static let cleanupUnfinished = "The cleanup didn't finish. The session's tooltip lists each step."
  /// The notice when Atlas does not know whether a step worked, which Recover settles before cleaning up again.
  static let cleanupUncertain =
    "Atlas doesn't know whether the last step finished. Recover the helper first, then clean up again."
  /// The notice when the person stopped agents between steps, which stopped the cleanup too.
  static let cleanupBlocked = "Agents are stopped, so the cleanup stopped. Resume, then clean up again."
  /// The notice when a collected copy is missing or changed, so the cleanup kept the files it came from.
  static let cleanupOutputsNotKept =
    "A file collected from the helper is no longer kept here, so the cleanup left what it came from. Collect it again, then clean up again."
  /// Preview of the check for jobs missing from the local task record.
  static let checksJobs = "Checks for background jobs"

  /// Receipt title for the background job check.
  static let checkJobs = "Check for background jobs"

  /// A helper that answered with a partial inventory also needs verification.
  static let incompleteJobs =
    "Atlas couldn't verify every background job. Check the helper's Atlas version and try again."

  /// The notice when the helper could not be reached to stop a background job, which held the rest back.
  static let cleanupJobsUnreached =
    "Atlas couldn't reach the helper to stop a background job. Recover the helper, then clean up again."
  /// The notice when the cleanup's reply never came: it may still run, and the button waits until it ended.
  static let cleanupUnanswered = "The cleanup is taking a while. The session's tooltip lists each step once it ends."

  /// The alert's sentence: a line for each thing it does, then the warning after a blank line.
  ///
  /// - Parameters:
  ///   - steps: What it does, a line each.
  ///   - warning: That the session may still be working; nil for none.
  /// - Returns: "Quits Probe\nRemoves 1 copy\n\nThis session may still be working."
  static func cleanupMessage(_ steps: [String], warning: String?) -> String {
    let lines = steps.joined(separator: "\n")
    guard let warning else { return lines }
    return lines.isEmpty ? warning : "\(lines)\n\n\(warning)"
  }

  /// The browser may still hold another task's windows.
  static let waitsForBrowser = "Leaves the browser running. Retry cleanup after it quits."

  /// The alert's line for quitting apps.
  ///
  /// - Parameter apps: The apps it quits, by name; none when the service names none.
  /// - Returns: "Quits Probe and Notes", or "Quits what runs from its copies".
  static func quits(_ apps: [String]) -> String {
    "Quits \(quitted(apps))"
  }

  /// The alert's line for undoing plans, each a change to the helper's environment.
  ///
  /// - Parameter count: How many it undoes.
  /// - Returns: "Undoes 1 environment change" or "Undoes 2 environment changes".
  static func undoesChanges(_ count: Int) -> String {
    count == 1 ? "Undoes 1 environment change" : "Undoes \(count) environment changes"
  }

  /// The alert's line for moving an installed app aside in the helper, which removes it after 7 days.
  ///
  /// - Parameter app: The app's name; nil when the service names none.
  /// - Returns: "Moves Probe aside in the helper; removed after 7 days".
  static func holdsInstall(_ app: String?) -> String {
    "Moves \(app ?? "an app") \(heldAside)"
  }

  /// The alert's line for an installed app the cleanup leaves, as it changed since it was installed.
  ///
  /// - Parameter app: The app's name; nil when the service names none.
  /// - Returns: "Keeps Probe, as it changed since it was installed".
  static func keepsInstall(_ app: String?) -> String {
    "Keeps \(app ?? "an app"), as it changed since it was installed"
  }

  /// The alert's line for removing the copies Atlas made of the person's files.
  ///
  /// - Parameter count: How many it removes.
  /// - Returns: "Removes 1 copy".
  static func removesCopies(_ count: Int) -> String {
    "Removes \(copies(count))"
  }

  /// The alert's line for closing the browser windows the session's `open` made.
  ///
  /// - Parameter count: How many it closes.
  /// - Returns: "Closes 1 browser window it opened".
  static func closesWindows(_ count: Int) -> String {
    "Closes \(count == 1 ? "1 browser window" : "\(count) browser windows") it opened"
  }

  /// A preview includes at least one window that has already closed.
  static let windowsAlreadyClosed = "Clears records of browser windows that already closed"

  /// The preview's explanation for leaving a browser window open, or for closing it only if it still is.
  ///
  /// - Parameters:
  ///   - number: The window's number, if known.
  ///   - reason: Why Atlas keeps it, or that it could not check it.
  /// - Returns: The line for the confirmation.
  static func windowPreview(_ number: Int?, reason: CleanupStep.Reason) -> String {
    let window = number.map { "window \($0)" } ?? "a browser window"
    if reason == .unchecked { return "Closes \(window) if it is still open" }
    let why = stepReason(reason) ?? "Atlas cannot confirm ownership"
    return "Leaves \(window) open because \(why)"
  }

  /// What a window's step did, in the receipt.
  ///
  /// - Parameters:
  ///   - number: The window's number; nil when the service gives none.
  ///   - app: The app it belongs to; nil when the service names none.
  /// - Returns: "Close window 7 of Google Chrome", or "Close a window".
  static func closeWindow(_ number: Int?, of app: String?) -> String {
    let window = number.map { "window \($0)" } ?? "a window"
    return app.map { "Close \(window) of \($0)" } ?? "Close \(window)"
  }

  /// The alert's line for checking the files the session collected out of the helper.
  static let checksOutputs = "Checks the files it collected are still kept"

  /// The alert's line for stopping background jobs: the job by name when it stops one the service names, else how
  /// many it stops, so a job with no name still counts.
  ///
  /// - Parameter names: Each job's name, in order; nil for a job the service names none for.
  /// - Returns: "Stops the background job web", "Stops 1 background job" or "Stops 2 background jobs".
  static func stopsJobs(_ names: [String?]) -> String {
    if names.count == 1, let name = names[0] { return "Stops \(job(name))" }
    return names.count == 1 ? "Stops 1 background job" : "Stops \(names.count) background jobs"
  }

  /// The alert's line for steps this app does not know.
  ///
  /// - Parameter count: How many there are.
  /// - Returns: "Takes 1 more step".
  static func moreSteps(_ count: Int) -> String {
    count == 1 ? "Takes 1 more step" : "Takes \(count) more steps"
  }

  /// What a quit step did, in the receipt.
  ///
  /// - Parameter apps: The apps it quit, by name; none when the service names none.
  /// - Returns: "Quit Probe", or "Quit what runs from its copies".
  static func quit(_ apps: [String]) -> String {
    "Quit \(quitted(apps))"
  }

  /// What a plan's step did, in the receipt.
  static let undoChange = "Undo an environment change"

  /// What an install's step did, in the receipt.
  ///
  /// - Parameter app: The app's name; nil when the service names none.
  /// - Returns: "Remove Probe from Applications".
  static func removeInstall(_ app: String?) -> String {
    "Remove \(app ?? "an app") from Applications"
  }

  /// What a copy's step did, in the receipt.
  ///
  /// - Parameter app: The copied app's name; nil when the service names none.
  /// - Returns: "Remove the copy of Probe", or "Remove a copy".
  static func removeCopy(_ app: String?) -> String {
    app.map { "Remove the copy of \($0)" } ?? "Remove a copy"
  }

  /// What a check of the collected files did, in the receipt.
  static let checkOutputs = "Check the collected files"

  /// What a job's step did, in the receipt.
  ///
  /// - Parameter name: The job's name; nil when the service names none.
  /// - Returns: "Stop the background job web", or "Stop a background job".
  static func stopJob(_ name: String?) -> String {
    "Stop \(job(name))"
  }

  /// The receipt's name for process observations saved with a job.
  static let processHistory = "Process history"
  /// A recorded process whose name the service does not give.
  static let unnamedProcess = "a process"

  /// Each observation the helper saved, including repeats when a process changed groups.
  ///
  /// - Parameter names: The recorded command names, in order.
  /// - Returns: "sleep and node · current status unknown".
  static func recordedProcesses(_ names: [String]) -> String {
    "\(listed(names)) · current status unknown"
  }

  /// The receipt's name for the files whose collected copies are missing or changed.
  static let notKept = "Not kept here"

  /// The files whose collected copies are missing or changed, which the helper keeps.
  ///
  /// - Parameter count: How many.
  /// - Returns: "1 collected file; the helper keeps it", or "2 collected files; the helper keeps them".
  static func notKeptFiles(_ count: Int) -> String {
    count == 1 ? "1 collected file; the helper keeps it" : "\(count) collected files; the helper keeps them"
  }

  /// What a step this app does not know did, in the receipt.
  static let otherStep = "Another step"

  /// A step that worked.
  static let stepDone = "Done"
  /// An installed app's step that moved it aside in the helper, which removes it after 7 days.
  static let stepHeld = "Moved \(heldAside)"
  /// A step whose app or copy was gone before it ran.
  static let stepAlreadyGone = "Done: it was already gone"
  /// A step that did not run.
  static let stepNotRun = "Didn't run"
  /// A step that may or may not have worked.
  static let stepUnknown = "Not known whether it worked"

  /// A step left as it is on purpose.
  ///
  /// - Parameter reason: Why; nil for none.
  /// - Returns: "Kept: changed since it was installed", or "Kept".
  static func stepKept(_ reason: CleanupStep.Reason?) -> String {
    guard let said = stepReason(reason) else { return "Kept" }
    return "Kept: \(said)"
  }

  /// A step that did not work.
  ///
  /// - Parameters:
  ///   - reason: Why; nil for none.
  ///   - retry: Whether cleaning up again may get it done.
  /// - Returns: "Couldn't: still in use. Try again.", "Couldn't: still in use" or "Couldn't".
  static func stepFailed(_ reason: CleanupStep.Reason?, retry: Bool) -> String {
    var said = "Couldn't"
    if let why = stepReason(reason) {
      said = "Couldn't: \(why)"
    }
    return retry ? "\(said). Try again." : said
  }

  /// A step that did not run, and why.
  ///
  /// - Parameter reason: Why; nil for none.
  /// - Returns: "Didn't run: agents are stopped", or "Didn't run".
  static func stepBlocked(_ reason: CleanupStep.Reason?) -> String {
    guard let why = stepReason(reason) else { return stepNotRun }
    return "\(stepNotRun): \(why)"
  }

  /// Why a step was kept, failed or did not run, in words; nil for none, for a reason this app does not know, which is
  /// never shown as it is, and for an unknown outcome, which the step's own value already says.
  ///
  /// - Parameter reason: Why, such as ``CleanupStep/Reason/changed``.
  /// - Returns: "changed since it was installed", or nil.
  static func stepReason(_ reason: CleanupStep.Reason?) -> String? {
    switch reason {
    case .changed: "changed since it was installed"
    case .replaced: "something else is there now"
    case .anotherSession: "another session made it"
    case .labelUnreadable: "Atlas can't tell whose it is"
    case .keptTargets: "the helper changed some of its files since"
    case .timeout: "it didn't quit in time"
    case .stillOpen: "the window is still open"
    case .notShown: "the window is minimized, hidden or on another Space"
    case .sharedWindow: "someone else may be using the window"
    case .inUse: "still in use"
    case .browserInUse: "a browser may have windows in use"
    case .io: "the file system refused"
    case .helper: "the helper couldn't do it"
    case .needsStep: "a step before it isn't done"
    case .stopped: "agents are stopped"
    case .otherVolume: "it could not be moved aside without copying"
    case .unreadable: "Atlas couldn't read its record of it"
    case .outputNotKept: "a collected copy is missing or changed"
    case .stillStopping: "the job is still stopping"
    case .identity: "the job is no longer the process Atlas started"
    case .otherAccount: "part of the job runs as another account"
    case .daemon: "Atlas couldn't reach the helper"
    case .leaderGone: "the job's first process is gone"
    case .uncertain, .unchecked, .unknown, nil: nil
    }
  }

  /// Where an installed app goes, as the alert and the receipt both say it.
  private static let heldAside = "aside in the helper; removed after 7 days"

  /// What a quit step quits, as the alert and the receipt both name it.
  ///
  /// - Parameter apps: The apps, by name; none when the service names none.
  /// - Returns: "Probe and Notes", or "what runs from its copies".
  private static func quitted(_ apps: [String]) -> String {
    apps.isEmpty ? "what runs from its copies" : listed(apps)
  }

  /// A background job, by its name when the service gives one, as the alert and the receipt both name it.
  ///
  /// - Parameter name: The job's name; nil when the service names none.
  /// - Returns: "the background job web", or "a background job".
  private static func job(_ name: String?) -> String {
    name.map { "the background job \($0)" } ?? "a background job"
  }

  /// A count of copies.
  ///
  /// - Parameter count: How many.
  /// - Returns: "1 copy" or "2 copies".
  private static func copies(_ count: Int) -> String {
    count == 1 ? "1 copy" : "\(count) copies"
  }
}
