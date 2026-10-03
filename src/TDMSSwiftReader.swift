//
//  TDMSSwiftReader.swift
//  TDMSee
//
//  A pure-Swift TDMS 2.0 reader.
//
//  Design
//  ------
//  Reading is split into two passes so that opening a file never touches raw data:
//
//  1. Index pass (`readMetadata`). Walks the lead-in of every segment and, where a
//     segment carries metadata, its object list. Raw data is skipped by seeking over
//     it with the lead-in's next-segment offset. What comes out is a *layout* per
//     distinct object list plus one small record per segment, from which any value's
//     byte address can be computed arithmetically. Opening a 29 MB file reads ~90 KB.
//
//  2. Window read (`readChannelData`). Resolves [start, start+count) into the chunks
//     that hold it and copies just those bytes out of the memory map. Contiguous
//     little-endian doubles — by far the common case — are a straight memcpy; float32
//     goes through vDSP; everything else is a tight typed loop.
//
//  Memory: the index stores one shared layout per distinct object list and ~32 bytes
//  per segment, not per (segment × channel). A log file with 100k appended segments
//  indexes in a couple of MB regardless of channel count.
//

import Foundation
#if canImport(Accelerate)
import Accelerate
#endif

// MARK: - Memory-mapped file

/// Read-only memory map held for the lifetime of an open file, so channel reads are
/// page-cache hits instead of syscalls and no copy of the file is ever made.
final class TDMSMappedFile {
    let base: UnsafeRawPointer
    let count: Int
    private let mappedAddress: UnsafeMutableRawPointer
    private let descriptor: Int32

    init(url: URL) throws {
        let descriptor = url.withUnsafeFileSystemRepresentation { path -> Int32 in
            guard let path else { return -1 }
            return open(path, O_RDONLY)
        }
        guard descriptor >= 0 else {
            throw TDMSReaderError.ioFailure("Unable to open file at \(url.path). Check file permissions and path.")
        }

        var info = stat()
        guard fstat(descriptor, &info) == 0 else {
            close(descriptor)
            throw TDMSReaderError.ioFailure("Unable to read file size for \(url.path).")
        }
        let size = Int(info.st_size)
        guard size > TDMSFormat.leadInSize else {
            close(descriptor)
            throw TDMSReaderError.invalidFormat
        }

        guard let address = mmap(nil, size, PROT_READ, MAP_FILE | MAP_PRIVATE, descriptor, 0),
              address != MAP_FAILED else {
            close(descriptor)
            throw TDMSReaderError.allocationFailure
        }
        self.descriptor = descriptor

        mappedAddress = address
        base = UnsafeRawPointer(address)
        count = size
        // The index pass walks segment lead-ins front to back. In an appended log those
        // sit ~16 KB apart — one page each on Apple silicon — so without read-ahead the
        // walk degenerates into millions of serialized single-page faults.
        adviseSequential()
    }

    /// Ask for read-ahead: the caller is about to walk the file front to back.
    func adviseSequential() {
        madvise(mappedAddress, count, MADV_SEQUENTIAL)
    }

    /// Ask for no read-ahead: the caller is about to jump between channel windows,
    /// where speculative pages only evict the ones we are about to want again.
    func adviseRandom() {
        madvise(mappedAddress, count, MADV_RANDOM)
    }

    /// Start pulling in the next stretch of the file. Sequential advice alone leaves the
    /// walk taking one fault at a time; F_RDADVISE queues an actual asynchronous read of
    /// the range into the buffer cache, so the I/O overlaps with parsing.
    func prefetch(from offset: Int, length: Int) {
        guard offset >= 0, offset < count else { return }
        let clamped = min(length, count - offset)
        guard clamped > 0 else { return }
        var advisory = radvisory(ra_offset: off_t(offset), ra_count: Int32(min(clamped, Int(Int32.max))))
        if fcntl(descriptor, F_RDADVISE, &advisory) == -1 {
            // Not supported for this file system: fall back to advising the mapping.
            madvise(mappedAddress.advanced(by: offset), clamped, MADV_WILLNEED)
        }
    }

    deinit {
        munmap(mappedAddress, count)
        close(descriptor)
    }
}

// MARK: - Format constants

enum TDMSFormat {
    static let tag: UInt32 = 0x6D53_4454      // "TDSm", little-endian
    static let leadInSize = 28
    static let unknownSegmentLength: UInt64 = 0xFFFF_FFFF_FFFF_FFFF

    // Table of Contents bit mask (always little-endian, whatever the segment's endianness).
    static let tocMetaData: UInt32       = 1 << 1
    static let tocNewObjectList: UInt32  = 1 << 2
    static let tocRawData: UInt32        = 1 << 3
    static let tocInterleavedData: UInt32 = 1 << 5
    static let tocBigEndian: UInt32      = 1 << 6
    static let tocDAQmxRawData: UInt32   = 1 << 7

    // Raw data index header values.
    static let noRawData: UInt32   = 0xFFFF_FFFF
    static let sameAsPrevious: UInt32 = 0x0000_0000
    static let daqmxFormatChanging: UInt32 = 0x6912_0000
    static let daqmxDigitalLine: UInt32    = 0x6913_0000
    static let daqmxLegacy: UInt32         = 0x0000_1269

    // Data type codes.
    static let tVoid: UInt32      = 0
    static let tInt8: UInt32      = 1
    static let tInt16: UInt32     = 2
    static let tInt32: UInt32     = 3
    static let tInt64: UInt32     = 4
    static let tUInt8: UInt32     = 5
    static let tUInt16: UInt32    = 6
    static let tUInt32: UInt32    = 7
    static let tUInt64: UInt32    = 8
    static let tFloat32: UInt32   = 9
    static let tFloat64: UInt32   = 10
    static let tExtended: UInt32  = 11
    static let tFloat32Unit: UInt32  = 0x19
    static let tFloat64Unit: UInt32  = 0x1A
    static let tExtendedUnit: UInt32 = 0x1B
    static let tString: UInt32    = 0x20
    static let tBoolean: UInt32   = 0x21
    static let tTimestamp: UInt32 = 0x44
    static let tComplex64: UInt32  = 0x0008_000C
    static let tComplex128: UInt32 = 0x0010_000D

    /// Size in bytes of one value, or 0 for variable-length (string) and unknown types.
    static func size(of type: UInt32) -> Int {
        switch type {
        case tInt8, tUInt8, tBoolean: return 1
        case tInt16, tUInt16: return 2
        case tInt32, tUInt32, tFloat32, tFloat32Unit: return 4
        case tInt64, tUInt64, tFloat64, tFloat64Unit, tComplex64: return 8
        case tExtended, tExtendedUnit, tTimestamp, tComplex128: return 16
        default: return 0
        }
    }

    /// Seconds between the TDMS epoch (1904-01-01 UTC) and the Unix epoch.
    static let epochOffset: Double = 2_082_844_800
}

// MARK: - Bounds-checked cursor over the map

/// Every metadata field is read through this, so a malformed or truncated file
/// raises `corruptedData` instead of walking off the end of the mapping.
struct TDMSCursor {
    let base: UnsafeRawPointer
    let limit: Int
    var offset: Int
    var bigEndian: Bool

    init(base: UnsafeRawPointer, limit: Int, offset: Int, bigEndian: Bool = false) {
        self.base = base
        self.limit = limit
        self.offset = offset
        self.bigEndian = bigEndian
    }

    private func check(_ bytes: Int) throws {
        guard bytes >= 0, offset >= 0, offset <= limit - bytes else {
            throw TDMSReaderError.corruptedData
        }
    }

    mutating func readUInt32() throws -> UInt32 {
        try check(4)
        let raw = TDMSLoad.uint32(base, offset)
        offset += 4
        return bigEndian ? raw.bigEndian : raw.littleEndian
    }

    mutating func readUInt64() throws -> UInt64 {
        try check(8)
        let raw = TDMSLoad.uint64(base, offset)
        offset += 8
        return bigEndian ? raw.bigEndian : raw.littleEndian
    }

    mutating func readInt64() throws -> Int64 {
        Int64(bitPattern: try readUInt64())
    }

    mutating func readDouble() throws -> Double {
        Double(bitPattern: try readUInt64())
    }

    mutating func readFloat() throws -> Float {
        Float(bitPattern: try readUInt32())
    }

    mutating func skip(_ bytes: Int) throws {
        try check(bytes)
        offset += bytes
    }

    /// TDMS strings are a UInt32 byte count followed by UTF-8 bytes.
    mutating func readString() throws -> String {
        let length = Int(try readUInt32())
        try check(length)
        let buffer = UnsafeRawBufferPointer(start: base + offset, count: length)
        offset += length
        return String(decoding: buffer, as: UTF8.self)
    }
}

/// Unaligned loads. TDMS packs fields back to back, so a double can start on any
/// byte; `memcpy` into a local is the portable way to read one.
enum TDMSLoad {
    @inline(__always) static func uint16(_ base: UnsafeRawPointer, _ offset: Int) -> UInt16 {
        var value: UInt16 = 0
        memcpy(&value, base + offset, 2)
        return value
    }
    @inline(__always) static func uint32(_ base: UnsafeRawPointer, _ offset: Int) -> UInt32 {
        var value: UInt32 = 0
        memcpy(&value, base + offset, 4)
        return value
    }
    @inline(__always) static func uint64(_ base: UnsafeRawPointer, _ offset: Int) -> UInt64 {
        var value: UInt64 = 0
        memcpy(&value, base + offset, 8)
        return value
    }
}

// MARK: - Index model

/// Where one channel's values sit inside a chunk of a given segment layout.
struct TDMSChannelSlot {
    var offsetInChunk: Int
    var stride: Int
    var valuesPerChunk: Int
    var dataType: UInt32
    var bigEndian: Bool
    var scaleSlope: Double = 1
    var scaleIntercept: Double = 0
    var isScaled: Bool = false
}

/// One distinct object list. Shared by every segment written with that list, which is
/// what keeps the index small for files with tens of thousands of appended segments.
final class TDMSSegmentLayout {
    let chunkSize: Int
    var slots: [Int: TDMSChannelSlot] = [:]

    init(chunkSize: Int) {
        self.chunkSize = chunkSize
    }
}

struct TDMSSegmentRecord {
    let rawStart: Int
    let chunkCount: Int
    let layoutIndex: Int
    /// Chunks in all preceding segment records; lets a value index be located by binary search.
    let chunksBefore: Int
}

/// A maximal run of consecutive segments that share a layout and contain this channel.
struct TDMSChannelRun {
    let layoutIndex: Int
    let firstSegment: Int
    var lastSegment: Int
    let valuesPerChunk: Int
    /// Channel-local value index at which this run starts.
    let valuesBefore: Int
    var totalValues: Int
}

final class TDMSIndexedChannel {
    let path: String
    let groupName: String
    let name: String
    /// This channel's key in every layout's `slots`.
    let slotKey: Int
    var dataType: UInt32 = TDMSFormat.tVoid
    var properties: [String: String] = [:]
    var runs: [TDMSChannelRun] = []
    var totalValues = 0

    init(path: String, groupName: String, name: String, slotKey: Int) {
        self.path = path
        self.groupName = groupName
        self.name = name
        self.slotKey = slotKey
    }
}

/// Everything `readChannelData` needs: the map, the layouts, the segment records and
/// the per-channel runs into them.
final class TDMSFileIndex {
    let file: TDMSMappedFile
    let url: URL
    var fileProperties: [String: String] = [:]
    var groupProperties: [String: [String: String]] = [:]
    var groupOrder: [String] = []
    var channels: [TDMSIndexedChannel] = []
    var channelIndexByPath: [String: Int] = [:]
    var layouts: [TDMSSegmentLayout] = []
    var layoutDescriptors: [TDMSIndexBuilder.LayoutDescriptor] = []
    var segments: [TDMSSegmentRecord] = []

    init(file: TDMSMappedFile, url: URL) {
        self.file = file
        self.url = url
    }
}

// MARK: - Index builder (pass 1)

final class TDMSIndexBuilder {
    /// Raw data index carried forward between segments ("same as previous" objects and
    /// segments with no metadata at all reuse it).
    private struct ObjectRawIndex {
        var dataType: UInt32
        var valueCount: Int
        /// Bytes this object contributes to one chunk (for strings, the whole block
        /// including its offset table).
        var chunkBytes: Int
        /// DAQmx only: byte offset within the raw buffer's stride, the buffer width,
        /// and which raw buffer the channel lives in.
        var daqmxOffset: Int = 0
        var daqmxStride: Int = 0
        var daqmxBuffer: Int = 0
        var isDAQmx: Bool = false
        var scaleSlope: Double = 1
        var scaleIntercept: Double = 0
        var isScaled: Bool = false
    }

    /// One object as declared by a metadata block.
    private struct DeclaredObject {
        let path: String
        /// Set when the block declares a raw data index for this object.
        let entry: ObjectRawIndex?
        /// The block said "same as the previous segment", so whether this object
        /// carries raw data depends on what was declared earlier.
        let sameAsPrevious: Bool
    }

    /// A metadata block that has already been parsed. Writers that append a segment
    /// per write re-declare the same one or two blocks forever — often alternating
    /// between them — so replaying a parsed block costs a memcmp and a few dictionary
    /// writes instead of a full parse with its string and property allocations.
    private struct ParsedMetadata {
        let offset: Int
        let length: Int
        let toc: UInt32
        let newObjectList: Bool
        let objects: [DeclaredObject]
    }

    // MARK: - Resumable walk
    //
    // Opening a file must not depend on reaching the end of it. A log written one
    // segment per acquisition can hold millions of segments, and walking them all means
    // reading the whole file — tens of seconds on a 25 GB log. So the walk is resumable:
    // `readMetadata` indexes a head slice, which is all the channel list and the first
    // screenful of samples need, and the rest is filled in on demand or in the
    // background.

    let index: TDMSFileIndex
    private let file: TDMSMappedFile
    private let base: UnsafeRawPointer
    private let fileSize: Int

    /// True once the walk has reached the end of the file (or the last usable segment).
    private(set) var isComplete = false
    /// Next file position to parse.
    private(set) var position = 0

    private var rawIndexByPath: [String: ObjectRawIndex] = [:]
    private var activeObjects: [String] = []          // objects carrying raw data, in chunk order
    private var layoutCache: [UInt64: [Int]] = [:]    // layout hash -> candidate layout indices
    private var chunksBefore = 0
    // Metadata blocks seen so far, and the layout each one produced.
    private var metadataBlocks: [ParsedMetadata] = []
    private var metadataByHash: [UInt64: [Int]] = [:]
    private var layoutByMetadata: [Int: (chunkSize: Int, layoutIndex: Int, interleaved: Bool, bigEndian: Bool)] = [:]
    // Layout valid for the object list currently in effect; survives segments that carry
    // no metadata at all.
    private var currentLayout: (chunkSize: Int, layoutIndex: Int, interleaved: Bool, bigEndian: Bool)?
    private var currentMetadataID: Int?
    // Sliding prefetch window: a segment-per-write log puts a lead-in on every page, so
    // walking far into one wants the reads running ahead of the parser.
    private let prefetchWindow = 64 << 20
    private var prefetchedTo = 0

    init(url: URL) throws {
        let file = try TDMSMappedFile(url: url)
        guard TDMSLoad.uint32(file.base, 0).littleEndian == TDMSFormat.tag else {
            throw TDMSReaderError.invalidFormat
        }
        self.file = file
        self.base = file.base
        self.fileSize = file.count
        self.index = TDMSFileIndex(file: file, url: url)
    }

    /// Walks at most `byteBudget` bytes further into the file (always at least one
    /// segment, so progress is guaranteed).
    func advance(byteBudget: Int, progress: (Double) -> Void = { _ in }) throws {
        guard !isComplete else { return }
        file.adviseSequential()
        let limit = position + max(byteBudget, 1)
        var lastReported = Double(position) / Double(fileSize)
        repeat {
            guard try step() else { break }
            let fraction = Double(position) / Double(fileSize)
            if fraction - lastReported >= 0.01 {
                lastReported = fraction
                progress(fraction)
            }
        } while !isComplete && position < limit
        file.adviseRandom()
    }

    /// Walks until the given channel holds at least `values` values, or the file ends.
    func advance(untilChannel channelIndex: Int, hasValues values: Int, progress: (Double) -> Void = { _ in }) throws {
        guard !isComplete, index.channels.indices.contains(channelIndex) else { return }
        file.adviseSequential()
        var lastReported = Double(position) / Double(fileSize)
        while !isComplete, index.channels[channelIndex].totalValues < values {
            guard try step() else { break }
            let fraction = Double(position) / Double(fileSize)
            if fraction - lastReported >= 0.01 {
                lastReported = fraction
                progress(fraction)
            }
        }
        file.adviseRandom()
    }

    /// Walks to the end of the file.
    func advanceToEnd(progress: (Double) -> Void = { _ in }) throws {
        try advance(byteBudget: Int.max - position - 1, progress: progress)
    }

    /// Total values for a channel: exact once the walk is complete, otherwise what has
    /// been indexed scaled up by the share of the file still unread.
    func totalValues(forChannel channelIndex: Int) -> (count: Int, isEstimate: Bool) {
        guard index.channels.indices.contains(channelIndex) else { return (0, false) }
        let indexed = index.channels[channelIndex].totalValues
        guard !isComplete, position > 0, position < fileSize else { return (indexed, false) }
        let scale = Double(fileSize) / Double(position)
        let estimate = Int((Double(indexed) * scale).rounded())
        return (max(estimate, indexed), true)
    }

    /// Parses one segment. Returns false when there is nothing left to read.
    @discardableResult
    private func step() throws -> Bool {
        guard !isComplete else { return false }
        guard position + TDMSFormat.leadInSize <= fileSize else {
            isComplete = true
            return false
        }

        if position + prefetchWindow / 2 > prefetchedTo, prefetchedTo < fileSize {
            file.prefetch(from: prefetchedTo, length: prefetchWindow)
            prefetchedTo += prefetchWindow
        }

        guard TDMSLoad.uint32(base, position).littleEndian == TDMSFormat.tag else {
            // Trailing garbage after the last complete segment: keep what we have.
            isComplete = true
            return false
        }

        // The ToC mask is always little-endian; everything after it follows its endian bit.
        let toc = TDMSLoad.uint32(base, position + 4).littleEndian
        let bigEndian = (toc & TDMSFormat.tocBigEndian) != 0
        var lead = TDMSCursor(base: base, limit: fileSize, offset: position + 8, bigEndian: bigEndian)
        _ = try lead.readUInt32()   // version: 4712/4713 in practice, not worth refusing on
        let nextSegmentOffset = try lead.readUInt64()
        let rawDataOffset = try lead.readUInt64()

        let leadInEnd = position + TDMSFormat.leadInSize
        // A segment whose length is unknown (LabVIEW crashed mid-write) or whose declared
        // length runs past EOF is incomplete: its last chunk may be short.
        var incomplete = nextSegmentOffset == TDMSFormat.unknownSegmentLength
        var segmentEnd = fileSize
        if !incomplete {
            let declaredEnd = leadInEnd.addingReportingOverflow(Int(clamping: nextSegmentOffset))
            if declaredEnd.overflow || declaredEnd.partialValue > fileSize {
                incomplete = true
            } else {
                segmentEnd = declaredEnd.partialValue
            }
        }
        let rawStart = leadInEnd + Int(clamping: rawDataOffset)
        guard rawStart >= leadInEnd, rawStart <= fileSize else {
            throw TDMSReaderError.corruptedData
        }

        if toc & TDMSFormat.tocMetaData != 0 {
            // The metadata block runs from the end of the lead-in to the raw data.
            let metadataLength = rawStart - leadInEnd
            let newObjectList = toc & TDMSFormat.tocNewObjectList != 0
            var metadataID: Int?

            if metadataLength > 0 {
                let hash = Self.fnv1a(base + leadInEnd, count: metadataLength)
                if let candidates = metadataByHash[hash] {
                    for candidate in candidates {
                        let block = metadataBlocks[candidate]
                        if block.length == metadataLength, block.toc == toc,
                           memcmp(base + block.offset, base + leadInEnd, metadataLength) == 0 {
                            metadataID = candidate
                            break
                        }
                    }
                }

                if let known = metadataID {
                    // Identical bytes declare identical objects, and the properties they
                    // carry were merged the first time round.
                    Self.apply(metadataBlocks[known],
                               rawIndexByPath: &rawIndexByPath,
                               activeObjects: &activeObjects)
                } else {
                    let objects = try Self.readMetadata(at: leadInEnd,
                                                        limit: segmentEnd,
                                                        bigEndian: bigEndian,
                                                        index: index)
                    let block = ParsedMetadata(offset: leadInEnd,
                                               length: metadataLength,
                                               toc: toc,
                                               newObjectList: newObjectList,
                                               objects: objects)
                    Self.apply(block, rawIndexByPath: &rawIndexByPath, activeObjects: &activeObjects)
                    metadataBlocks.append(block)
                    let identifier = metadataBlocks.count - 1
                    metadataByHash[hash, default: []].append(identifier)
                    metadataID = identifier
                }
            } else {
                let objects = try Self.readMetadata(at: leadInEnd,
                                                    limit: segmentEnd,
                                                    bigEndian: bigEndian,
                                                    index: index)
                Self.apply(ParsedMetadata(offset: leadInEnd, length: 0, toc: toc,
                                          newObjectList: newObjectList, objects: objects),
                           rawIndexByPath: &rawIndexByPath, activeObjects: &activeObjects)
            }

            currentMetadataID = metadataID
            // A cached layout is only reusable when this block defines the whole object
            // list; otherwise the layout also depends on carried-over objects.
            currentLayout = (newObjectList ? metadataID.flatMap { layoutByMetadata[$0] } : nil)
        }

        if toc & TDMSFormat.tocRawData != 0 && !activeObjects.isEmpty {
            let interleaved = toc & TDMSFormat.tocInterleavedData != 0
            let rawSize = max(0, segmentEnd - rawStart)

            if !incomplete,
               let cached = currentLayout,
               cached.interleaved == interleaved,
               cached.bigEndian == bigEndian,
               cached.chunkSize > 0,
               rawSize / cached.chunkSize > 0 {
                // Same object list as the previous segment: no layout work at all.
                Self.appendSegment(index: index,
                                   layoutIndex: cached.layoutIndex,
                                   rawStart: rawStart,
                                   chunkCount: rawSize / cached.chunkSize,
                                   chunksBefore: &chunksBefore)
            } else {
                let result = try Self.addSegment(index: index,
                                                 layoutCache: &layoutCache,
                                                 chunksBefore: &chunksBefore,
                                                 activeObjects: activeObjects,
                                                 rawIndexByPath: rawIndexByPath,
                                                 rawStart: rawStart,
                                                 rawSize: rawSize,
                                                 interleaved: interleaved,
                                                 bigEndian: bigEndian,
                                                 incomplete: incomplete)
                if let result {
                    let info = (chunkSize: result.chunkSize, layoutIndex: result.layoutIndex,
                                interleaved: interleaved, bigEndian: bigEndian)
                    currentLayout = info
                    // Only cacheable when the block defines the whole list itself: a
                    // "same as previous" object resolves against state that an
                    // intervening block could have changed.
                    if let identifier = currentMetadataID,
                       metadataBlocks.indices.contains(identifier),
                       metadataBlocks[identifier].newObjectList,
                       metadataBlocks[identifier].objects.allSatisfy({ !$0.sameAsPrevious }) {
                        layoutByMetadata[identifier] = info
                    }
                } else {
                    currentLayout = nil
                }
            }
        }

        if incomplete || segmentEnd <= position {
            position = min(segmentEnd, fileSize)
            isComplete = true
            return false
        }
        position = segmentEnd
        if position + TDMSFormat.leadInSize > fileSize {
            isComplete = true
        }
        return true
    }

    // MARK: metadata

    /// Applies a parsed metadata block: the raw data indexes it declares and the
    /// resulting list of objects carrying raw data, in chunk order.
    private static func apply(
        _ block: ParsedMetadata,
        rawIndexByPath: inout [String: ObjectRawIndex],
        activeObjects: inout [String]
    ) {
        if block.newObjectList {
            activeObjects.removeAll(keepingCapacity: true)
        }
        for object in block.objects {
            var hasRawData = false
            if let entry = object.entry {
                rawIndexByPath[object.path] = entry
                hasRawData = true
            } else if object.sameAsPrevious {
                hasRawData = rawIndexByPath[object.path] != nil
            }
            if hasRawData, !activeObjects.contains(object.path) {
                activeObjects.append(object.path)
            }
        }
    }

    private static func readMetadata(
        at start: Int,
        limit: Int,
        bigEndian: Bool,
        index: TDMSFileIndex
    ) throws -> [DeclaredObject] {
        var cursor = TDMSCursor(base: index.file.base, limit: limit, offset: start, bigEndian: bigEndian)
        let objectCount = Int(try cursor.readUInt32())
        guard objectCount >= 0, objectCount < 10_000_000 else { throw TDMSReaderError.corruptedData }

        var rawIndexByPath: [String: ObjectRawIndex] = [:]
        var declared: [DeclaredObject] = []
        declared.reserveCapacity(objectCount)

        for _ in 0..<objectCount {
            let path = try cursor.readString()
            let header = try cursor.readUInt32()
            var sameAsPrevious = false

            switch header {
            case TDMSFormat.noRawData:
                break

            case TDMSFormat.sameAsPrevious:
                sameAsPrevious = true

            case TDMSFormat.daqmxFormatChanging, TDMSFormat.daqmxDigitalLine, TDMSFormat.daqmxLegacy:
                rawIndexByPath[path] = try readDAQmxIndex(&cursor, existing: nil)

            default:
                let dataType = try cursor.readUInt32()
                let dimension = try cursor.readUInt32()
                let valueCount = Int(clamping: try cursor.readUInt64())
                guard dimension == 1 else { throw TDMSReaderError.corruptedData }
                var entry: ObjectRawIndex
                if dataType == TDMSFormat.tString {
                    let totalBytes = Int(clamping: try cursor.readUInt64())
                    entry = ObjectRawIndex(dataType: dataType, valueCount: valueCount, chunkBytes: totalBytes)
                } else {
                    let elementSize = TDMSFormat.size(of: dataType)
                    guard elementSize > 0 || valueCount == 0 else { throw TDMSReaderError.corruptedData }
                    entry = ObjectRawIndex(dataType: dataType,
                                           valueCount: valueCount,
                                           chunkBytes: elementSize * valueCount)
                }
                rawIndexByPath[path] = entry
            }

            let properties = try readProperties(&cursor)
            register(path: path, properties: properties, index: index, rawIndexByPath: &rawIndexByPath)
            declared.append(DeclaredObject(path: path,
                                           entry: rawIndexByPath[path],
                                           sameAsPrevious: sameAsPrevious))
        }
        return declared
    }

    /// FNV-1a over a byte range, used to look up an already-parsed metadata block.
    private static func fnv1a(_ pointer: UnsafeRawPointer, count: Int) -> UInt64 {
        var hash: UInt64 = 0xcbf2_9ce4_8422_2325
        let bytes = UnsafeRawBufferPointer(start: pointer, count: count)
        for byte in bytes {
            hash = (hash ^ UInt64(byte)) &* 0x0000_0100_0000_01B3
        }
        return hash
    }

    private static func readProperties(_ cursor: inout TDMSCursor) throws -> [String: String] {
        let count = Int(try cursor.readUInt32())
        guard count >= 0, count < 10_000_000 else { throw TDMSReaderError.corruptedData }
        var properties: [String: String] = [:]
        properties.reserveCapacity(count)
        for _ in 0..<count {
            let name = try cursor.readString()
            let type = try cursor.readUInt32()
            properties[name] = try readPropertyValue(&cursor, type: type)
        }
        return properties
    }

    private static func readPropertyValue(_ cursor: inout TDMSCursor, type: UInt32) throws -> String {
        switch type {
        case TDMSFormat.tString:
            return try cursor.readString()
        case TDMSFormat.tTimestamp:
            let fraction = try cursor.readUInt64()
            let seconds = try cursor.readInt64()
            return TDMSTimestamp.format(seconds: seconds, fraction: fraction)
        case TDMSFormat.tInt8:
            return String(Int8(bitPattern: try cursor.readUInt8Value()))
        case TDMSFormat.tUInt8:
            return String(try cursor.readUInt8Value())
        case TDMSFormat.tBoolean:
            return try cursor.readUInt8Value() != 0 ? "true" : "false"
        case TDMSFormat.tInt16:
            return String(Int16(bitPattern: try cursor.readUInt16Value()))
        case TDMSFormat.tUInt16:
            return String(try cursor.readUInt16Value())
        case TDMSFormat.tInt32:
            return String(Int32(bitPattern: try cursor.readUInt32()))
        case TDMSFormat.tUInt32:
            return String(try cursor.readUInt32())
        case TDMSFormat.tInt64:
            return String(try cursor.readInt64())
        case TDMSFormat.tUInt64:
            return String(try cursor.readUInt64())
        case TDMSFormat.tFloat32, TDMSFormat.tFloat32Unit:
            return String(try cursor.readFloat())
        case TDMSFormat.tFloat64, TDMSFormat.tFloat64Unit:
            return String(try cursor.readDouble())
        case TDMSFormat.tVoid:
            return ""
        default:
            // Extended floats and anything unrecognised: skip the declared width.
            let width = TDMSFormat.size(of: type)
            guard width > 0 else { throw TDMSReaderError.corruptedData }
            try cursor.skip(width)
            return ""
        }
    }

    /// DAQmx raw data index: value count, then format-changing scalers, then the width
    /// of each raw buffer. A channel's values live at `rawByteOffset` within a row of
    /// `bufferWidth` bytes, so the same arithmetic as interleaved data applies.
    private static func readDAQmxIndex(_ cursor: inout TDMSCursor, existing: ObjectRawIndex?) throws -> ObjectRawIndex {
        _ = try cursor.readUInt32()                 // always 0xFFFFFFFF for DAQmx
        let dimension = try cursor.readUInt32()
        let valueCount = Int(clamping: try cursor.readUInt64())
        guard dimension == 1 else { throw TDMSReaderError.corruptedData }

        let scalerCount = Int(try cursor.readUInt32())
        guard scalerCount >= 0, scalerCount < 1_000_000 else { throw TDMSReaderError.corruptedData }
        var scalerType: UInt32 = TDMSFormat.tVoid
        var byteOffset = 0
        var bufferIndex = 0
        for scaler in 0..<scalerCount {
            let type = try cursor.readUInt32()
            let buffer = try cursor.readUInt32()    // raw buffer index
            let offset = try cursor.readUInt32()    // raw byte offset within the stride
            _ = try cursor.readUInt32()             // sample format bitmap
            _ = try cursor.readUInt32()             // scale id
            if scaler == 0 {
                scalerType = type
                byteOffset = Int(offset)
                bufferIndex = Int(buffer)
            }
        }

        let widthCount = Int(try cursor.readUInt32())
        guard widthCount >= 0, widthCount < 1_000_000 else { throw TDMSReaderError.corruptedData }
        var widths: [Int] = []
        widths.reserveCapacity(widthCount)
        for _ in 0..<widthCount {
            widths.append(Int(try cursor.readUInt32()))
        }
        // Channels sharing a raw buffer share its row width; that width is the stride.
        let stride = widths.indices.contains(bufferIndex) ? widths[bufferIndex] : (widths.first ?? 0)

        var entry = ObjectRawIndex(dataType: scalerType,
                                   valueCount: valueCount,
                                   chunkBytes: stride * valueCount,
                                   daqmxOffset: byteOffset,
                                   daqmxStride: stride,
                                   daqmxBuffer: bufferIndex,
                                   isDAQmx: true)
        if let existing, existing.isScaled {
            entry.scaleSlope = existing.scaleSlope
            entry.scaleIntercept = existing.scaleIntercept
            entry.isScaled = true
        }
        return entry
    }

    // MARK: object registration

    private static func register(
        path: String,
        properties: [String: String],
        index: TDMSFileIndex,
        rawIndexByPath: inout [String: ObjectRawIndex]
    ) {
        let (groupName, channelName) = TDMSPath.split(path)

        guard let groupName else {                      // "/" — the file object
            index.fileProperties.merge(properties) { _, new in new }
            return
        }

        if index.groupProperties[groupName] == nil {
            index.groupProperties[groupName] = [:]
            index.groupOrder.append(groupName)
        }

        guard let channelName else {                    // "/'Group'"
            index.groupProperties[groupName]?.merge(properties) { _, new in new }
            return
        }

        let channelIndex: Int
        if let existing = index.channelIndexByPath[path] {
            channelIndex = existing
        } else {
            channelIndex = index.channels.count
            index.channels.append(TDMSIndexedChannel(path: path, groupName: groupName,
                                                     name: channelName, slotKey: channelIndex))
            index.channelIndexByPath[path] = channelIndex
        }
        index.channels[channelIndex].properties.merge(properties) { _, new in new }

        // DAQmx channels carry their linear scale in properties; fold it into the raw index.
        if var entry = rawIndexByPath[path], entry.isDAQmx {
            let props = index.channels[channelIndex].properties
            if let slope = Double(props["NI_Scale[1]_Linear_Slope"] ?? props["NI_Scale[0]_Linear_Slope"] ?? "") {
                entry.scaleSlope = slope
                entry.scaleIntercept = Double(props["NI_Scale[1]_Linear_Y_Intercept"]
                                              ?? props["NI_Scale[0]_Linear_Y_Intercept"] ?? "") ?? 0
                entry.isScaled = true
                rawIndexByPath[path] = entry
            }
        }
    }

    // MARK: raw data layout

    /// Identifies an object list + raw layout. Compared rather than serialised so that
    /// indexing a file with tens of thousands of segments allocates nothing per segment.
    struct LayoutDescriptor: Equatable {
        var chunkSize: Int
        var interleaved: Bool
        var bigEndian: Bool
        var partialBytes: Int
        var entries: [Entry]

        struct Entry: Equatable {
            var channelIndex: Int
            var dataType: UInt32
            var valueCount: Int
            var chunkBytes: Int
            var daqmxOffset: Int
            var daqmxStride: Int
        }
    }

    private static func addSegment(
        index: TDMSFileIndex,
        layoutCache: inout [UInt64: [Int]],
        chunksBefore: inout Int,
        activeObjects: [String],
        rawIndexByPath: [String: ObjectRawIndex],
        rawStart: Int,
        rawSize: Int,
        interleaved: Bool,
        bigEndian: Bool,
        incomplete: Bool
    ) throws -> (chunkSize: Int, layoutIndex: Int)? {
        var entries: [(path: String, raw: ObjectRawIndex)] = []
        entries.reserveCapacity(activeObjects.count)
        for path in activeObjects {
            guard let raw = rawIndexByPath[path] else { throw TDMSReaderError.corruptedData }
            entries.append((path, raw))
        }

        // DAQmx channels can share one raw buffer, so identical (offset, stride) pairs
        // must be counted once when sizing a chunk.
        var chunkSize = 0
        var countedBuffers = Set<Int>()
        for entry in entries {
            if entry.raw.isDAQmx {
                if countedBuffers.insert(entry.raw.daqmxBuffer).inserted {
                    chunkSize += entry.raw.daqmxStride * entry.raw.valueCount
                }
            } else {
                chunkSize += entry.raw.chunkBytes
            }
        }
        guard chunkSize > 0 else { return nil }

        let fullChunks = rawSize / chunkSize
        // Only trust a short tail when the segment is known to be incomplete. In a
        // well-formed segment a non-multiple size means something else is wrong, and
        // inventing values from it would be a guess.
        let remainder = incomplete ? rawSize % chunkSize : 0

        // Interleaved layout: one row per sample holding one value from every channel,
        // so a channel's offset accumulates element sizes rather than block sizes.
        let rowSize = entries.reduce(0) { $0 + TDMSFormat.size(of: $1.raw.dataType) }

        var used: (chunkSize: Int, layoutIndex: Int)?
        if fullChunks > 0 {
            let layoutIndex = layout(
                for: entries, chunkSize: chunkSize, rowSize: rowSize,
                interleaved: interleaved, bigEndian: bigEndian, partialBytes: nil,
                index: index, cache: &layoutCache
            )
            appendSegment(index: index, layoutIndex: layoutIndex, rawStart: rawStart,
                          chunkCount: fullChunks, chunksBefore: &chunksBefore)
            used = (chunkSize, layoutIndex)
        }

        if remainder > 0 && !interleaved {
            // Short final chunk: each channel keeps whatever whole values reached disk.
            let layoutIndex = layout(
                for: entries, chunkSize: remainder, rowSize: rowSize,
                interleaved: false, bigEndian: bigEndian, partialBytes: remainder,
                index: index, cache: &layoutCache
            )
            if !index.layouts[layoutIndex].slots.isEmpty {
                appendSegment(index: index, layoutIndex: layoutIndex,
                              rawStart: rawStart + fullChunks * chunkSize,
                              chunkCount: 1, chunksBefore: &chunksBefore)
            }
        }
        return used
    }

    /// Builds (or reuses) the layout for an object list. Identical object lists across
    /// segments hit the cache, so a 100k-segment file holds one layout, not 100k.
    private static func layout(
        for entries: [(path: String, raw: ObjectRawIndex)],
        chunkSize: Int,
        rowSize: Int,
        interleaved: Bool,
        bigEndian: Bool,
        partialBytes: Int?,
        index: TDMSFileIndex,
        cache: inout [UInt64: [Int]]
    ) -> Int {
        // Hash first, and compare field by field, so a cache hit costs no allocation.
        var hash: UInt64 = 0xcbf2_9ce4_8422_2325
        func mix(_ value: Int) {
            hash = (hash ^ UInt64(bitPattern: Int64(value))) &* 0x0000_0100_0000_01B3
        }
        mix(chunkSize); mix(interleaved ? 1 : 0); mix(bigEndian ? 1 : 0); mix(partialBytes ?? -1)
        for entry in entries {
            mix(index.channelIndexByPath[entry.path] ?? -1)
            mix(Int(entry.raw.dataType)); mix(entry.raw.valueCount); mix(entry.raw.chunkBytes)
            mix(entry.raw.daqmxOffset); mix(entry.raw.daqmxStride); mix(entry.raw.daqmxBuffer)
        }
        let key = hash

        if let candidates = cache[key] {
            for candidate in candidates {
                let existing = index.layoutDescriptors[candidate]
                guard existing.chunkSize == chunkSize,
                      existing.interleaved == interleaved,
                      existing.bigEndian == bigEndian,
                      existing.partialBytes == (partialBytes ?? -1),
                      existing.entries.count == entries.count else { continue }
                var same = true
                for (position, entry) in entries.enumerated() {
                    let stored = existing.entries[position]
                    if stored.channelIndex != (index.channelIndexByPath[entry.path] ?? -1)
                        || stored.dataType != entry.raw.dataType
                        || stored.valueCount != entry.raw.valueCount
                        || stored.chunkBytes != entry.raw.chunkBytes
                        || stored.daqmxOffset != entry.raw.daqmxOffset
                        || stored.daqmxStride != entry.raw.daqmxStride {
                        same = false
                        break
                    }
                }
                if same { return candidate }
            }
        }

        let built = TDMSSegmentLayout(chunkSize: chunkSize)
        var offsetInChunk = 0
        var offsetInRow = 0
        var remaining = partialBytes ?? 0

        for entry in entries {
            let raw = entry.raw
            let elementSize = TDMSFormat.size(of: raw.dataType)
            var slot: TDMSChannelSlot

            if raw.isDAQmx {
                slot = TDMSChannelSlot(offsetInChunk: raw.daqmxOffset,
                                       stride: raw.daqmxStride,
                                       valuesPerChunk: raw.valueCount,
                                       dataType: raw.dataType,
                                       bigEndian: bigEndian,
                                       scaleSlope: raw.scaleSlope,
                                       scaleIntercept: raw.scaleIntercept,
                                       isScaled: raw.isScaled)
            } else if interleaved {
                slot = TDMSChannelSlot(offsetInChunk: offsetInRow,
                                       stride: rowSize,
                                       valuesPerChunk: raw.valueCount,
                                       dataType: raw.dataType,
                                       bigEndian: bigEndian)
            } else {
                var valuesHere = raw.valueCount
                if partialBytes != nil {
                    // Contiguous tail: hand each channel its block until the bytes run out.
                    let available = min(raw.chunkBytes, max(0, remaining))
                    remaining -= raw.chunkBytes
                    valuesHere = elementSize > 0 ? available / elementSize : 0
                    if raw.dataType == TDMSFormat.tString {
                        valuesHere = 0      // a half-written string block is not worth guessing at
                    }
                }
                slot = TDMSChannelSlot(offsetInChunk: offsetInChunk,
                                       stride: elementSize,
                                       valuesPerChunk: valuesHere,
                                       dataType: raw.dataType,
                                       bigEndian: bigEndian)
            }

            if let channelIndex = index.channelIndexByPath[entry.path], slot.valuesPerChunk > 0 {
                built.slots[channelIndex] = slot
            }

            offsetInChunk += raw.chunkBytes
            offsetInRow += elementSize
        }

        index.layouts.append(built)
        index.layoutDescriptors.append(LayoutDescriptor(
            chunkSize: chunkSize,
            interleaved: interleaved,
            bigEndian: bigEndian,
            partialBytes: partialBytes ?? -1,
            entries: entries.map {
                LayoutDescriptor.Entry(channelIndex: index.channelIndexByPath[$0.path] ?? -1,
                                       dataType: $0.raw.dataType,
                                       valueCount: $0.raw.valueCount,
                                       chunkBytes: $0.raw.chunkBytes,
                                       daqmxOffset: $0.raw.daqmxOffset,
                                       daqmxStride: $0.raw.daqmxStride)
            }
        ))
        let layoutIndex = index.layouts.count - 1
        cache[key, default: []].append(layoutIndex)
        return layoutIndex
    }

    private static func appendSegment(
        index: TDMSFileIndex,
        layoutIndex: Int,
        rawStart: Int,
        chunkCount: Int,
        chunksBefore: inout Int
    ) {
        let segmentIndex = index.segments.count
        index.segments.append(TDMSSegmentRecord(rawStart: rawStart,
                                                chunkCount: chunkCount,
                                                layoutIndex: layoutIndex,
                                                chunksBefore: chunksBefore))
        chunksBefore += chunkCount

        for (channelIndex, slot) in index.layouts[layoutIndex].slots {
            let channel = index.channels[channelIndex]
            if channel.dataType == TDMSFormat.tVoid {
                channel.dataType = slot.dataType
            }
            let added = chunkCount * slot.valuesPerChunk
            // Extend the previous run when this segment continues it, so the common
            // case of one layout repeated across every segment stays a single run.
            if var last = channel.runs.last,
               last.layoutIndex == layoutIndex,
               last.lastSegment == segmentIndex - 1,
               last.valuesPerChunk == slot.valuesPerChunk {
                last.lastSegment = segmentIndex
                last.totalValues += added
                channel.runs[channel.runs.count - 1] = last
            } else {
                channel.runs.append(TDMSChannelRun(layoutIndex: layoutIndex,
                                                   firstSegment: segmentIndex,
                                                   lastSegment: segmentIndex,
                                                   valuesPerChunk: slot.valuesPerChunk,
                                                   valuesBefore: channel.totalValues,
                                                   totalValues: added))
            }
            channel.totalValues += added
        }
    }
}

private extension TDMSCursor {
    mutating func readUInt8Value() throws -> UInt8 {
        guard offset >= 0, offset <= limit - 1 else { throw TDMSReaderError.corruptedData }
        let value = base.load(fromByteOffset: offset, as: UInt8.self)
        offset += 1
        return value
    }

    mutating func readUInt16Value() throws -> UInt16 {
        guard offset >= 0, offset <= limit - 2 else { throw TDMSReaderError.corruptedData }
        let raw = TDMSLoad.uint16(base, offset)
        offset += 2
        return bigEndian ? raw.bigEndian : raw.littleEndian
    }
}

// MARK: - Object paths

enum TDMSPath {
    /// Splits "/'Group'/'Channel'" into its parts, unescaping doubled quotes.
    /// Returns (nil, nil) for the file object, (group, nil) for a group.
    static func split(_ path: String) -> (String?, String?) {
        var parts: [String] = []
        let characters = Array(path)
        var i = 0
        while i < characters.count {
            guard characters[i] == "/" else { return (nil, nil) }
            i += 1
            if i < characters.count && characters[i] == "'" {
                i += 1
                var buffer = ""
                while i < characters.count {
                    if characters[i] == "'" {
                        if i + 1 < characters.count && characters[i + 1] == "'" {
                            buffer.append("'")
                            i += 2
                            continue
                        }
                        i += 1
                        break
                    }
                    buffer.append(characters[i])
                    i += 1
                }
                parts.append(buffer)
            } else {
                var buffer = ""
                while i < characters.count && characters[i] != "/" {
                    buffer.append(characters[i])
                    i += 1
                }
                parts.append(buffer)
            }
        }
        switch parts.count {
        case 0: return (nil, nil)
        case 1: return (parts[0], nil)
        default: return (parts[0], parts[1])
        }
    }
}

// MARK: - Timestamps

enum TDMSTimestamp {
    /// Seconds since the Unix epoch for a TDMS timestamp (seconds since 1904-01-01 UTC
    /// plus a 2^-64 fraction).
    @inline(__always)
    static func unixSeconds(seconds: Int64, fraction: UInt64) -> Double {
        Double(seconds) + Double(fraction) * 0x1p-64 - TDMSFormat.epochOffset
    }

    /// "yyyy-MM-dd HH:mm:ss.SSS" in UTC, computed directly so that formatting a million
    /// timestamps doesn't go through DateFormatter.
    static func format(seconds: Int64, fraction: UInt64) -> String {
        let total = Double(seconds) - TDMSFormat.epochOffset + Double(fraction) * 0x1p-64
        guard total.isFinite, abs(total) < 1e15 else { return "" }
        let whole = Int64(total.rounded(.down))
        let milliseconds = Int((total - Double(whole)) * 1000).clampedMilliseconds
        var days = whole / 86_400
        var secondsOfDay = whole % 86_400
        if secondsOfDay < 0 {
            secondsOfDay += 86_400
            days -= 1
        }
        let (year, month, day) = civilFromDays(days)
        let hour = Int(secondsOfDay / 3600)
        let minute = Int((secondsOfDay % 3600) / 60)
        let second = Int(secondsOfDay % 60)
        return String(format: "%04d-%02d-%02d %02d:%02d:%02d.%03d",
                      year, month, day, hour, minute, second, milliseconds)
    }

    /// Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    private static func civilFromDays(_ days: Int64) -> (Int, Int, Int) {
        let z = days + 719_468
        let era = (z >= 0 ? z : z - 146_096) / 146_097
        let dayOfEra = z - era * 146_097
        let yearOfEra = (dayOfEra - dayOfEra / 1460 + dayOfEra / 36_524 - dayOfEra / 146_096) / 365
        let year = yearOfEra + era * 400
        let dayOfYear = dayOfEra - (365 * yearOfEra + yearOfEra / 4 - yearOfEra / 100)
        let mp = (5 * dayOfYear + 2) / 153
        let day = dayOfYear - (153 * mp + 2) / 5 + 1
        let month = mp < 10 ? mp + 3 : mp - 9
        return (Int(month <= 2 ? year + 1 : year), Int(month), Int(day))
    }
}

private extension Int {
    var clampedMilliseconds: Int { Swift.max(0, Swift.min(999, self)) }
}

// MARK: - Reader

/// `TDMSReader` backed by the index above. Metadata is parsed once per file; every
/// channel window is served from the memory map without re-parsing anything.
/// `TDMSReader` backed by the index above.
///
/// Opening only indexes the head of the file — enough for the channel list and the first
/// screenful of samples — because a segment-per-write log can hold millions of segments
/// and walking them all means reading the file end to end. The rest of the index is
/// filled in on demand (when a read asks for values beyond it) and in the background
/// (`finishIndexing`), which is when sample counts become exact.
final class SwiftTDMSReader: TDMSReader {
    /// How much of the file to index before showing anything. Enough for the object
    /// list plus a few hundred segments of samples in a typical appended log.
    private static let headBudget = 16 << 20
    /// Slice size for background completion, so channel reads can interleave.
    private static let backgroundSlice = 512 << 20

    private var walker: TDMSIndexBuilder?
    private var url: URL?
    private var channelIndexByID: [UUID: Int] = [:]
    private var channelIDs: [UUID] = []
    private var groupIDs: [String: UUID] = [:]
    private var fileID = UUID()
    private let workQueue: OperationQueue = {
        let queue = OperationQueue()
        queue.name = "com.tdmsee.swift.reader"
        queue.qualityOfService = .userInitiated
        queue.maxConcurrentOperationCount = 1
        return queue
    }()

    // MARK: metadata

    func readMetadata(url: URL, progress: @escaping (Double) -> Void) async throws -> TDMSFile {
        try await runOnWorkQueue {
            self.channelIndexByID.removeAll()
            self.channelIDs.removeAll()
            self.groupIDs.removeAll()
            self.fileID = UUID()
            self.walker = nil
            self.url = url

#if DEBUG
            let indexStart = DispatchTime.now().uptimeNanoseconds
#endif
            let walker = try TDMSIndexBuilder(url: url)
            try walker.advance(byteBudget: Self.headBudget, progress: progress)
            self.walker = walker
#if DEBUG
            let indexEnd = DispatchTime.now().uptimeNanoseconds
            print(String(format: "[TDMS] head index %.3fs, complete: %@ | %d segments, %d layouts, %d channels",
                         Double(indexEnd - indexStart) / 1e9,
                         walker.isComplete ? "yes" : "no",
                         walker.index.segments.count, walker.index.layouts.count,
                         walker.index.channels.count))
#endif
            progress(1.0)
            return self.makeFileModel(url: url, walker: walker)
        }
    }

    /// Finishes an index that only covered the head of the file, and hands back the
    /// refreshed model: exact sample counts, plus any channels the tail declared.
    /// Runs in slices so channel reads are not stuck behind it.
    func finishIndexing(progress: @escaping (Double) -> Void) async throws -> TDMSFile? {
        guard let walker = self.walker, !walker.isComplete, let url = self.url else { return nil }
#if DEBUG
        let backgroundStart = DispatchTime.now().uptimeNanoseconds
        defer {
            print(String(format: "[TDMS] background indexing took %.2fs",
                         Double(DispatchTime.now().uptimeNanoseconds - backgroundStart) / 1e9))
        }
#endif

        while true {
            let done: Bool = try await runOnWorkQueue {
                // A different file was opened in the meantime: stop quietly.
                guard self.walker === walker else { return true }
                try walker.advance(byteBudget: Self.backgroundSlice, progress: progress)
                return walker.isComplete
            }
            if done { break }
        }

        return try await runOnWorkQueue {
            guard self.walker === walker, walker.isComplete else { return nil }
#if DEBUG
            let runCount = walker.index.channels.reduce(0) { $0 + $1.runs.count }
            print(String(format: "[TDMS] background index complete | %d segments, %d layouts, %d runs",
                         walker.index.segments.count, walker.index.layouts.count, runCount))
#endif
            progress(1.0)
            return self.makeFileModel(url: url, walker: walker)
        }
    }

    /// Builds the app-level model from the index, reusing the identifiers already handed
    /// out so selections and loaded data survive a refresh.
    private func makeFileModel(url: URL, walker: TDMSIndexBuilder) -> TDMSFile {
        let index = walker.index
        var groupBuckets: [String: [TDMSChannel]] = [:]
        var colorIndex = 0

        for (position, channel) in index.channels.enumerated() {
            let identifier: UUID
            if position < channelIDs.count {
                identifier = channelIDs[position]
            } else {
                identifier = UUID()
                channelIDs.append(identifier)
            }
            channelIndexByID[identifier] = position

            let total = walker.totalValues(forChannel: position)
            let model = TDMSChannel(
                id: identifier,
                name: channel.name,
                dataType: Self.mapDataType(channel.dataType),
                unit: Self.resolvedUnit(from: channel.properties),
                description: channel.properties["description"].flatMap { $0.isEmpty ? nil : $0 },
                properties: Self.mapProperties(channel.properties),
                sampleRate: Self.extractSampleRate(from: channel.properties),
                dataCount: total.count,
                dataCountIsEstimated: total.isEstimate,
                color: TDMSColorPalette.colors[colorIndex % TDMSColorPalette.colors.count]
            )
            colorIndex += 1
            groupBuckets[channel.groupName, default: []].append(model)
        }

        let groups = index.groupOrder.map { name -> TDMSGroup in
            let identifier = groupIDs[name] ?? UUID()
            groupIDs[name] = identifier
            return TDMSGroup(
                id: identifier,
                name: name,
                properties: Self.mapProperties(index.groupProperties[name] ?? [:]),
                channels: groupBuckets[name] ?? []
            )
        }

        let size = (try? FileManager.default.attributesOfItem(atPath: url.path)[.size] as? NSNumber)?.int64Value
            ?? Int64(index.file.count)

        return TDMSFile(
            id: fileID,
            url: url,
            displayName: url.lastPathComponent,
            sizeBytes: size,
            properties: Self.mapProperties(index.fileProperties),
            groups: groups
        )
    }

    // MARK: channel data

    func readChannelData(
        file: TDMSFile,
        channelID: UUID,
        startIndex: Int,
        pointCount: Int,
        progress: @escaping (Double) -> Void
    ) async throws -> TDMSChannelData {
        try await runOnWorkQueue {
            guard let walker = self.walker else { throw TDMSReaderError.unavailable }
            let index = walker.index
            guard let position = self.channelIndexByID[channelID], position < index.channels.count else {
                throw TDMSReaderError.channelNotFound
            }
            let channel = index.channels[position]

            let start = max(0, startIndex)
            let wanted = max(0, pointCount)
            // The index may only cover the head of the file; walk far enough to answer
            // this window before deciding how much of it exists.
            if !walker.isComplete, channel.totalValues < start + wanted {
                try walker.advance(untilChannel: position, hasValues: start + wanted, progress: progress)
            }
            let available = max(0, min(wanted, channel.totalValues - start))
            guard available > 0 else {
                progress(1.0)
                return TDMSChannelData(channelID: channelID, values: [], stringValues: nil, times: nil)
            }

            let isString = channel.dataType == TDMSFormat.tString
            let isTimestamp = channel.dataType == TDMSFormat.tTimestamp
            var values = [Double](repeating: 0, count: available)
            var strings: [String] = []
            if isString || isTimestamp {
                strings.reserveCapacity(available)
            }

            var written = 0
            values.withUnsafeMutableBufferPointer { destination in
                self.gatherWindow(
                    index: index,
                    channel: channel,
                    start: start,
                    count: available,
                    destination: destination,
                    written: &written,
                    strings: &strings,
                    progress: progress
                )
            }

            if written < available {
                values.removeLast(available - written)
            }
            let times = Self.makeTimes(for: channelID, startIndex: start, sampleCount: values.count, in: file)
            progress(1.0)
            return TDMSChannelData(
                channelID: channelID,
                values: values,
                stringValues: strings.isEmpty ? nil : strings,
                times: times
            )
        }
    }

    // MARK: window resolution

    private func gatherWindow(
        index: TDMSFileIndex,
        channel: TDMSIndexedChannel,
        start: Int,
        count: Int,
        destination: UnsafeMutableBufferPointer<Double>,
        written: inout Int,
        strings: inout [String],
        progress: (Double) -> Void
    ) {
        let end = start + count
        let base = index.file.base
        let limit = index.file.count
        var lastReported = 0.0

        for run in channel.runs {
            if run.valuesBefore + run.totalValues <= start { continue }
            if run.valuesBefore >= end { break }
            guard run.valuesPerChunk > 0 else { continue }

            let layout = index.layouts[run.layoutIndex]
            guard let slot = layout.slots[channel.slotKey] else { continue }

            // Locate the chunk holding `start` inside this run, then walk forward.
            let firstValue = max(start, run.valuesBefore)
            let chunkOrdinal = (firstValue - run.valuesBefore) / run.valuesPerChunk
            let baseChunks = index.segments[run.firstSegment].chunksBefore
            var segmentIndex = Self.segmentContaining(chunkOrdinal: chunkOrdinal,
                                                      run: run,
                                                      segments: index.segments,
                                                      baseChunks: baseChunks)

            while segmentIndex <= run.lastSegment {
                let segment = index.segments[segmentIndex]
                let chunksBeforeSegment = segment.chunksBefore - baseChunks
                var chunk = max(0, chunkOrdinal - chunksBeforeSegment)
                while chunk < segment.chunkCount {
                    let chunkFirstValue = run.valuesBefore + (chunksBeforeSegment + chunk) * run.valuesPerChunk
                    if chunkFirstValue >= end { return }
                    let low = max(0, start - chunkFirstValue)
                    let high = min(run.valuesPerChunk, end - chunkFirstValue)
                    if low < high {
                        let chunkBase = segment.rawStart + chunk * layout.chunkSize + slot.offsetInChunk
                        Self.gather(base: base,
                                    limit: limit,
                                    slot: slot,
                                    chunkBase: chunkBase,
                                    low: low,
                                    high: high,
                                    destination: destination,
                                    written: &written,
                                    strings: &strings,
                                    valuesPerChunk: run.valuesPerChunk)
                        let fraction = Double(written) / Double(count)
                        if fraction - lastReported >= 0.02 {
                            lastReported = fraction
                            progress(min(0.99, fraction))
                        }
                    }
                    chunk += 1
                }
                segmentIndex += 1
            }
        }
    }

    /// Binary search over the run's segments for the one holding a chunk ordinal.
    private static func segmentContaining(
        chunkOrdinal: Int,
        run: TDMSChannelRun,
        segments: [TDMSSegmentRecord],
        baseChunks: Int
    ) -> Int {
        var low = run.firstSegment
        var high = run.lastSegment
        while low < high {
            let middle = (low + high + 1) / 2
            if segments[middle].chunksBefore - baseChunks <= chunkOrdinal {
                low = middle
            } else {
                high = middle - 1
            }
        }
        return low
    }

    // MARK: value gathering

    private static func gather(
        base: UnsafeRawPointer,
        limit: Int,
        slot: TDMSChannelSlot,
        chunkBase: Int,
        low: Int,
        high: Int,
        destination: UnsafeMutableBufferPointer<Double>,
        written: inout Int,
        strings: inout [String],
        valuesPerChunk: Int
    ) {
        let count = high - low
        guard count > 0, written + count <= destination.count else { return }

        if slot.dataType == TDMSFormat.tString {
            gatherStrings(base: base, limit: limit, slot: slot, chunkBase: chunkBase,
                          low: low, high: high, valuesPerChunk: valuesPerChunk,
                          destination: destination, written: &written, strings: &strings)
            return
        }

        let stride = slot.stride
        guard stride > 0 else { return }
        let firstByte = chunkBase + low * stride
        let lastByte = chunkBase + (high - 1) * stride + TDMSFormat.size(of: slot.dataType)
        guard firstByte >= 0, lastByte <= limit else { return }

        guard let out = destination.baseAddress else { return }
        let target = out + written
        let source = base + firstByte
        let contiguous = stride == TDMSFormat.size(of: slot.dataType)

        switch slot.dataType {
        case TDMSFormat.tFloat64, TDMSFormat.tFloat64Unit:
            if contiguous && !slot.bigEndian {
                memcpy(target, source, count * 8)          // the common case: straight copy
            } else {
                for i in 0..<count {
                    let raw = TDMSLoad.uint64(source, i * stride)
                    target[i] = Double(bitPattern: slot.bigEndian ? raw.bigEndian : raw.littleEndian)
                }
            }

        case TDMSFormat.tFloat32, TDMSFormat.tFloat32Unit:
            #if canImport(Accelerate)
            if contiguous && !slot.bigEndian {
                var singles = [Float](repeating: 0, count: count)
                singles.withUnsafeMutableBufferPointer { buffer in
                    _ = memcpy(buffer.baseAddress!, source, count * 4)
                }
                vDSP_vspdp(singles, 1, target, 1, vDSP_Length(count))
            } else {
                for i in 0..<count {
                    let raw = TDMSLoad.uint32(source, i * stride)
                    target[i] = Double(Float(bitPattern: slot.bigEndian ? raw.bigEndian : raw.littleEndian))
                }
            }
            #else
            for i in 0..<count {
                let raw = TDMSLoad.uint32(source, i * stride)
                target[i] = Double(Float(bitPattern: slot.bigEndian ? raw.bigEndian : raw.littleEndian))
            }
            #endif

        case TDMSFormat.tInt8:
            for i in 0..<count {
                target[i] = Double(Int8(bitPattern: source.load(fromByteOffset: i * stride, as: UInt8.self)))
            }
        case TDMSFormat.tUInt8:
            for i in 0..<count {
                target[i] = Double(source.load(fromByteOffset: i * stride, as: UInt8.self))
            }
        case TDMSFormat.tBoolean:
            for i in 0..<count {
                target[i] = source.load(fromByteOffset: i * stride, as: UInt8.self) != 0 ? 1 : 0
            }
        case TDMSFormat.tInt16:
            for i in 0..<count {
                let raw = TDMSLoad.uint16(source, i * stride)
                target[i] = Double(Int16(bitPattern: slot.bigEndian ? raw.bigEndian : raw.littleEndian))
            }
        case TDMSFormat.tUInt16:
            for i in 0..<count {
                let raw = TDMSLoad.uint16(source, i * stride)
                target[i] = Double(slot.bigEndian ? raw.bigEndian : raw.littleEndian)
            }
        case TDMSFormat.tInt32:
            for i in 0..<count {
                let raw = TDMSLoad.uint32(source, i * stride)
                target[i] = Double(Int32(bitPattern: slot.bigEndian ? raw.bigEndian : raw.littleEndian))
            }
        case TDMSFormat.tUInt32:
            for i in 0..<count {
                let raw = TDMSLoad.uint32(source, i * stride)
                target[i] = Double(slot.bigEndian ? raw.bigEndian : raw.littleEndian)
            }
        case TDMSFormat.tInt64:
            for i in 0..<count {
                let raw = TDMSLoad.uint64(source, i * stride)
                target[i] = Double(Int64(bitPattern: slot.bigEndian ? raw.bigEndian : raw.littleEndian))
            }
        case TDMSFormat.tUInt64:
            for i in 0..<count {
                let raw = TDMSLoad.uint64(source, i * stride)
                target[i] = Double(slot.bigEndian ? raw.bigEndian : raw.littleEndian)
            }
        case TDMSFormat.tTimestamp:
            for i in 0..<count {
                let rawFraction = TDMSLoad.uint64(source, i * stride)
                let rawSeconds = TDMSLoad.uint64(source, i * stride + 8)
                let fraction = slot.bigEndian ? rawFraction.bigEndian : rawFraction.littleEndian
                let seconds = Int64(bitPattern: slot.bigEndian ? rawSeconds.bigEndian : rawSeconds.littleEndian)
                target[i] = TDMSTimestamp.unixSeconds(seconds: seconds, fraction: fraction)
                strings.append(TDMSTimestamp.format(seconds: seconds, fraction: fraction))
            }
        case TDMSFormat.tComplex64:
            for i in 0..<count {                        // real part only
                let raw = TDMSLoad.uint32(source, i * stride)
                target[i] = Double(Float(bitPattern: slot.bigEndian ? raw.bigEndian : raw.littleEndian))
            }
        case TDMSFormat.tComplex128:
            for i in 0..<count {                        // real part only
                let raw = TDMSLoad.uint64(source, i * stride)
                target[i] = Double(bitPattern: slot.bigEndian ? raw.bigEndian : raw.littleEndian)
            }
        default:
            for i in 0..<count { target[i] = 0 }
        }

        if slot.isScaled {
            for i in 0..<count {
                target[i] = target[i] * slot.scaleSlope + slot.scaleIntercept
            }
        }

        written += count
    }

    /// A string block is `valuesPerChunk` UInt32 end-offsets followed by the UTF-8 bytes.
    private static func gatherStrings(
        base: UnsafeRawPointer,
        limit: Int,
        slot: TDMSChannelSlot,
        chunkBase: Int,
        low: Int,
        high: Int,
        valuesPerChunk: Int,
        destination: UnsafeMutableBufferPointer<Double>,
        written: inout Int,
        strings: inout [String]
    ) {
        let tableEnd = chunkBase + 4 * valuesPerChunk
        guard chunkBase >= 0, tableEnd <= limit else { return }
        let dataStart = tableEnd

        for i in low..<high {
            let startOffset = i == 0 ? 0 : Int(endian(TDMSLoad.uint32(base, chunkBase + 4 * (i - 1)), slot.bigEndian))
            let endOffset = Int(endian(TDMSLoad.uint32(base, chunkBase + 4 * i), slot.bigEndian))
            guard startOffset >= 0, endOffset >= startOffset, dataStart + endOffset <= limit else {
                strings.append("")
                destination[written] = 0
                written += 1
                continue
            }
            let buffer = UnsafeRawBufferPointer(start: base + dataStart + startOffset,
                                                count: endOffset - startOffset)
            strings.append(String(decoding: buffer, as: UTF8.self))
            destination[written] = 0
            written += 1
        }
    }

    @inline(__always)
    private static func endian(_ value: UInt32, _ bigEndian: Bool) -> UInt32 {
        bigEndian ? value.bigEndian : value.littleEndian
    }

    // MARK: model mapping

    private static func mapProperties(_ dictionary: [String: String]) -> [TDMSProperty] {
        dictionary
            .map { TDMSProperty(id: UUID(), name: $0.key, value: $0.value) }
            .sorted { $0.name.lowercased() < $1.name.lowercased() }
    }

    private static func mapDataType(_ type: UInt32) -> TDMSDataType {
        switch type {
        case TDMSFormat.tInt8: return .int8
        case TDMSFormat.tInt16: return .int16
        case TDMSFormat.tInt32: return .int32
        case TDMSFormat.tInt64: return .int64
        case TDMSFormat.tUInt8: return .uint8
        case TDMSFormat.tUInt16: return .uint16
        case TDMSFormat.tUInt32: return .uint32
        case TDMSFormat.tUInt64: return .uint64
        case TDMSFormat.tFloat32, TDMSFormat.tFloat32Unit: return .float32
        case TDMSFormat.tFloat64, TDMSFormat.tFloat64Unit: return .float64
        case TDMSFormat.tExtended, TDMSFormat.tExtendedUnit: return .float64
        case TDMSFormat.tString: return .string
        case TDMSFormat.tBoolean: return .boolean
        case TDMSFormat.tTimestamp: return .timestamp
        default: return .unknown
        }
    }

    private static func resolvedUnit(from properties: [String: String]) -> String? {
        for key in ["unit_string", "Units", "units", "Unit", "unit"] {
            if let value = properties[key], !value.isEmpty {
                return value
            }
        }
        return nil
    }

    private static func extractSampleRate(from properties: [String: String]) -> Double? {
        if let increment = properties["wf_increment"].flatMap(Double.init), increment != 0 {
            return 1.0 / increment
        }
        for key in ["SampleRate", "sample_rate", "sampling_rate", "SamplingRate"] {
            if let rate = properties[key].flatMap(Double.init) {
                return rate
            }
        }
        return nil
    }

    private static func makeTimes(for channelID: UUID, startIndex: Int, sampleCount: Int, in file: TDMSFile) -> [Double]? {
        guard sampleCount > 0 else { return nil }
        guard let channel = file.groups.flatMap({ $0.channels }).first(where: { $0.id == channelID }),
              let sampleRate = channel.sampleRate, sampleRate > 0 else {
            return nil
        }
        let interval = 1.0 / sampleRate
        return (0..<sampleCount).map { Double(startIndex + $0) * interval }
    }

    // MARK: queue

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
