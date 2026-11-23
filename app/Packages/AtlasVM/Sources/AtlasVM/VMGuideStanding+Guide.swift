import AtlasUI
import AtlasVMKit

extension VMGuideStanding {
  /// The guide's drawing of where a permission stands, `standing`.
  init(_ standing: GuideStanding) {
    switch standing {
    case .allowed: self = .allowed
    case .current: self = .current
    case .next: self = .next
    case .later: self = .later
    }
  }
}
