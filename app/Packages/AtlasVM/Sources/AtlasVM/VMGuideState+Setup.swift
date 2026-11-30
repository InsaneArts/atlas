import AtlasUI
import AtlasVMKit

extension VMGuideState {
  /// The guide as Atlas last told it of the setup, `guide`, none before it told, with the administrator `admin` for
  /// macOS's prompt, its password only while the person shows it, and whether Fill In found a character it could
  /// not type, `cannotFill`.
  init(guide: SetupGuide?, admin: AdminHint?, cannotFill: Bool = false) {
    self.init(
      standings: guide?.standings.map(VMGuideStanding.init) ?? [],
      admin: admin.map { VMGuideAdmin(name: AdminHint.name, password: $0.shown, cannotFill: cannotFill) },
      asking: guide?.asking ?? false,
      checking: guide?.checking ?? false
    )
  }
}
