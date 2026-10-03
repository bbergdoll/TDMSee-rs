//
//  TDMSRecentFiles.swift
//  TDMSee
//

import Foundation

/// A file the user opened before.
///
/// The bookmark is the part that matters: TDMSee is sandboxed, so a bare path saved from
/// a previous launch carries no permission to read that file. A security-scoped bookmark
/// preserves the access the user granted when they picked the file, across relaunches.
struct TDMSRecentFile: Identifiable, Hashable, Codable {
    var id: String { path }
    let path: String
    let name: String
    let bookmark: Data

    /// Shown in the menu; the folder helps when two files share a name.
    var menuTitle: String { name }
    var subtitle: String { (path as NSString).deletingLastPathComponent }
}

enum TDMSRecentFilesStore {
    static let limit = 5
    private static let defaultsKey = "com.tdmsee.recentFiles"

    static func load() -> [TDMSRecentFile] {
        guard let data = UserDefaults.standard.data(forKey: defaultsKey),
              let files = try? JSONDecoder().decode([TDMSRecentFile].self, from: data) else {
            return []
        }
        return Array(files.prefix(limit))
    }

    static func save(_ files: [TDMSRecentFile]) {
        guard let data = try? JSONEncoder().encode(Array(files.prefix(limit))) else { return }
        UserDefaults.standard.set(data, forKey: defaultsKey)
    }

    /// Builds an entry for a file the user just opened. Returns nil when no bookmark can
    /// be made, rather than remembering an entry that would fail to reopen.
    static func makeEntry(for url: URL) -> TDMSRecentFile? {
        guard let bookmark = bookmarkData(for: url) else { return nil }
        return TDMSRecentFile(path: url.path, name: url.lastPathComponent, bookmark: bookmark)
    }

    /// Adds an entry to the front, removing any earlier appearance of the same file.
    static func adding(_ entry: TDMSRecentFile, to files: [TDMSRecentFile]) -> [TDMSRecentFile] {
        var updated = files.filter { $0.path != entry.path }
        updated.insert(entry, at: 0)
        return Array(updated.prefix(limit))
    }

    /// Resolves a remembered file back to a usable URL. The caller is responsible for
    /// `startAccessingSecurityScopedResource()` — the view model already does that for
    /// every file it opens.
    ///
    /// Returns nil when the file has moved or been deleted, which is the signal to drop
    /// it from the list.
    static func resolve(_ file: TDMSRecentFile) -> URL? {
        var isStale = false
        let url: URL?
#if os(macOS)
        url = try? URL(resolvingBookmarkData: file.bookmark,
                       options: [.withSecurityScope],
                       relativeTo: nil,
                       bookmarkDataIsStale: &isStale)
#else
        url = try? URL(resolvingBookmarkData: file.bookmark,
                       options: [],
                       relativeTo: nil,
                       bookmarkDataIsStale: &isStale)
#endif
        guard let resolved = url, FileManager.default.fileExists(atPath: resolved.path) else {
            return nil
        }
        return resolved
    }

    /// True when the bookmark needs rebuilding (the file moved but was still found).
    static func refreshedEntry(for file: TDMSRecentFile, resolvedTo url: URL) -> TDMSRecentFile? {
        guard url.path != file.path else { return nil }
        return makeEntry(for: url)
    }

    private static func bookmarkData(for url: URL) -> Data? {
#if os(macOS)
        return try? url.bookmarkData(options: [.withSecurityScope],
                                     includingResourceValuesForKeys: nil,
                                     relativeTo: nil)
#else
        return try? url.bookmarkData(options: [],
                                     includingResourceValuesForKeys: nil,
                                     relativeTo: nil)
#endif
    }
}
