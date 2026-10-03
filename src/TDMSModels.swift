import Foundation
import SwiftUI

struct TDMSFile: Identifiable, Hashable, Sendable {
    let id: UUID
    let url: URL
    let displayName: String
    let sizeBytes: Int64
    let properties: [TDMSProperty]
    let groups: [TDMSGroup]

    var channelCount: Int {
        groups.reduce(0) { $0 + $1.channels.count }
    }
}

struct TDMSGroup: Identifiable, Hashable, Sendable {
    let id: UUID
    let name: String
    let properties: [TDMSProperty]
    let channels: [TDMSChannel]
}

struct TDMSChannel: Identifiable, Hashable, @unchecked Sendable {
    let id: UUID
    let name: String
    let dataType: TDMSDataType
    let unit: String?
    let description: String?
    let properties: [TDMSProperty]
    let sampleRate: Double?
    let dataCount: Int
    /// True while `dataCount` is extrapolated from the part of the file indexed so far;
    /// it becomes exact once background indexing finishes.
    var dataCountIsEstimated: Bool = false
    let color: Color
}

struct TDMSProperty: Identifiable, Hashable, Sendable {
    let id: UUID
    let name: String
    let value: String
}

enum TDMSDataType: String, Hashable {
    case float64
    case float32
    case int64
    case int32
    case int16
    case int8
    case uint64
    case uint32
    case uint16
    case uint8
    case string
    case timestamp
    case boolean
    case unknown
}

struct TDMSChannelData: Hashable, Sendable {
    let channelID: UUID
    let values: [Double]
    let stringValues: [String]?
    let times: [Double]?
}

struct TDMSStatistics: Hashable, Sendable {
    let min: Double
    let max: Double
    let mean: Double
    let stdDev: Double
}

enum TDMSViewMode: String, CaseIterable, Sendable {
    case table
    case graph
}

enum TDMSChartZoomMode: String, CaseIterable, Sendable {
    case xAxisOnly
    case xAndY

    var menuTitle: String {
        switch self {
        case .xAxisOnly:
            return "X-Axis Only"
        case .xAndY:
            return "X and Y"
        }
    }
}

enum TDMSChartStyle: String, CaseIterable, Sendable {
    case line
    case points
    case lineAndPoints

    var label: String {
        switch self {
        case .line:          return "Line"
        case .points:        return "Points"
        case .lineAndPoints: return "Line + Points"
        }
    }

    var systemImage: String {
        switch self {
        case .line:          return "chart.xyaxis.line"
        case .points:        return "circle.grid.cross"
        case .lineAndPoints: return "point.topleft.down.to.point.bottomright.curvepath"
        }
    }
}

enum TDMSReaderError: LocalizedError, Hashable, Sendable {
    case unavailable
    case invalidFormat
    case unsupportedVersion
    case corruptedData
    case allocationFailure
    case ioFailure(String)
    case channelNotFound
    case unknown(String)

    var errorDescription: String? {
        switch self {
        case .unavailable:
            return "No TDMS file is open. Open a file before reading channel data."
        case .invalidFormat:
            return "Invalid TDMS file format."
        case .unsupportedVersion:
            return "Unsupported TDMS file version."
        case .corruptedData:
            return "The TDMS file appears to be corrupted."
        case .allocationFailure:
            return "Memory allocation failed while reading the file."
        case .ioFailure(let message):
            return "I/O error: \(message)"
        case .channelNotFound:
            return "The requested channel could not be found."
        case .unknown(let message):
            return message
        }
    }

    var recoverySuggestion: String? {
        switch self {
        case .unavailable:
            return "Open a .tdms file, then select a channel."
        case .invalidFormat:
            return "Make sure the selected file has a .tdms extension and was exported correctly."
        case .unsupportedVersion:
            return "Re-export the file from a current version of LabVIEW or the TDMS API."
        case .corruptedData:
            return "Try re-exporting the file or obtaining a fresh copy."
        case .allocationFailure:
            return "Close other apps to free memory, then try again."
        case .ioFailure:
            return "Check file permissions and try again."
        case .channelNotFound:
            return "Select a different channel or reload the file."
        case .unknown:
            return nil
        }
    }
}

struct TDMSColorPalette {
    static let colors: [Color] = [
        .red, .blue, .green, .orange, .pink, .teal, .indigo, .brown, .mint, .cyan
    ]
}
