import SwiftUI

struct TDMSTableView: View {
    @ObservedObject var viewModel: TDMSViewModel

    private var rowCount: Int {
        viewModel.filteredSelectedChannels
            .compactMap { channel in
                guard let data = viewModel.channelData[channel.id] else { return nil }
                let stringCount = data.stringValues?.count ?? 0
                return max(data.values.count, stringCount)
            }
            .max() ?? 0
    }

    var body: some View {
        let channels = viewModel.filteredSelectedChannels
        let dataMap = viewModel.channelData

        // Header and rows share ONE horizontal scroll view, so they cannot drift apart:
        // scrolling sideways moves both because they are the same scrolling content.
        // Vertical scrolling happens in the inner scroll view, which keeps the header
        // pinned and the rows lazy.
        //
        // Being inside a scroll view also means the header's fixed-width columns no
        // longer impose their total width on this pane — that demand used to grow by a
        // column per selected channel, and the split view paid for it by squeezing the
        // sidebar past its minimum.
        ScrollView(.horizontal) {
            VStack(alignment: .leading, spacing: 0) {
                TDMSTableHeader(channels: channels, groupNames: groupNames(for: channels))
                    .glassEffect(in: Rectangle())
                Divider()

                // NOTE: Do NOT use LazyVStack(pinnedViews: [.sectionHeaders]).
                // Pinned section headers force SwiftUI to eagerly instantiate every row
                // so it can compute total content height — defeating lazy loading
                // entirely and causing ~3 GB of view state for a 100 k-row table.
                ScrollView(.vertical) {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(0..<rowCount, id: \.self) { index in
                            makeRow(index: index, channels: channels, dataMap: dataMap)
                        }
                    }
                    // `ForEach` over a range is documented as being for *constant* data:
                    // when the row count or the set of columns changes, SwiftUI is free
                    // to keep rows it has already built, which leaves rows from the
                    // previous selection on screen next to rows from the new one.
                    // Re-identifying the list whenever its shape changes forces a clean
                    // rebuild.
                    .id(layoutIdentity(channels: channels, rowCount: rowCount))
                }
                // Anchor short content at the top so a single-row channel doesn't
                // appear at the bottom of the scroll area (macOS NSScrollView default).
                .defaultScrollAnchor(.topLeading)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }

    /// Group name for each column. Channels in different groups often share a name
    /// (VBatt under DUT1 and DUT2), so the header has to say which group each is from.
    private func groupNames(for channels: [TDMSChannel]) -> [UUID: String] {
        var names: [UUID: String] = [:]
        for channel in channels {
            names[channel.id] = viewModel.groupName(forChannelID: channel.id)
        }
        return names
    }

    /// Identifies the *shape* of the table — how many rows, and which columns.
    private func layoutIdentity(channels: [TDMSChannel], rowCount: Int) -> Int {
        var hasher = Hasher()
        hasher.combine(rowCount)
        for channel in channels {
            hasher.combine(channel.id)
        }
        return hasher.finalize()
    }

    private func makeRow(index: Int, channels: [TDMSChannel], dataMap: [UUID: TDMSChannelData]) -> TDMSTableRow {
        let absoluteIndex = viewModel.readStartIndex + index
        var values: [String] = [String(absoluteIndex)]
        values.reserveCapacity(channels.count + 1)
        for channel in channels {
            if let series = dataMap[channel.id] {
                if channel.dataType == .string, let strings = series.stringValues, index < strings.count {
                    values.append(strings[index])
                } else if index < series.values.count {
                    values.append(String(format: "%.6f", series.values[index]))
                } else {
                    values.append("")
                }
            } else {
                values.append("")
            }
        }
        return TDMSTableRow(values: values, channels: channels)
    }
}

struct TDMSTableHeader: View {
    let channels: [TDMSChannel]
    var groupNames: [UUID: String] = [:]

    var body: some View {
        HStack(spacing: 0) {
            Text("Index")
                .font(.caption)
                .frame(width: 80, alignment: .leading)
                .padding(.horizontal, 8)

            ForEach(channels) { channel in
                VStack(alignment: .leading, spacing: 2) {
                    // Group above the channel name, styled like the unit line so the
                    // channel name stays the prominent label. A blank placeholder keeps
                    // every header the same height, as with the unit below.
                    Text(groupNames[channel.id] ?? " ")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.tail)
                    Text(channel.name)
                        .font(.caption)
                        .lineLimit(1)
                        .truncationMode(.tail)
                    // A blank placeholder where there is no unit: without it a unitless
                    // channel's header is one line shorter than its neighbours, and its
                    // colour block visibly fails to fill the row.
                    Text(channel.unit ?? " ")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
                .frame(width: 160, alignment: .leading)
                .padding(.horizontal, 8)
                .padding(.vertical, 6)
                // Stretch to the tallest header so every colour block is the same size.
                .frame(maxHeight: .infinity, alignment: .topLeading)
                .background(channel.color.opacity(0.12))
            }
        }
        .fixedSize(horizontal: false, vertical: true)
        .padding(.vertical, 6)
    }
}

struct TDMSTableRow: View {
    let values: [String]
    let channels: [TDMSChannel]

    var body: some View {
        HStack(spacing: 0) {
            Text(values.first ?? "")
                .font(.caption)
                .frame(width: 80, alignment: .leading)
                .padding(.horizontal, 8)

            ForEach(Array(values.dropFirst()).indices, id: \.self) { index in
                Text(values[index + 1])
                    .font(.caption)
                    .frame(width: 160, alignment: .leading)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 4)
            }
        }
        .background(Color.primary.opacity(0.03))
        .overlay(Divider(), alignment: .bottom)
    }
}
