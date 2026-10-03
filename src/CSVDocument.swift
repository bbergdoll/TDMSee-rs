import Foundation
import UniformTypeIdentifiers
import SwiftUI

struct CSVDocument: FileDocument {
    static var readableContentTypes: [UTType] { [.commaSeparatedText] }

    let text: String

    /// Creates a document from existing CSV text.
    init(text: String) {
        self.text = text
    }

    /// Builds CSV text from the selected TDMS channels and their loaded data.
    init(file: TDMSFile, channels: [TDMSChannel], data: [TDMSChannelData]) {
        self.text = CSVExporter.export(file: file, channels: channels, data: data)
    }

    /// Loads CSV text from a FileDocument read configuration.
    init(configuration: ReadConfiguration) throws {
        guard let data = configuration.file.regularFileContents,
              let text = String(data: data, encoding: .utf8) else {
            self.text = ""
            return
        }
        self.text = text
    }

    /// Returns a file wrapper containing UTF-8 CSV bytes for export.
    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        let data = text.data(using: .utf8) ?? Data()
        return .init(regularFileWithContents: data)
    }
}

enum CSVExporter {
    /// Serializes selected channels into a rectangular CSV table.
    static func export(file: TDMSFile, channels: [TDMSChannel], data: [TDMSChannelData]) -> String {
        let dataMap = Dictionary(uniqueKeysWithValues: zip(data.map { $0.channelID }, data))

        let header = (["Index"] + channels.map { channel in
            if let unit = channel.unit {
                return "\(channel.name) [\(unit)]"
            }
            return channel.name
        }).joined(separator: ",")

        let rowCount = data.map { max($0.values.count, $0.stringValues?.count ?? 0) }.max() ?? 0
        var lines: [String] = [header]
        lines.reserveCapacity(rowCount + 1)

        for index in 0..<rowCount {
            var row: [String] = [String(index)]
            for channel in channels {
                if let series = dataMap[channel.id] {
                    if let strings = series.stringValues, index < strings.count {
                        row.append(strings[index])
                    } else if index < series.values.count {
                        row.append(String(series.values[index]))
                    } else {
                        row.append("")
                    }
                } else {
                    row.append("")
                }
            }
            lines.append(row.joined(separator: ","))
        }

        return lines.joined(separator: "\n")
    }
}
