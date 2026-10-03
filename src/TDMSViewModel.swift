import Foundation
import Combine
import SwiftUI

struct TDMSAnalysisTab: Identifiable, Hashable {
    let id: UUID
    var title: String
    var selectedChannelIDs: Set<UUID>
    var viewMode: TDMSViewMode
}

@MainActor
final class TDMSViewModel: ObservableObject {
    @Published var tdmsFile: TDMSFile?
    @Published var selectedChannelIDs: Set<UUID> = [] {
        didSet { updateActiveTabStateIfNeeded() }
    }
    @Published var channelData: [UUID: TDMSChannelData] = [:]
    @Published var isLoading = false
    /// True only while a file is being opened, as opposed to a channel read. The detail
    /// view keeps showing the table during a channel read rather than blanking out.
    @Published private(set) var isOpeningFile = false
    /// Whether the toolbar should show progress at all. See `beginDelayedLoadIndicator`.
    @Published private(set) var showsLoadIndicator = false
    @Published var progress: Double = 0
    @Published var loadingStatus: String = ""
    @Published var error: TDMSReaderError?
    @Published var viewMode: TDMSViewMode = .table {
        didSet { updateActiveTabStateIfNeeded() }
    }
    @Published var searchText = ""
    @Published var isExporterPresented = false
    @Published var exportDocument: CSVDocument?
    @Published var showFileImporter = false
    @Published var analysisTabs: [TDMSAnalysisTab]
    @Published var activeTabID: UUID
    /// The last few files opened, newest first. Backed by security-scoped bookmarks so
    /// they survive relaunch under the sandbox.
    @Published private(set) var recentFiles: [TDMSRecentFile] = TDMSRecentFilesStore.load()
    @Published var readStartIndex: Int = 0
    @Published var readPointCount: Int = 100_000

    private let reader: TDMSReader
    private var indexTask: Task<Void, Never>?
    private var loadIndicatorTask: Task<Void, Never>?

    /// How long a read must run before it is worth telling the user about.
    private static let loadIndicatorDelay = Duration.milliseconds(250)
    private var securityScopedURL: URL?
    private var hasSecurityScopedAccess = false
    private var isRestoringTabState = false
    private var activeReadWindowStart = 0
    private var activeReadWindowCount = 100_000

    /// Creates the view model with one empty analysis tab.
    init(reader: TDMSReader) {
        let initialTab = TDMSAnalysisTab(id: UUID(), title: "Tab 1", selectedChannelIDs: [], viewMode: .table)
        self.reader = reader
        self.analysisTabs = [initialTab]
        self.activeTabID = initialTab.id
    }

    deinit {
        indexTask?.cancel()
        if hasSecurityScopedAccess {
            securityScopedURL?.stopAccessingSecurityScopedResource()
        }
    }

    var selectedChannels: [TDMSChannel] {
        guard let file = tdmsFile else { return [] }
        return file.groups.flatMap { $0.channels }.filter { selectedChannelIDs.contains($0.id) }
    }

    var filteredSelectedChannels: [TDMSChannel] {
        selectedChannels.filter(matchesChannelFilter(_:))
    }

    /// The group a channel belongs to. Channel names are only unique within a group,
    /// so anything that identifies a channel to the user needs this to disambiguate.
    func groupName(forChannelID id: UUID) -> String? {
        guard let file = tdmsFile else { return nil }
        for group in file.groups where group.channels.contains(where: { $0.id == id }) {
            return group.name
        }
        return nil
    }

    var selectionCountText: String {
        "\(selectedChannelIDs.count) selected"
    }

    /// Adds a new empty analysis tab and activates it.
    func addAnalysisTab() {
        let next = analysisTabs.count + 1
        let tab = TDMSAnalysisTab(id: UUID(), title: "Tab \(next)", selectedChannelIDs: [], viewMode: .table)
        analysisTabs.append(tab)
        activateTab(id: tab.id)
    }

    /// Closes the requested tab and keeps at least one tab alive.
    func closeTab(id: UUID) {
        guard analysisTabs.count > 1 else { return }
        guard let index = analysisTabs.firstIndex(where: { $0.id == id }) else { return }
        analysisTabs.remove(at: index)
        if activeTabID == id {
            let nextIndex = min(index, analysisTabs.count - 1)
            activateTab(id: analysisTabs[nextIndex].id)
        } else {
            updateActiveTabState()
        }
    }

    /// Activates a tab and restores its persisted channel selection + view mode.
    func activateTab(id: UUID) {
        guard let tab = analysisTabs.first(where: { $0.id == id }) else { return }
        // Prevent didSet side effects while restoring state from a saved tab.
        isRestoringTabState = true
        activeTabID = id
        selectedChannelIDs = tab.selectedChannelIDs
        viewMode = tab.viewMode
        isRestoringTabState = false
        Task { await loadSelectedChannelData() }
    }

    /// Renames a tab if the provided title is non-empty after trimming.
    func renameTab(id: UUID, title: String) {
        guard let index = analysisTabs.firstIndex(where: { $0.id == id }) else { return }
        let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        if analysisTabs[index].title != trimmed {
            analysisTabs[index].title = trimmed
        }
    }

    /// Returns channels in a group that match the active wildcard/text filter.
    func filteredChannels(in group: TDMSGroup) -> [TDMSChannel] {
        group.channels.filter(matchesChannelFilter(_:))
    }

    /// Returns true when a group has at least one channel visible under the current filter.
    func hasVisibleChannels(in group: TDMSGroup) -> Bool {
        !filteredChannels(in: group).isEmpty
    }

    /// Matches a channel name against plain text or wildcard pattern input.
    func matchesChannelFilter(_ channel: TDMSChannel) -> Bool {
        let pattern = searchText.trimmingCharacters(in: .whitespacesAndNewlines)
        if pattern.isEmpty { return true }

        if pattern.contains("*") || pattern.contains("?") {
            let regexPattern = wildcardToRegex(pattern)
            return channel.name.range(of: regexPattern, options: [.regularExpression, .caseInsensitive]) != nil
        }

        return channel.name.localizedCaseInsensitiveContains(pattern)
    }

    /// Starts async file loading from a synchronous UI action.
    func openFile(url: URL) {
        Task {
            await loadFile(url: url)
        }
    }

    /// Opens a file from the Open Recent menu.
    ///
    /// A remembered file can have moved or been deleted since; rather than failing with
    /// a permissions error, drop it from the list and say so.
    func openRecent(_ file: TDMSRecentFile) {
        guard let url = TDMSRecentFilesStore.resolve(file) else {
            removeRecent(file)
            error = .ioFailure("\(file.name) could not be found. It may have been moved or deleted.")
            return
        }
        // The bookmark can resolve to a new location if the file moved; remember that one.
        if let refreshed = TDMSRecentFilesStore.refreshedEntry(for: file, resolvedTo: url) {
            recentFiles = TDMSRecentFilesStore.adding(refreshed, to: recentFiles.filter { $0.path != file.path })
            TDMSRecentFilesStore.save(recentFiles)
        }
        openFile(url: url)
    }

    /// Empties the Open Recent menu.
    func clearRecentFiles() {
        recentFiles = []
        TDMSRecentFilesStore.save(recentFiles)
    }

    private func removeRecent(_ file: TDMSRecentFile) {
        recentFiles.removeAll { $0.path == file.path }
        TDMSRecentFilesStore.save(recentFiles)
    }

    /// Records a successfully opened file at the top of the recent list.
    private func rememberRecent(url: URL) {
        guard let entry = TDMSRecentFilesStore.makeEntry(for: url) else { return }
        recentFiles = TDMSRecentFilesStore.adding(entry, to: recentFiles)
        TDMSRecentFilesStore.save(recentFiles)
    }

    /// Loads file metadata, resets tab state, and prepares selected channel data.
    func loadFile(url: URL) async {
        isLoading = true
        isOpeningFile = true
        // Opening is never instant, so there is no flash to avoid here.
        showsLoadIndicator = true
        loadingStatus = "Reading file…"
        progress = 0
        error = nil
        selectedChannelIDs.removeAll()
        channelData.removeAll()
        // A filter left over from the previous file would silently hide channels in this
        // one, and the count in the sidebar header would not match what is listed.
        searchText = ""
        activeReadWindowStart = max(0, readStartIndex)
        activeReadWindowCount = max(1, readPointCount)
        resetTabs()

        do {
            beginSecurityScopedAccess(for: url)
            // The index pass reports the fraction of the file walked, so the bar
            // advances during metadata parsing instead of spinning. That is the whole
            // wait on a multi-GB log, and the reader throttles these to ~100 calls.
            let file = try await reader.readMetadata(url: url) { [weak self] fraction in
                Task { @MainActor in
                    self?.progress = fraction
                }
            }
            tdmsFile = file
            // Only after it parsed: a file that failed to open is not worth remembering.
            rememberRecent(url: url)

            // loadSelectedChannelData will see isLoading == true and skip toggling it.
            // It manages progress (0 → 1) across all selected channels.
            await loadSelectedChannelData()
            progress = 1.0

            // Opening only indexes the head of the file, so sample counts start out as
            // estimates. Finish the index in the background and swap in the exact model
            // — identifiers are preserved, so selections and loaded data survive.
            startBackgroundIndexing(for: url)
        } catch let readerError as TDMSReaderError {
            error = readerError
        } catch let otherError {
            error = TDMSReaderError.unknown(otherError.localizedDescription)
        }

        isLoading = false
        isOpeningFile = false
        showsLoadIndicator = false
        loadingStatus = ""
    }

    /// Completes indexing behind the UI and refreshes the model when it lands.
    private func startBackgroundIndexing(for url: URL) {
        indexTask?.cancel()
        indexTask = Task { [weak self] in
            guard let self else { return }
            guard let refreshed = try? await self.reader.finishIndexing(progress: { _ in }) else { return }
            guard !Task.isCancelled, self.tdmsFile?.url == url else { return }
            self.tdmsFile = refreshed
        }
    }

    /// Starts security-scoped access for sandboxed user-selected files.
    private func beginSecurityScopedAccess(for url: URL) {
        if securityScopedURL == url {
            return
        }

        // Release previous bookmark access before opening a different file.
        if hasSecurityScopedAccess {
            securityScopedURL?.stopAccessingSecurityScopedResource()
            hasSecurityScopedAccess = false
        }

        securityScopedURL = url
        hasSecurityScopedAccess = url.startAccessingSecurityScopedResource()
    }

    /// Toggles one channel selection and loads its data on demand.
    func toggleChannelSelection(_ channel: TDMSChannel) {
        if selectedChannelIDs.contains(channel.id) {
            selectedChannelIDs.remove(channel.id)
        } else {
            selectedChannelIDs.insert(channel.id)
        }
        Task {
            await loadSelectedChannelData()
        }
    }

    /// Selects every channel in the loaded file.
    func selectAllChannels() {
        guard let file = tdmsFile else { return }
        selectedChannelIDs = Set(file.groups.flatMap { $0.channels }.map { $0.id })
        Task { await loadSelectedChannelData() }
    }

    /// Clears the current selection and visible data map.
    func deselectAllChannels() {
        selectedChannelIDs.removeAll()
        channelData.removeAll()
    }

    /// The largest total sample count across all selected channels.
    var maxSelectedSamples: Int {
        selectedChannels.map(\.dataCount).max() ?? 0
    }

    /// True when the current window start is past index 0.
    var canNavigateBack: Bool {
        readStartIndex > 0
    }

    /// True when there are samples beyond the end of the current window.
    var canNavigateForward: Bool {
        let total = maxSelectedSamples
        guard total > 0 else { return false }
        return readStartIndex + readPointCount < total
    }

    /// Shifts the read window back by one chunk (clamped to 0).
    func navigateBack() {
        readStartIndex = max(0, readStartIndex - max(1, readPointCount))
        applyReadWindow()
    }

    /// Shifts the read window forward by one chunk.
    func navigateForward() {
        readStartIndex = readStartIndex + max(1, readPointCount)
        applyReadWindow()
    }

    /// Moves the read window to the beginning of the channel.
    func jumpToStart() {
        guard readStartIndex != 0 else { return }
        readStartIndex = 0
        applyReadWindow()
    }

    /// Moves the read window to the last full window of the channel, so looking at the
    /// end of a file doesn't mean paging through everything before it.
    func jumpToEnd() {
        let total = maxSelectedSamples
        guard total > 0 else { return }
        let start = max(0, total - max(1, readPointCount))
        guard start != readStartIndex else { return }
        readStartIndex = start
        applyReadWindow()
    }

    /// Resizes the read window, keeping it inside the channel. Shrinking near the end of
    /// a file leaves the window where it is rather than jumping back to the start.
    func setPointCount(_ count: Int) {
        let newCount = max(1, count)
        guard newCount != readPointCount else { return }
        readPointCount = newCount
        let total = maxSelectedSamples
        if total > 0 {
            readStartIndex = min(readStartIndex, max(0, total - newCount))
        }
        applyReadWindow()
    }

    /// Reloads selected channels using the current start/count read window.
    func applyReadWindow() {
        readStartIndex = max(0, readStartIndex)
        readPointCount = max(1, readPointCount)
        channelData.removeAll()
        Task { await loadSelectedChannelData() }
    }

    /// Loads data for selected channels, using cache hits when available.
    ///
    /// When called standalone (not already inside a `loadFile` operation), this method
    /// sets and clears `isLoading` itself so the UI shows a loading indicator.
    func loadSelectedChannelData() async {
        guard let file = tdmsFile else { return }
        let selectedIDs = selectedChannelIDs
        let startIndex = max(0, readStartIndex)
        let pointCount = max(1, readPointCount)

        if activeReadWindowStart != startIndex || activeReadWindowCount != pointCount {
            channelData.removeAll()
            activeReadWindowStart = startIndex
            activeReadWindowCount = pointCount
        }

        // Only manage isLoading ourselves when we are not already inside loadFile().
        let ownedLoading = !isLoading
        if ownedLoading {
            isLoading = true
            progress = 0
            beginDelayedLoadIndicator()
        }

        // Build a lookup table so we can show the channel name in the status bar.
        let allChannels = file.groups.flatMap { $0.channels }
        let channelByID = Dictionary(uniqueKeysWithValues: allChannels.map { ($0.id, $0) })

        let channelsToLoad = selectedIDs.filter { channelData[$0] == nil }
        let total = channelsToLoad.count

        for (loadedCount, channelID) in channelsToLoad.enumerated() {
            let channelName = channelByID[channelID]?.name ?? "channel"
            let ordinal = loadedCount + 1
            loadingStatus = total > 1
                ? "Loading \"\(channelName)\" (\(ordinal) of \(total))…"
                : "Loading \"\(channelName)\"…"

            do {
                let data = try await reader.readChannelData(
                    file: file,
                    channelID: channelID,
                    startIndex: startIndex,
                    pointCount: pointCount
                ) { [weak self] value in
                    Task { @MainActor in
                        // Scale per-channel progress into a 0–1 slot within [loadedCount, loadedCount+1].
                        guard let self else { return }
                        let base = total > 0 ? Double(loadedCount) / Double(total) : 0
                        let slot = total > 0 ? 1.0 / Double(total) : 1.0
                        self.progress = base + value * slot
                    }
                }
                channelData[channelID] = data
            } catch {
                self.error = (error as? TDMSReaderError) ?? TDMSReaderError.unknown(error.localizedDescription)
            }
        }

        if ownedLoading {
            cancelDelayedLoadIndicator()
            isLoading = false
            loadingStatus = ""
            progress = 0
        }
    }

    /// Holds the toolbar progress back until a read has run long enough to be worth
    /// reporting.
    ///
    /// Selecting a channel with a few thousand points finishes in milliseconds. An
    /// indicator that appears and disappears inside that window reads as a flash rather
    /// than as progress, and the status text changing width jolts the whole toolbar. A
    /// read that outlasts the delay still gets its progress bar.
    private func beginDelayedLoadIndicator() {
        loadIndicatorTask?.cancel()
        loadIndicatorTask = Task { [weak self] in
            try? await Task.sleep(for: Self.loadIndicatorDelay)
            guard !Task.isCancelled, let self, self.isLoading else { return }
            self.showsLoadIndicator = true
        }
    }

    private func cancelDelayedLoadIndicator() {
        loadIndicatorTask?.cancel()
        loadIndicatorTask = nil
        showsLoadIndicator = false
    }

    /// Computes basic descriptive statistics for a numeric channel.
    func statistics(for channelID: UUID) -> TDMSStatistics? {
        guard let data = channelData[channelID], !data.values.isEmpty else { return nil }
        let values = data.values
        let minValue = values.min() ?? 0
        let maxValue = values.max() ?? 0
        let mean = values.reduce(0, +) / Double(values.count)
        let variance = values.reduce(0) { $0 + pow($1 - mean, 2) } / Double(values.count)
        let stdDev = sqrt(variance)
        return TDMSStatistics(min: minValue, max: maxValue, mean: mean, stdDev: stdDev)
    }

    /// Builds the CSV export document from selected channels and loaded samples.
    func makeExportDocument() {
        guard let file = tdmsFile else { return }
        let channels = selectedChannels
        let data = channels.compactMap { channelData[$0.id] }
        exportDocument = CSVDocument(file: file, channels: channels, data: data)
    }

    /// Converts wildcard filter text into a regular-expression pattern.
    private func wildcardToRegex(_ wildcard: String) -> String {
        let escaped = NSRegularExpression.escapedPattern(for: wildcard)
        let wildcardRegex = escaped
            .replacingOccurrences(of: "\\*", with: ".*")
            .replacingOccurrences(of: "\\?", with: ".")
        return "^\(wildcardRegex)$"
    }

    /// Applies tab synchronization unless state is currently being restored.
    private func updateActiveTabStateIfNeeded() {
        guard !isRestoringTabState else { return }
        updateActiveTabState()
    }

    /// Persists current selection/view mode into the active tab model.
    private func updateActiveTabState() {
        guard let index = analysisTabs.firstIndex(where: { $0.id == activeTabID }) else { return }

        // Prepare new tab state without publishing yet
        var tab = analysisTabs[index]
        let tabID = tab.id   // Capture the specific tab's ID for later verification
        var needsUpdate = false

        if tab.selectedChannelIDs != selectedChannelIDs {
            tab.selectedChannelIDs = selectedChannelIDs
            needsUpdate = true
        }
        if tab.viewMode != viewMode {
            tab.viewMode = viewMode
            needsUpdate = true
        }

        // Defer publishing to avoid updating during view update cycle.
        // We capture `tabID` (the tab that was active at the time of this call) so that
        // if resetTabs() runs before the async block executes — replacing the tabs array
        // with a brand-new tab that coincidentally lands at the same index — we do NOT
        // overwrite the new tab with stale data from the old one.
        if needsUpdate {
            let newTab = tab
            let targetIndex = index
            DispatchQueue.main.async { [weak self] in
                guard let self else { return }
                // Guard: the slot must still hold the EXACT same tab we started with.
                if self.analysisTabs.indices.contains(targetIndex),
                   self.analysisTabs[targetIndex].id == tabID,
                   self.activeTabID == tabID {
                    self.analysisTabs[targetIndex] = newTab
                }
            }
        }
    }

    /// Recreates default tab state after opening a new file.
    private func resetTabs() {
        let tab = TDMSAnalysisTab(id: UUID(), title: "Tab 1", selectedChannelIDs: [], viewMode: .table)
        analysisTabs = [tab]
        activeTabID = tab.id
    }
}
