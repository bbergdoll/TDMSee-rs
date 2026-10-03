import SwiftUI

struct TDMSidebarView: View {
    @ObservedObject var viewModel: TDMSViewModel
    /// Tracks groups the user has *explicitly collapsed*. All other groups are expanded
    /// by default, so new files don't require any extra state initialisation — a new
    /// group's UUID is simply absent from this set and therefore shown expanded.
    @State private var collapsedGroupIDs: Set<UUID> = []

    var body: some View {
        // The header sits outside the List on purpose. As a row it scrolled away with
        // everything else, and because a List extends its scroll view up into the
        // title-bar area, channel rows ran into the top edge of the window and collided
        // with the traffic lights. Outside the List it stays put and gives the rows a
        // boundary to stop at.
        VStack(spacing: 0) {
            if viewModel.tdmsFile != nil {
                channelsHeader
                Divider()
            }

            List {
                sidebarContent
            }
            .listStyle(.sidebar)

            if viewModel.tdmsFile != nil {
                Divider()
                selectionFooter
            }
        }
        .onChange(of: viewModel.tdmsFile?.id) {
            // When a new file loads, clear any collapse state so all groups start open.
            collapsedGroupIDs.removeAll()
        }
    }

    /// Pinned above the channel list: the section title and the bulk selection buttons.
    private var channelsHeader: some View {
#if os(iOS)
        // iPad: a proper section title and touch-sized Liquid Glass buttons. The macOS
        // header stays compact because the sidebar there is dense and pointer-driven.
        VStack(alignment: .leading, spacing: 10) {
            Text("Channels")
                .font(.title2.bold())

            GlassEffectContainer(spacing: 8) {
                HStack(spacing: 8) {
                    Button("Select All") { viewModel.selectAllChannels() }
                    Button("Deselect All") { viewModel.deselectAllChannels() }
                }
                .buttonStyle(.glass)
                .controlSize(.regular)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 16)
        .padding(.top, 8)
        .padding(.bottom, 10)
#else
        VStack(alignment: .leading, spacing: 4) {
            Text("Channels")
                .font(.headline)
                .foregroundStyle(.secondary)

            HStack {
                Button("Select All") { viewModel.selectAllChannels() }
                Button("Deselect All") { viewModel.deselectAllChannels() }
            }
            .font(.caption)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 12)
        .padding(.top, 6)
        .padding(.bottom, 8)
#endif
    }

    /// Pinned below the channel list. As a trailing section it sat past 198 rows of
    /// channels, so the one thing it reports — how many are selected — was only visible
    /// to someone who had already scrolled to the end.
    private var selectionFooter: some View {
        Text(viewModel.selectionCountText)
            .font(.caption)
            .foregroundStyle(.secondary)
            .lineLimit(1)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
    }

    @ViewBuilder
    private var sidebarContent: some View {
        if let file = viewModel.tdmsFile {
            Section {
                ForEach(file.groups) { group in
                    if viewModel.hasVisibleChannels(in: group) {
                        VStack(alignment: .leading, spacing: 4) {
                            Button {
                                toggleGroup(group.id)
                            } label: {
                                HStack(spacing: 8) {
                                    Image(systemName: collapsedGroupIDs.contains(group.id) ? "chevron.right" : "chevron.down")
                                        .font(.caption.weight(.semibold))
                                        .foregroundStyle(.secondary)
                                    Text(group.name)
                                        .font(.body)
                                        .lineLimit(1)
                                        .truncationMode(.tail)
                                    Spacer(minLength: 4)
                                    Text("\(group.channels.count)")
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)

                            if !collapsedGroupIDs.contains(group.id) {
                                ForEach(viewModel.filteredChannels(in: group)) { channel in
                                    TDMSChannelRow(
                                        channel: channel,
                                        isSelected: viewModel.selectedChannelIDs.contains(channel.id)
                                    ) {
                                        viewModel.toggleChannelSelection(channel)
                                    }
                                    .padding(.leading, 18)
                                }
                            }
                        }
                    }
                }
            }
        } else {
            VStack(alignment: .leading, spacing: 8) {
                Text("Open a TDMS file")
                    .font(.headline)
                Text("Use the toolbar to select a .tdms file and inspect channels.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            .padding(.vertical, 8)
        }
    }

    private func toggleGroup(_ id: UUID) {
        if collapsedGroupIDs.contains(id) {
            collapsedGroupIDs.remove(id)
        } else {
            collapsedGroupIDs.insert(id)
        }
    }

}

struct TDMSChannelRow: View {
    let channel: TDMSChannel
    let isSelected: Bool
    let onToggle: () -> Void

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: isSelected ? "checkmark.circle.fill" : "circle")
                .foregroundStyle(isSelected ? channel.color : .secondary)

            VStack(alignment: .leading, spacing: 2) {
                Text(channel.name)
                    .font(.body)
                    .lineLimit(1)
                    .truncationMode(.tail)
                Text("\(channel.dataType.rawValue) • \(channel.dataCountIsEstimated ? "~" : "")\(channel.dataCount.formatted()) pts")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            // Take the space that is going spare, and give it up first when there is none
            // — otherwise a long channel name pushes the row wider than its pane.
            .frame(maxWidth: .infinity, alignment: .leading)
            .layoutPriority(1)

            if let unit = channel.unit {
                Text(unit)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .layoutPriority(0)
            }
        }
        .contentShape(Rectangle())
        .onTapGesture(perform: onToggle)
    }
}
