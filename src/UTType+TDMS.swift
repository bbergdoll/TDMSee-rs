import UniformTypeIdentifiers

extension UTType {
    /// The type identifier for TDMS files.
    /// Resolves the type by filename extension "tdms" and MIME type "application/x-tdms".
    /// Falls back to `.data` if the type cannot be resolved.
    static let tdms: UTType = {
        if let type = UTType.types(tag: "tdms", tagClass: .filenameExtension, conformingTo: nil).first {
            return type
        }
        if let type = UTType.types(tag: "application/x-tdms", tagClass: .mimeType, conformingTo: nil).first {
            return type
        }
        return .data
    }()
}
