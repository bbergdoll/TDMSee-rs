import SwiftUI

struct TDMSDetailView: View {
    @ObservedObject var viewModel: TDMSViewModel

    var body: some View {
        VStack(spacing: 0) {
            if viewModel.tdmsFile != nil {
                TDMSAnalysisTabsView(viewModel: viewModel)
                Divider()
            }

            // The data fills whatever is left between the tabs and the window bar. It
            // claims the space even while loading, so the bar below stays pinned to the
            // bottom edge instead of sliding up under a half-drawn table.
            Group {
                if viewModel.tdmsFile == nil && !viewModel.isOpeningFile {
                    ContentUnavailableView {
                        Label("No File Loaded", systemImage: "doc.text")
                    } description: {
                        Text("Select a TDMS file to begin.")
                    } actions: {
                        Button("Open File…") {
                            viewModel.showFileImporter = true
                        }
                        .buttonStyle(.borderedProminent)
                    }
                } else if viewModel.selectedChannelIDs.isEmpty && !viewModel.isOpeningFile {
                    ContentUnavailableView("No Channels Selected", systemImage: "waveform", description: Text("Select one or more channels to view data."))
                } else if viewModel.filteredSelectedChannels.isEmpty && !viewModel.isOpeningFile {
                    ContentUnavailableView("No Channels Match Filter", systemImage: "line.3.horizontal.decrease.circle", description: Text("Adjust the channel filter to show selected channels."))
                } else if !viewModel.isOpeningFile {
                    switch viewModel.viewMode {
                    case .table:
                        TDMSTableView(viewModel: viewModel)
                    case .graph:
                        TDMSChartView(viewModel: viewModel)
                    }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)

            // Start, length and scrubber live at the bottom, next to the data they
            // scroll rather than above the tab bar.
            if viewModel.tdmsFile != nil {
                Divider()
                TDMSReadWindowBar(viewModel: viewModel)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
    }
}

// MARK: - Read Window Bar

/// Controls which slice of channel data is loaded.
///
/// The scrubber shows the window drawn to scale against the whole channel, so its width
/// is the share of the file being read and its position is where that slice sits. The
/// fields below it are for exact values, and the size menu is there so moving from
/// 100,000 points to 1,000 is one click rather than a retype.
///
/// Nothing re-reads while you type or drag: a read only fires when a drag ends, a preset
/// is chosen, or Return is pressed in a field.
struct TDMSReadWindowBar: View {
    @ObservedObject var viewModel: TDMSViewModel

    // Local drafts so editing and dragging don't trigger a reload mid-gesture.
    @State private var startText: String = "0"
    @State private var countText: String = "100000"
    @State private var draftStart: Int = 0

    private enum WindowField: Hashable { case start, points }
    @FocusState private var focusedField: WindowField?

    private static let sizePresets = [1_000, 10_000, 100_000, 1_000_000]

    /// The largest sample count among the selected channels; the scrubber's full extent.
    private var maxSamples: Int {
        viewModel.maxSelectedSamples
    }

    /// True while background indexing is still running, so the total is extrapolated.
    private var totalIsEstimated: Bool {
        viewModel.selectedChannels.contains { $0.dataCountIsEstimated }
    }

    private var hasData: Bool { maxSamples > 0 }

    var body: some View {
        VStack(spacing: 6) {
            // ── Scrubber ─────────────────────────────────────────────────
            HStack(spacing: 8) {
                Button {
                    viewModel.jumpToStart()
                } label: {
                    Image(systemName: "backward.end.fill")
                }
                .help("Jump to the start of the channel")
                .disabled(!hasData || viewModel.isLoading || viewModel.readStartIndex == 0)

                TDMSWindowScrubber(
                    total: maxSamples,
                    count: max(1, viewModel.readPointCount),
                    start: $draftStart,
                    isEnabled: hasData && !viewModel.isLoading
                ) {
                    viewModel.readStartIndex = draftStart
                    viewModel.applyReadWindow()
                }

                Button {
                    viewModel.jumpToEnd()
                } label: {
                    Image(systemName: "forward.end.fill")
                }
                .help("Jump to the end of the channel")
                .disabled(!hasData || viewModel.isLoading || !viewModel.canNavigateForward)
            }
            .buttonStyle(.borderless)
            .controlSize(.small)

            // ── Numbers and size ─────────────────────────────────────────
            // A narrow content column (e.g. iPad portrait with both the sidebar and the
            // inspector open) cannot hold every control on one line — without this the
            // labels wrap and the Apply button stacks its letters vertically. ViewThatFits
            // keeps the single row where it fits and drops to two rows where it does not.
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 10) {
                    windowFields
                    applyButton
                    chunkNavigation
                    Spacer(minLength: 8)
                    windowSummaryText
                }

                VStack(spacing: 6) {
                    HStack(spacing: 10) {
                        windowFields
                        Spacer(minLength: 0)
                    }
                    HStack(spacing: 10) {
                        applyButton
                        chunkNavigation
                        Spacer(minLength: 8)
                        windowSummaryText
                    }
                }
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 7)
        .glassEffect(in: Rectangle())
        // Keep the drafts in sync when the view model changes underneath us (file open,
        // chunk navigation, or background indexing revising the totals).
        .onAppear { syncFromViewModel() }
        .onChange(of: viewModel.readStartIndex) { syncFromViewModel() }
        .onChange(of: viewModel.readPointCount) { syncFromViewModel() }
        // Dragging the scrubber moves the draft start; keep the field showing it so the
        // two never disagree mid-gesture.
        .onChange(of: draftStart) { startText = "\(draftStart)" }
        // Clicking or tabbing out of a field should apply what was typed rather than
        // silently discard it.
        .onChange(of: focusedField) { previous, current in
            if previous != nil, current != previous { commitWindow() }
        }
    }

    /// Start / Points fields and the size-preset menu, grouped so the responsive layout
    /// can move them as a unit.
    private var windowFields: some View {
        HStack(spacing: 10) {
            Text("Start")
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize()

            TextField("0", text: $startText)
                .textFieldStyle(.roundedBorder)
                .frame(width: 100)
#if os(macOS)
                .multilineTextAlignment(.trailing)
#endif
                .focused($focusedField, equals: .start)
                .onSubmit { commitWindow() }

            Text("Points")
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize()

            TextField("100000", text: $countText)
                .textFieldStyle(.roundedBorder)
                .frame(width: 90)
#if os(macOS)
                .multilineTextAlignment(.trailing)
#endif
                .focused($focusedField, equals: .points)
                .onSubmit { commitWindow() }

            // One click from 100,000 points to 1,000 — the point of the menu.
            Menu {
                ForEach(Self.sizePresets, id: \.self) { preset in
                    Button(preset.formatted()) { viewModel.setPointCount(preset) }
                }
                Divider()
                Button("All samples") { viewModel.setPointCount(max(1, maxSamples)) }
                    .disabled(!hasData)
            } label: {
                Image(systemName: "chevron.up.chevron.down")
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .help("Common window sizes")
        }
    }

    /// Typed edits also apply on Return and on focus loss, but the button is always here
    /// so there is a visible, obvious way to commit one.
    private var applyButton: some View {
        Button("Apply") { commitWindow() }
            // Clear Liquid Glass on both platforms. .glassProminent fills the capsule with
            // solid tint and reads as an ordinary blue button; here only the label carries
            // the accent colour, so Apply still stands out as the primary action while the
            // capsule stays visibly glass.
            .buttonStyle(.glass)
            .tint(.accentColor)
            .controlSize(.small)
            .fixedSize()
            .keyboardShortcut(.return, modifiers: [.command])
    }

    /// Prev / Next chunk navigation.
    private var chunkNavigation: some View {
        HStack(spacing: 0) {
            Button {
                viewModel.navigateBack()
            } label: {
                Image(systemName: "chevron.left")
            }
            .help("Previous chunk (⌘[)")
            .disabled(!viewModel.canNavigateBack || viewModel.isLoading)
            .keyboardShortcut("[", modifiers: .command)

            Button {
                viewModel.navigateForward()
            } label: {
                Image(systemName: "chevron.right")
            }
            .help("Next chunk (⌘])")
            .disabled(!viewModel.canNavigateForward || viewModel.isLoading)
            .keyboardShortcut("]", modifiers: .command)
        }
        .buttonStyle(.bordered)
        .controlSize(.small)
        .fixedSize()
    }

    @ViewBuilder
    private var windowSummaryText: some View {
        if hasData {
            Text(windowSummary)
                .font(.caption)
                .foregroundStyle(.secondary)
                .lineLimit(1)
                .monospacedDigit()
                .help(totalIsEstimated
                      ? "The total is still an estimate while the file finishes indexing."
                      : "Samples covered by the current read window")
        }
    }

    /// "1–100,000 of 789,359,000 · 12.7% in, 0.01% of channel"
    private var windowSummary: String {
        let total = maxSamples
        guard total > 0 else { return "" }
        let count = max(1, viewModel.readPointCount)
        let first = min(draftStart, max(0, total - count))
        let last = min(total, first + count)
        let share = Double(min(count, total)) / Double(total) * 100
        let position = total > count ? Double(first) / Double(total - count) * 100 : 0
        return "\((first + 1).formatted())–\(last.formatted()) of \(totalIsEstimated ? "~" : "")\(total.formatted())"
            + " · \(format(percent: position)) in, \(format(percent: share)) of channel"
    }

    private func format(percent: Double) -> String {
        if percent > 0, percent < 0.01 { return "<0.01%" }
        let digits = percent < 1 ? 2 : (percent < 10 ? 1 : 0)
        return percent.formatted(.number.precision(.fractionLength(digits))) + "%"
    }

    /// Parses the draft strings, clamps them, writes back to the view model, and reloads.
    ///
    /// Committing an unchanged window is a no-op: this runs on focus loss too, and
    /// clicking Apply drops focus, so without this guard tabbing through a field or
    /// pressing the button would re-read the channel for nothing.
    private func commitWindow() {
        let newStart = max(0, Int(startText.filter(\.isNumber)) ?? viewModel.readStartIndex)
        let newCount = max(1, Int(countText.filter(\.isNumber)) ?? viewModel.readPointCount)
        guard newStart != viewModel.readStartIndex || newCount != viewModel.readPointCount else {
            syncFromViewModel()
            return
        }
        viewModel.readStartIndex = newStart
        viewModel.readPointCount = newCount
        viewModel.applyReadWindow()
        syncFromViewModel()
    }

    /// Pulls current view-model values into the local drafts.
    private func syncFromViewModel() {
        startText = "\(viewModel.readStartIndex)"
        countText = "\(viewModel.readPointCount)"
        draftStart = viewModel.readStartIndex
    }
}

struct TDMSAnalysisTabsView: View {
    @ObservedObject var viewModel: TDMSViewModel
    @State private var renamingTabID: UUID?
    @State private var draftTabTitle = ""

    var body: some View {
        HStack(spacing: 8) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(viewModel.analysisTabs) { tab in
                        HStack(spacing: 6) {
                            if renamingTabID == tab.id {
                                TextField("Tab Name", text: $draftTabTitle, onCommit: {
                                    commitTabRename(tab.id)
                                })
                                .textFieldStyle(.roundedBorder)
                                .frame(minWidth: 100, maxWidth: 180)
#if os(macOS)
                                .onExitCommand {
                                    cancelTabRename()
                                }
#endif
                            } else {
                                Button {
                                    viewModel.activateTab(id: tab.id)
                                } label: {
                                    Text(tab.title)
                                        .font(.caption.weight(.semibold))
                                        .padding(.horizontal, 10)
                                        .padding(.vertical, 6)
                                }
                                .buttonStyle(.plain)
                                .glassEffect(
                                    .regular.tint(tab.id == viewModel.activeTabID ? Color.accentColor.opacity(0.35) : .clear).interactive(),
                                    in: Capsule()
                                )
                                // Double-click mirrors desktop tab rename behavior.
                                .onTapGesture(count: 2) {
                                    startTabRename(tab)
                                }
                                .contextMenu {
                                    Button("Rename Tab") {
                                        startTabRename(tab)
                                    }
                                }
                            }

                            if viewModel.analysisTabs.count > 1 {
                                Button {
                                    viewModel.closeTab(id: tab.id)
                                } label: {
                                    Image(systemName: "xmark.circle.fill")
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                                .buttonStyle(.plain)
                            }
                        }
                    }
                }
            }

            Button {
                viewModel.addAnalysisTab()
            } label: {
                Image(systemName: "plus")
            }
            .buttonStyle(.borderless)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        .glassEffect(in: Rectangle())
    }

    /// Enters inline rename mode for the selected tab.
    private func startTabRename(_ tab: TDMSAnalysisTab) {
        renamingTabID = tab.id
        draftTabTitle = tab.title
    }

    /// Commits inline rename text into the view model.
    private func commitTabRename(_ id: UUID) {
        viewModel.renameTab(id: id, title: draftTabTitle)
        renamingTabID = nil
    }

    /// Cancels inline rename mode without applying changes.
    private func cancelTabRename() {
        renamingTabID = nil
    }
}
