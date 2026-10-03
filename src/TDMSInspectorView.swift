import SwiftUI

struct TDMSInspectorView: View {
    @ObservedObject var viewModel: TDMSViewModel
    @State private var showFileProperties = false
    @State private var showChannelMetadata = true

    var body: some View {
        List {
            if let file = viewModel.tdmsFile {
                if !file.properties.isEmpty {
                    Section {
                        DisclosureGroup("File Properties", isExpanded: $showFileProperties) {
                            ForEach(file.properties) { property in
                                DetailRow(label: property.name, value: property.value)
                            }
                        }
                    }
                }

                if viewModel.filteredSelectedChannels.isEmpty {
                    Section {
                        DisclosureGroup("Channel Metadata", isExpanded: $showChannelMetadata) {
                            Text("No selected channels match the current filter.")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    }
                } else {
                    Section {
                        DisclosureGroup("Channel Metadata", isExpanded: $showChannelMetadata) {
                            ForEach(viewModel.filteredSelectedChannels) { channel in
                                VStack(alignment: .leading, spacing: 8) {
                                    Text(channel.name)
                                        .font(.headline)

                                    if let description = channel.description, !description.isEmpty {
                                        Text(description)
                                            .font(.caption)
                                            .foregroundStyle(.secondary)
                                    }

                                    if let unit = channel.unit {
                                        DetailRow(label: "Unit", value: unit)
                                    }
                                    DetailRow(label: "Data Type", value: channel.dataType.rawValue)
                                    DetailRow(label: "Samples",
                                              value: channel.dataCountIsEstimated
                                                  ? "~\(channel.dataCount) (still indexing)"
                                                  : "\(channel.dataCount)")

                                    if let sampleRate = channel.sampleRate {
                                        DetailRow(label: "Sample Rate", value: String(format: "%.2f Hz", sampleRate))
                                    }

                                    if let stats = viewModel.statistics(for: channel.id) {
                                        Divider().padding(.vertical, 2)
                                        DetailRow(label: "Min", value: String(format: "%.4f", stats.min))
                                        DetailRow(label: "Max", value: String(format: "%.4f", stats.max))
                                        DetailRow(label: "Mean", value: String(format: "%.4f", stats.mean))
                                        DetailRow(label: "Std Dev", value: String(format: "%.4f", stats.stdDev))
                                    }

                                    if !channel.properties.isEmpty {
                                        Divider().padding(.vertical, 2)
                                        ForEach(channel.properties) { property in
                                            DetailRow(label: property.name, value: property.value)
                                        }
                                    }
                                }
                                .padding(.vertical, 6)
                            }
                        }
                    }
                }
            } else {
                ContentUnavailableView("No File Loaded", systemImage: "info.circle", description: Text("Open a TDMS file to inspect metadata."))
            }
        }
        .listStyle(.sidebar)
    }
}

struct DetailRow: View {
    let label: String
    let value: String

    var body: some View {
        HStack(alignment: .top) {
            Text(label)
                .foregroundStyle(.secondary)
            Spacer()
            Text(value)
                .multilineTextAlignment(.trailing)
        }
        .font(.caption)
    }
}
