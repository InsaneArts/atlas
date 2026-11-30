import AtlasCommands
import AtlasOnboarding
import AtlasUI
import Foundation

/// Everything the setup window shows, as one plain value: the controller holds it, and ``OnboardingPresenter`` reads
/// it.
struct OnboardingSnapshot {
  /// What `atlas onboarding status` reported last.
  var facts = OnboardingFacts()
  /// What the person has chosen in the window.
  var choices = OnboardingChoices()
  /// Whether the facts have been read once.
  var loaded = false
  /// Whether this graphical session is currently on this Mac's console.
  var isOnConsole = false
  /// The command running now, in words.
  var working: String?
  /// What went wrong last, in one line.
  var problem: String?
  /// The account ``problem`` is about, by its short name, when setting up an existing account failed: the choice shows
  /// the problem in that account's row.
  var problemAbout: String?
  /// The account picked as the helper: a new one or one already on this Mac, nil for none yet.
  var picked: OnboardingAccountPick?
  /// The kind of desktop picked in the choice of where agents work: Second Login as it opens.
  var pickedDesktop = DesktopChoice.Kind.secondLogin
  /// Whether this window runs the VM's add now.
  var addingHere = false
  /// Why the VM's add this window ran last failed; nil when it did not, or none ran.
  var addFailure: String?
  /// Whether the last list of desktops read showed the VM being added as this account's only VM; false until one
  /// has, and once the window follows no add. Only then is the add followed closely.
  var addAlone = false
  /// The new helper account's form.
  var form = OnboardingAccountForm()
  /// Where the end-to-end check stands.
  var finish = FinishCheck.idle
  /// Whether the passed check has shown for ``OnboardingController/continueFollows``, so its Continue lights up and
  /// takes presses.
  var passSettled = false
  /// The agents, as reported and switched.
  var agents: [AgentChoice] = []
  /// Whether `atlas agents status` has said which agents are installed.
  var agentsLoaded = false
  /// Hosts whose connection changes require a restart before the next session.
  var agentsNeedingRestart: Set<AgentID> = []
  /// Whether a host restart instruction must stay on the agents step.
  var agentsNeedRestart: Bool { !agentsNeedingRestart.isEmpty }
  /// Whether an agents install runs now, from this window or Settings, so Continue waits for it.
  var agentsInstalling = false
  /// Whether `atlas agents status` failed last: the agents stay listed, unchecked, and the step can be skipped.
  var agentsFailed = false
  /// Whether Atlas opens at login once setup is done.
  var opensAtLogin = true
  /// Whether Done makes the home folder private from the helper.
  var keepsHomePrivate = true
  /// Whether Done tried to make the home folder private and couldn't: the next Done finishes without it, and leaves
  /// it unoffered, so Atlas offers it again.
  var homePrivacyFailed = false
  /// Whether the helper chosen in this window was readied for its first login, so Atlas opens there by itself; false
  /// when this macOS could not ready it, and the person opens Atlas there.
  var helperReadied = true
  /// The permission allowed now in System Settings, with the panel beside it.
  var guiding: Permission?
  /// The permissions this window has seen on, so one that is off again reads as turned off, never as waiting its turn.
  var allowedBefore: Set<Permission> = []
  /// The icons of the agents whose apps are on this Mac, by agent id, as Settings shows them.
  var agentIcons: [String: IconImage] = [:]
  /// In the helper: the picture of the account that asked, as macOS shows it at login; nil where it has none.
  var askerPicture: IconImage?
  /// This Mac's macOS, which names the permissions' pages.
  var macOS = ProcessInfo.processInfo.operatingSystemVersion
  /// Whether the helper's first login has run for minutes since Lock and Switch with Atlas there silent, so the
  /// switch screen says it is slow.
  var slowFirstLogin = false

  /// The screen the facts and choices lead to.
  var step: OnboardingStep { OnboardingStep(facts: facts, choices: choices) }

  /// The kind of desktop the choice shows picked: never one it cannot pick; nil when it can pick none.
  var shownDesktop: DesktopChoice.Kind? {
    DesktopChoice.shown(pickedDesktop, facts: facts, adding: choices.adding)
  }

  /// The VM the window follows: the one Settings' Add a Desktop… adds, or the one a first setup makes.
  var vm: VMFacts? { facts.followedVM(choices) }

  /// The VM the check is of: the one followed, else the one this window's add made.
  var checkedVM: String? { vm?.name ?? choices.added }

  /// Whether the person's side goes the VM's path: a VM being added or set up, made by this window's add, chosen with
  /// Continue, or picked on the choice.
  var onVM: Bool {
    checkedVM != nil || choices.desktop == .vm || (step == .chooseDesktop && shownDesktop == .vm)
  }

  /// How the VM's add stands, from this window's own run and the facts.
  var vmAdd: VMAdd { VMAdd.of(vm, runningHere: addingHere, failedHere: addFailure) }

  /// Whether the facts alone say the VM's add runs: its record names a process that makes it. An add names its
  /// process only once the person allowed it, so an add this window asked for has left the approval window by then.
  var addRunsByFacts: Bool { VMAdd.of(vm, runningHere: false, failedHere: nil) == .running }

  /// Whether the add this window asked for still waits for the person's answer in the approval window: it runs here,
  /// and the facts do not say its process makes the VM yet. So on a first add, and on Go On or Try Again from any of
  /// the VM's screens.
  var awaitsAnswer: Bool { addingHere && !addRunsByFacts }

  /// How closely follow readings keep up with the VM's add (``AtlasOnboarding/VMAdd/work(of:answered:alone:)``):
  /// closely only while it moves by itself and its VM is the only one, more slowly while it waits for the person or
  /// another VM is listed beside it, and not at all once none goes on.
  var addWork: ReadingPace.Work? { vmAdd.work(of: vm, answered: !awaitsAnswer, alone: addAlone) }

  /// Whether the VM's own window in Atlas VM is where the person goes on, or may be: this window then stays behind it.
  var vmWindowMayBeOpen: Bool { vm?.windowMayBeOpen ?? false }

  /// The account picked, while the choice shows it: never an account it does not list, nor a new one it does not
  /// offer.
  var shownPick: OnboardingAccountPick? {
    switch picked {
    case .newAccount: facts.offers("") ? .newAccount : nil
    case .existing(let name): facts.offers(name) ? .existing(name) : nil
    case nil: nil
    }
  }
}
