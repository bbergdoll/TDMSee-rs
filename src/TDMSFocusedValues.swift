import SwiftUI

private struct TDMSShowFileImporterKey: FocusedValueKey {
    typealias Value = Binding<Bool>
}

extension FocusedValues {
    var tdmsShowFileImporter: Binding<Bool>? {
        get { self[TDMSShowFileImporterKey.self] }
        set { self[TDMSShowFileImporterKey.self] = newValue }
    }
}
