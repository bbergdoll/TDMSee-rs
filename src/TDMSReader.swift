import Foundation

protocol TDMSReader {
    /// Reads file/group/channel metadata without requiring all channel values in memory.
    func readMetadata(url: URL, progress: @escaping (Double) -> Void) async throws -> TDMSFile
    /// Reads a specific channel payload for an already-indexed TDMS file.
    func readChannelData(
        file: TDMSFile,
        channelID: UUID,
        startIndex: Int,
        pointCount: Int,
        progress: @escaping (Double) -> Void
    ) async throws -> TDMSChannelData
    /// Finishes an index that `readMetadata` only built for the head of the file and
    /// returns the refreshed model (exact sample counts, plus anything the tail
    /// declared). Returns nil when there was nothing left to index.
    func finishIndexing(progress: @escaping (Double) -> Void) async throws -> TDMSFile?
}

enum TDMSReaderFactory {
    /// The app reads TDMS with `SwiftTDMSReader` (see TDMSSwiftReader.swift).
    /// Build with `TDMS_USE_MOCK_READER` to run the UI against synthetic data instead.
    static func make() -> TDMSReader {
#if TDMS_USE_MOCK_READER
        return MockTDMSReader()
#else
        return SwiftTDMSReader()
#endif
    }
}

final class MockTDMSReader: TDMSReader {
    /// The mock indexes everything up front, so there is never anything to finish.
    func finishIndexing(progress: @escaping (Double) -> Void) async throws -> TDMSFile? { nil }

    private let workQueue: OperationQueue = {
        let queue = OperationQueue()
        queue.name = "com.tdmsee.mock.reader"
        queue.qualityOfService = .userInitiated
        queue.maxConcurrentOperationCount = 1
        return queue
    }()

    /// Returns deterministic mock metadata for UI development without a real file.
    func readMetadata(url: URL, progress: @escaping (Double) -> Void) async throws -> TDMSFile {
        try await runOnWorkQueue {
            progress(0.1)
            Thread.sleep(forTimeInterval: 0.15)
            progress(0.5)
            Thread.sleep(forTimeInterval: 0.15)
            progress(1.0)

            let groupA = TDMSGroup(
                id: UUID(),
                name: "Sensors",
                properties: [TDMSProperty(id: UUID(), name: "Location", value: "Lab A")],
                channels: []
            )

            let groupB = TDMSGroup(
                id: UUID(),
                name: "Control",
                properties: [],
                channels: []
            )

            let channels = [
                TDMSChannel(
                    id: UUID(),
                    name: "Temp",
                    dataType: .float64,
                    unit: "C",
                    description: "Thermocouple",
                    properties: [],
                    sampleRate: 1000,
                    dataCount: 10_000,
                    color: TDMSColorPalette.colors[0]
                ),
                TDMSChannel(
                    id: UUID(),
                    name: "Pressure",
                    dataType: .float64,
                    unit: "kPa",
                    description: "Pressure sensor",
                    properties: [],
                    sampleRate: 1000,
                    dataCount: 10_000,
                    color: TDMSColorPalette.colors[1]
                ),
                TDMSChannel(
                    id: UUID(),
                    name: "Valve",
                    dataType: .float64,
                    unit: "%",
                    description: "Valve position",
                    properties: [],
                    sampleRate: 1000,
                    dataCount: 10_000,
                    color: TDMSColorPalette.colors[2]
                )
            ]

            let groups = [
                TDMSGroup(id: groupA.id, name: groupA.name, properties: groupA.properties, channels: [channels[0], channels[1]]),
                TDMSGroup(id: groupB.id, name: groupB.name, properties: groupB.properties, channels: [channels[2]])
            ]

            let fileSize = (try? FileManager.default.attributesOfItem(atPath: url.path)[.size] as? NSNumber)?.int64Value ?? 0

            return TDMSFile(
                id: UUID(),
                url: url,
                displayName: url.lastPathComponent,
                sizeBytes: fileSize,
                properties: [TDMSProperty(id: UUID(), name: "Operator", value: "Mock")],
                groups: groups
            )
        }
    }

    /// Returns synthetic waveform data for UI development without a real file.
    func readChannelData(
        file: TDMSFile,
        channelID: UUID,
        startIndex: Int,
        pointCount: Int,
        progress: @escaping (Double) -> Void
    ) async throws -> TDMSChannelData {
        try await runOnWorkQueue {
            progress(0.2)
            Thread.sleep(forTimeInterval: 0.08)
            progress(0.5)
            Thread.sleep(forTimeInterval: 0.08)
            progress(1.0)

            let count = 10_000
            var values = [Double]()
            values.reserveCapacity(count)
            for i in 0..<count {
                values.append(sin(Double(i) * 0.01) * 10 + Double.random(in: -0.25...0.25))
            }

            var times = [Double]()
            times.reserveCapacity(count)
            for i in 0..<count {
                times.append(Double(i) / 1000.0)
            }

            let start = max(0, startIndex)
            let requestedCount = max(0, pointCount)
            let lower = min(start, count)
            let upper = min(count, lower + requestedCount)
            let slicedValues = Array(values[lower..<upper])
            let slicedTimes = Array(times[lower..<upper])
            return TDMSChannelData(channelID: channelID, values: slicedValues, stringValues: nil, times: slicedTimes)
        }
    }

    private func runOnWorkQueue<T>(_ operation: @escaping () throws -> T) async throws -> T {
        try await withCheckedThrowingContinuation { continuation in
            workQueue.addOperation {
                do {
                    continuation.resume(returning: try operation())
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }
    }
}
