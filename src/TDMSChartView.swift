import SwiftUI
import Charts
#if os(macOS)
import AppKit
#endif

struct TDMSChartView: View {
    @ObservedObject var viewModel: TDMSViewModel
    @State private var cursorX: Double?

    var body: some View {
        let channels = viewModel.filteredSelectedChannels
        let unitTitle: String = {
            let units = Set(channels.map { $0.unit ?? "Unitless" })
            if units.count == 1, let only = units.first { return only }
            return "Mixed Units"
        }()

        VStack(alignment: .leading, spacing: 24) {
            TDMSUnitChart(
                unit: unitTitle,
                channels: channels,
                labels: chartLabels(for: channels),
                dataMap: viewModel.channelData,
                cursorX: $cursorX
            )
            .frame(minHeight: 260)
        }
        .padding()
    }

    /// Legend labels for the plotted channels.
    ///
    /// A channel name is only unique within its group, so two groups can each offer a
    /// AirPressureHigh. Those are qualified with the group name; everything else keeps
    /// its plain name so the common case stays readable.
    private func chartLabels(for channels: [TDMSChannel]) -> [UUID: String] {
        var counts: [String: Int] = [:]
        for channel in channels {
            counts[channel.name, default: 0] += 1
        }

        var labels: [UUID: String] = [:]
        for channel in channels {
            if counts[channel.name, default: 0] > 1,
               let group = viewModel.groupName(forChannelID: channel.id) {
                labels[channel.id] = "\(group) · \(channel.name)"
            } else {
                labels[channel.id] = channel.name
            }
        }
        return labels
    }
}

struct TDMSUnitChart: View {
    let unit: String
    let channels: [TDMSChannel]
    /// Channel id -> legend label, group-qualified where names repeat.
    let labels: [UUID: String]
    let dataMap: [UUID: TDMSChannelData]
    @Binding var cursorX: Double?
    @State private var visibleXLength: Double?
    @State private var visibleYDomain: ClosedRange<Double>?
    @State private var scrollX: Double = 0
    @AppStorage(TDMSChartSettings.cursorEnabledKey) private var cursorModeEnabled = false
    @AppStorage(TDMSChartSettings.zoomModeKey)     private var zoomModeRawValue  = TDMSChartZoomMode.xAndY.rawValue
    @AppStorage(TDMSChartSettings.chartStyleKey)   private var chartStyleRawValue = TDMSChartStyle.line.rawValue
    @State private var gestureStartXLength: Double?
    @State private var gestureStartScrollX: Double?
    @State private var gestureStartYDomain: ClosedRange<Double>?
    /// Rubber-band selection, in the chart overlay's coordinate space. Non-nil only
    /// while a drag is in flight.
    @State private var selectionStart: CGPoint?
    @State private var selectionCurrent: CGPoint?
    @State private var isHoveringChart = false
#if os(macOS)
    @State private var scrollEventMonitor: Any?
#endif

    /// Share of the data's y-range left clear above and below it in the default view.
    private static let yHeadroomFraction = 0.05

    struct Series: Identifiable {
        let id: UUID
        let name: String
        let color: Color
        let x: [Double]
        let y: [Double]
    }

    struct ChartPoint: Identifiable {
        let id: String
        /// The channel this point came from. LineMark connects points that share a
        /// series value, so this has to be the channel's identity rather than its
        /// name — two groups can hold channels with the same name, and joining their
        /// points into one line produced a trace that was not in either channel.
        let seriesID: String
        let channelName: String
        let x: Double
        let y: Double
    }

    /// Builds chart-ready series filtered to the current viewport, then downsampled.
    ///
    /// Filtering to the visible x-range before downsampling ensures that when the user
    /// zooms in, the full resolution of data within the viewport is used (up to maxPoints)
    /// rather than the ~20 points that a global downsample would leave in the window.
    /// A 5 % margin on each side is added so that line segments connecting just-off-screen
    /// points render correctly at the viewport edges.
    private func buildSeries() -> [Series] {
        var result: [Series] = []
        result.reserveCapacity(channels.count)
        let maxPoints = 2000

        for channel in channels {
            guard let data = dataMap[channel.id] else { continue }
            let count = data.values.count
            guard count > 0 else { continue }

            let hasTimes = data.times != nil && data.times!.count == count

            // Determine full data x-extent for this channel.
            let dataMin: Double = hasTimes ? (data.times!.first ?? 0.0) : 0.0
            let dataMax: Double = hasTimes ? (data.times!.last ?? Double(count - 1)) : Double(count - 1)
            let dataLen = dataMax - dataMin

            // Determine the filter window. When fully zoomed out (visibleXLength ≈ dataLen)
            // or unset, we include all points. When zoomed in, add a 5% margin on each side
            // so connecting line segments render properly at the viewport edges.
            let filterMin: Double
            let filterMax: Double
            if let xLen = visibleXLength, dataLen > 0, xLen < dataLen * 0.99 {
                let margin = xLen * 0.05
                filterMin = scrollX - margin
                filterMax = scrollX + xLen + margin
            } else {
                filterMin = dataMin
                filterMax = dataMax
            }

            // Collect points inside the filter window.
            var filteredX: [Double] = []
            var filteredY: [Double] = []
            filteredX.reserveCapacity(min(count, maxPoints * 2))
            filteredY.reserveCapacity(min(count, maxPoints * 2))

            for i in 0..<count {
                let x: Double = hasTimes ? data.times![i] : Double(i)
                if x >= filterMin && x <= filterMax {
                    filteredX.append(x)
                    filteredY.append(data.values[i])
                }
            }

            // Stride-downsample the filtered subset to maxPoints.
            let finalX: [Double]
            let finalY: [Double]
            if filteredX.count > maxPoints {
                let step = max(1, filteredX.count / maxPoints)
                var fx: [Double] = []
                var fy: [Double] = []
                fx.reserveCapacity(maxPoints + 1)
                fy.reserveCapacity(maxPoints + 1)
                var idx = 0
                while idx < filteredX.count {
                    fx.append(filteredX[idx])
                    fy.append(filteredY[idx])
                    idx += step
                }
                finalX = fx
                finalY = fy
            } else {
                finalX = filteredX
                finalY = filteredY
            }

            let label = labels[channel.id] ?? channel.name
            result.append(Series(id: channel.id, name: label, color: channel.color, x: finalX, y: finalY))
        }
        return result
    }

    private struct XDomain {
        let min: Double
        let max: Double
        let length: Double

        var range: ClosedRange<Double> {
            min...max
        }
    }

    private struct YDomain {
        let min: Double
        let max: Double
        let length: Double

        var range: ClosedRange<Double> {
            min...max
        }
    }

    /// Computes the full x-domain directly from raw channel data (not from the downsampled series).
    /// This ensures the domain does not shrink when zoomed in.
    private func fullXDomain() -> XDomain? {
        var minValue = Double.greatestFiniteMagnitude
        var maxValue = -Double.greatestFiniteMagnitude
        for channel in channels {
            guard let data = dataMap[channel.id], !data.values.isEmpty else { continue }
            let count = data.values.count
            if let times = data.times, times.count == count, !times.isEmpty {
                minValue = min(minValue, times.first!)
                maxValue = max(maxValue, times.last!)
            } else {
                minValue = min(minValue, 0.0)
                maxValue = max(maxValue, Double(count - 1))
            }
        }
        guard minValue.isFinite, maxValue.isFinite, maxValue > minValue else { return nil }
        return XDomain(min: minValue, max: maxValue, length: maxValue - minValue)
    }

    /// Computes the full y-domain directly from raw channel data (not from the downsampled series).
    private func fullYDomain() -> YDomain? {
        var minValue = Double.greatestFiniteMagnitude
        var maxValue = -Double.greatestFiniteMagnitude
        var hasValues = false
        for channel in channels {
            guard let data = dataMap[channel.id], !data.values.isEmpty else { continue }
            guard let localMin = data.values.min(), let localMax = data.values.max() else { continue }
            hasValues = true
            minValue = min(minValue, localMin)
            maxValue = max(maxValue, localMax)
        }
        guard hasValues, minValue.isFinite, maxValue.isFinite, maxValue >= minValue else { return nil }
        if maxValue == minValue {
            // Pad constant series to keep Swift Charts from creating a zero-height range.
            let delta = max(1e-9, abs(maxValue) * 0.01)
            return YDomain(min: minValue - delta, max: maxValue + delta, length: 2 * delta)
        }
        // Headroom above and below, so the extremes of a trace are visible as peaks
        // rather than being flattened against the top and bottom of the plot.
        let padding = (maxValue - minValue) * Self.yHeadroomFraction
        let lower = minValue - padding
        let upper = maxValue + padding
        return YDomain(min: lower, max: upper, length: upper - lower)
    }

    // Legacy helpers kept for cursor readout (operates on the already-built series).
    private func xDomain(for seriesList: [Series]) -> XDomain? {
        var minValue = Double.greatestFiniteMagnitude
        var maxValue = -Double.greatestFiniteMagnitude
        for s in seriesList {
            guard let first = s.x.first, let last = s.x.last else { continue }
            minValue = min(minValue, first)
            maxValue = max(maxValue, last)
        }
        guard minValue.isFinite, maxValue.isFinite, maxValue > minValue else { return nil }
        return XDomain(min: minValue, max: maxValue, length: maxValue - minValue)
    }

    /// Interpolates y for a given x in one series for cursor readout.
    private func yValue(at x: Double, in series: Series) -> Double? {
        guard !series.x.isEmpty, series.x.count == series.y.count else { return nil }
        guard let firstX = series.x.first, let lastX = series.x.last, x >= firstX, x <= lastX else { return nil }

        var low = 0
        var high = series.x.count - 1
        while low < high {
            let mid = (low + high) / 2
            if series.x[mid] < x {
                low = mid + 1
            } else {
                high = mid
            }
        }
        let upper = low
        if upper == 0 { return series.y[0] }
        if upper >= series.x.count { return series.y[series.x.count - 1] }
        let lower = upper - 1
        let x0 = series.x[lower]
        let x1 = series.x[upper]
        if x1 == x0 { return series.y[lower] }

        let ratio = (x - x0) / (x1 - x0)
        return series.y[lower] + ratio * (series.y[upper] - series.y[lower])
    }

    /// The x window actually rendered, derived from the same scrollX and
    /// visibleXLength that every zoom and pan path already writes to.
    private var visibleXRange: ClosedRange<Double> {
        guard let domain else { return 0.0...1.0 }
        let length = min(visibleXLength ?? domain.length, domain.length)
        return normalizedRange(lower: scrollX, upper: scrollX + length, fallback: domain.range)
    }

    /// Zooms to the region the user dragged out.
    ///
    /// In x-only mode the vertical extent of the drag is ignored, so a careless
    /// diagonal still gives the x range the user meant.
    private func zoomToSelection(from start: CGPoint, to end: CGPoint, proxy: ChartProxy, geometry: GeometryProxy) {
        guard let xDomain = domain, let plotFrame = proxy.plotFrame else { return }
        let frame = geometry[plotFrame]
        let zoomMode = TDMSChartZoomMode(rawValue: zoomModeRawValue) ?? .xAndY

        let left = Swift.min(start.x, end.x) - frame.origin.x
        let right = Swift.max(start.x, end.x) - frame.origin.x
        guard let a: Double = proxy.value(atX: left),
              let b: Double = proxy.value(atX: right) else { return }

        let lower = Swift.min(a, b)
        let upper = Swift.max(a, b)
        // Refuse to zoom past the resolution the reader can supply.
        let minLength = xDomain.length * 0.005
        visibleXLength = Swift.min(Swift.max(upper - lower, minLength), xDomain.length)
        scrollX = lower
        clampScrollX(to: xDomain)

        guard zoomMode == .xAndY, let yDomain else { return }
        let top = Swift.min(start.y, end.y) - frame.origin.y
        let bottom = Swift.max(start.y, end.y) - frame.origin.y
        // y is inverted in view space: the top of the rectangle is the larger value.
        guard let high: Double = proxy.value(atY: top),
              let low: Double = proxy.value(atY: bottom) else { return }
        visibleYDomain = normalizedRange(
            lower: Swift.min(low, high),
            upper: Swift.max(low, high),
            fallback: yDomain.range
        )
        clampYDomain(to: yDomain)
    }

    /// The band drawn while dragging. In x-only mode it spans the full plot height,
    /// which is also what the zoom will do.
    @ViewBuilder
    private func selectionRectangle(in geometry: GeometryProxy, proxy: ChartProxy) -> some View {
        if let start = selectionStart, let current = selectionCurrent, let plotFrame = proxy.plotFrame {
            let frame = geometry[plotFrame]
            let zoomMode = TDMSChartZoomMode(rawValue: zoomModeRawValue) ?? .xAndY
            let x = Swift.min(start.x, current.x)
            let width = Swift.abs(current.x - start.x)
            let y = zoomMode == .xAndY ? Swift.min(start.y, current.y) : frame.minY
            let height = zoomMode == .xAndY ? Swift.abs(current.y - start.y) : frame.height

            Rectangle()
                .fill(Color.accentColor.opacity(0.15))
                .overlay(Rectangle().stroke(Color.accentColor.opacity(0.6), lineWidth: 1))
                .frame(width: width, height: height)
                .position(x: x + width / 2, y: y + height / 2)
                .allowsHitTesting(false)
        }
    }

    /// Shrinks the visible x-window around the current viewport center.
    private func zoomIn(domain: XDomain) {
        let current = visibleXLength ?? domain.length
        visibleXLength = max(domain.length * 0.01, current * 0.5)
        clampScrollX(to: domain)
    }

    /// Expands the visible x-window up to the full domain.
    private func zoomOut(domain: XDomain) {
        let current = visibleXLength ?? domain.length
        visibleXLength = min(domain.length, current * 2.0)
        clampScrollX(to: domain)
    }

    /// Resets x/y viewport to full extents for current series.
    private func resetZoom(domain: XDomain) {
        visibleXLength = domain.length
        scrollX = domain.min
        if let yDomain {
            visibleYDomain = yDomain.range
        }
    }

    private var seriesList: [Series] {
        buildSeries()
    }

    /// Full x-domain from raw data — does NOT shrink when zoomed in.
    private var domain: XDomain? {
        fullXDomain()
    }

    /// Full y-domain from raw data — reflects the entire dataset range.
    private var yDomain: YDomain? {
        fullYDomain()
    }

    private var chartPoints: [ChartPoint] {
        var points: [ChartPoint] = []
        points.reserveCapacity(seriesList.reduce(0) { $0 + $1.y.count })
        for series in seriesList {
            for idx in series.y.indices {
                points.append(
                    ChartPoint(
                        id: "\(series.id.uuidString)-\(idx)",
                        seriesID: series.id.uuidString,
                        channelName: series.name,
                        x: series.x[idx],
                        y: series.y[idx]
                    )
                )
            }
        }
        return points
    }

    /// Identity string for the set of selected channels. Derived directly from `channels`
    /// so it does not trigger an extra call to `buildSeries()` on every render.
    private var seriesIdentity: String {
        channels
            .map { $0.id.uuidString }
            .sorted()
            .joined(separator: "|")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            headerView

            chartView

            cursorReadoutView
        }
    }

    private var headerView: some View {
        HStack {
            Text(unit)
                .font(.headline)
            Spacer()
            // Chart style picker
            Picker("Style", selection: $chartStyleRawValue) {
                ForEach(TDMSChartStyle.allCases, id: \.rawValue) { style in
                    Label(style.label, systemImage: style.systemImage)
                        .tag(style.rawValue)
                }
            }
            .pickerStyle(.menu)
            .labelsHidden()
            .help("Chart style")
            .frame(width: 130)

            if let domain {
                HStack(spacing: 8) {
                    Button {
                        cursorModeEnabled.toggle()
                    } label: {
                        Label(cursorModeEnabled ? "Cursor On" : "Cursor Off",
                              systemImage: cursorModeEnabled ? "cursorarrow.motionlines" : "cursorarrow")
                    }
                    Button {
                        zoomOut(domain: domain)
                    } label: {
                        Image(systemName: "minus.magnifyingglass")
                    }
                    Button {
                        zoomIn(domain: domain)
                    } label: {
                        Image(systemName: "plus.magnifyingglass")
                    }
                    Button("Reset") {
                        resetZoom(domain: domain)
                    }
                }
                .buttonStyle(.borderless)
            }
        }
    }

    private var chartView: some View {
        let styleDomain = seriesList.map { $0.name }
        let styleRange = seriesList.map { $0.color }
        let fullYRange = yDomain?.range ?? 0.0...1.0
        let safeYRange = normalizedRange(
            lower: (visibleYDomain ?? fullYRange).lowerBound,
            upper: (visibleYDomain ?? fullYRange).upperBound,
            fallback: fullYRange
        )

        let chartStyle = TDMSChartStyle(rawValue: chartStyleRawValue) ?? .line

        let baseChart = Chart {
            ForEach(chartPoints) { point in
                // Line mark — shown for .line and .lineAndPoints
                if chartStyle == .line || chartStyle == .lineAndPoints {
                    LineMark(
                        x: .value("Time (s)", point.x),
                        y: .value("Y", point.y),
                        series: .value("Series", point.seriesID)
                    )
                    .foregroundStyle(by: .value("Channel", point.channelName))
                    .lineStyle(.init(lineWidth: 2))
                    .interpolationMethod(.linear)
                }

                // Point mark — shown for .points and .lineAndPoints
                if chartStyle == .points || chartStyle == .lineAndPoints {
                    PointMark(
                        x: .value("Time (s)", point.x),
                        y: .value("Y", point.y)
                    )
                    .foregroundStyle(by: .value("Channel", point.channelName))
                    .symbolSize(chartStyle == .lineAndPoints ? 20 : 36)
                }
            }

            if let cursorX = cursorX {
                RuleMark(x: .value("Time (s)", cursorX))
                    .foregroundStyle(.secondary)
                    .lineStyle(.init(lineWidth: 1, dash: [4]))
            }
        }
        .chartLegend(position: .top, alignment: .leading)
        .chartForegroundStyleScale(domain: styleDomain, range: styleRange)
        // The x viewport is an explicit scale rather than chartScrollableAxes +
        // chartScrollPosition. Those wrap the Chart in a scroll view which, on macOS,
        // owns dragging and magnification outright — any gesture attached outside it
        // loses, which is why pinch and drag both did nothing. scrollX and
        // visibleXLength remain the source of truth; only the rendering changed.
        .chartXScale(domain: visibleXRange)
        .chartYScale(domain: safeYRange)
        // Swift Charts happily draws marks that fall outside the scale domain, and
        // buildSeries deliberately keeps a 5% margin of off-screen points so line
        // segments join up at the edges. The scroll view used to clip them; without it
        // they spill across the whole view, so clip the plot area explicitly.
        .chartPlotStyle { plotArea in
            plotArea.clipped()
        }

        return baseChart
        .onAppear {
            syncVisibleDomain()
            isHoveringChart = true
#if os(macOS)
            installScrollMonitorIfNeeded()
#endif
        }
        .onDisappear {
            isHoveringChart = false
#if os(macOS)
            removeScrollMonitor()
#endif
        }
        .onChange(of: seriesList.count) {
            syncVisibleDomain()
        }
        .onChange(of: seriesIdentity) {
            // Reset viewport when the set of plotted channels changes.
            resetDomainsForCurrentSeries()
        }
        // One overlay owns every pointer interaction. Sitting inside the chart rather
        // than around it, it is the first responder for the gestures below.
        .chartOverlay { proxy in
            GeometryReader { geometry in
                Rectangle()
                    .fill(.clear)
                    .contentShape(Rectangle())
                    .gesture(
                        // minimumDistance 0 so a plain click still arrives; onEnded
                        // decides whether it was a click or a drag.
                        DragGesture(minimumDistance: 0)
                            .onChanged { value in
                                if selectionStart == nil {
                                    selectionStart = value.startLocation
                                }
                                selectionCurrent = value.location
                            }
                            .onEnded { value in
                                let start = selectionStart ?? value.startLocation
                                selectionStart = nil
                                selectionCurrent = nil

                                // Too small to be a deliberate selection: treat it as a
                                // click, which is how the cursor gets placed.
                                if abs(value.location.x - start.x) < 4,
                                   abs(value.location.y - start.y) < 4 {
                                    guard cursorModeEnabled, let plotFrame = proxy.plotFrame else { return }
                                    let origin = geometry[plotFrame].origin
                                    if let xValue: Double = proxy.value(atX: value.location.x - origin.x) {
                                        cursorX = xValue
                                    }
                                    return
                                }

                                zoomToSelection(from: start, to: value.location, proxy: proxy, geometry: geometry)
                            }
                    )
                    .simultaneousGesture(
                        MagnifyGesture()
                            .onChanged { value in
                                applyPinchZoom(magnification: value.magnification)
                            }
                            .onEnded { _ in
                                endPinchZoom()
                            }
                    )
                    .overlay {
                        selectionRectangle(in: geometry, proxy: proxy)
                    }
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: .tdmsChartZoomIn)) { _ in
            guard let domain else { return }
            zoomIn(domain: domain)
        }
        .onReceive(NotificationCenter.default.publisher(for: .tdmsChartZoomOut)) { _ in
            guard let domain else { return }
            zoomOut(domain: domain)
        }
        .onReceive(NotificationCenter.default.publisher(for: .tdmsChartResetZoom)) { _ in
            guard let domain else { return }
            resetZoom(domain: domain)
        }
        .onChange(of: cursorModeEnabled) {
            if !cursorModeEnabled {
                cursorX = nil
            }
        }
    }

#if os(macOS)
    /// Installs a local scroll-wheel monitor for vertical two-finger Y panning on macOS.
    private func installScrollMonitorIfNeeded() {
        guard scrollEventMonitor == nil else { return }
        // Convert predominantly vertical two-finger scroll gestures into Y-axis panning.
        scrollEventMonitor = NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { event in
            guard isHoveringChart else { return event }
            let dx = event.scrollingDeltaX
            let dy = event.scrollingDeltaY
            // Dragging now selects a region to zoom into, so panning lives here: the
            // dominant axis of a two-finger scroll decides which way the viewport moves.
            if abs(dy) > abs(dx), abs(dy) > 0.01 {
                handleYAxisScroll(deltaY: dy)
                return nil
            }
            if abs(dx) > 0.01 {
                handleXAxisScroll(deltaX: dx)
                return nil
            }
            return event
        }
    }

    /// Removes the macOS scroll monitor when chart disappears.
    private func removeScrollMonitor() {
        guard let monitor = scrollEventMonitor else { return }
        NSEvent.removeMonitor(monitor)
        scrollEventMonitor = nil
    }
#endif

    @ViewBuilder
    private var cursorReadoutView: some View {
        if let cursorX {
            VStack(alignment: .leading, spacing: 4) {
                Text(String(format: "Time: %.6f s", cursorX))
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(.secondary)
                ForEach(seriesList) { series in
                    if let y = yValue(at: cursorX, in: series) {
                        HStack(spacing: 6) {
                            Circle()
                                .fill(series.color)
                                .frame(width: 8, height: 8)
                            Text(series.name)
                                .font(.caption)
                            Spacer()
                            Text(String(format: "%.6f", y))
                                .font(.caption.monospacedDigit())
                        }
                    }
                }
            }
            .padding(8)
            .glassEffect(in: RoundedRectangle(cornerRadius: 8))
        }
    }

    /// Initializes and clamps visible chart domains after data/series changes.
    private func syncVisibleDomain() {
        guard let domain else {
            visibleXLength = nil
            visibleYDomain = nil
            scrollX = 0
            return
        }
        if visibleXLength == nil {
            visibleXLength = domain.length
            scrollX = domain.min
        } else if let current = visibleXLength {
            visibleXLength = min(current, domain.length)
        }
        if let yDomain {
            if visibleYDomain == nil {
                visibleYDomain = yDomain.range
            } else {
                clampYDomain(to: yDomain)
            }
        } else {
            visibleYDomain = nil
        }
        clampScrollX(to: domain)
    }

    /// Keeps the visible x-window fully inside available data bounds.
    private func clampScrollX(to domain: XDomain) {
        let length = visibleXLength ?? domain.length
        let maxScrollStart = max(domain.min, domain.max - length)
        if scrollX < domain.min {
            scrollX = domain.min
        } else if scrollX > maxScrollStart {
            scrollX = maxScrollStart
        }
    }

    /// Keeps the visible y-window bounded by the full y-domain.
    private func clampYDomain(to yDomain: YDomain) {
        guard let current = visibleYDomain else {
            visibleYDomain = yDomain.range
            return
        }
        let minSpan = yDomain.length * 0.005
        let span = min(max(current.upperBound - current.lowerBound, minSpan), yDomain.length)
        let center = (current.lowerBound + current.upperBound) * 0.5
        var lower = center - span * 0.5
        var upper = center + span * 0.5
        if lower < yDomain.min {
            upper += (yDomain.min - lower)
            lower = yDomain.min
        }
        if upper > yDomain.max {
            lower -= (upper - yDomain.max)
            upper = yDomain.max
        }
        if lower < yDomain.min { lower = yDomain.min }
        if upper > yDomain.max { upper = yDomain.max }
        visibleYDomain = normalizedRange(lower: lower, upper: upper, fallback: yDomain.range)
    }

    /// Applies pinch zoom according to the current zoom mode (x-only or x+y).
    private func applyPinchZoom(magnification: CGFloat) {
        guard let xDomain = domain, let yDomain = yDomain else { return }
        let rawScale = Double(magnification)
        guard rawScale.isFinite, rawScale > 0 else { return }
        let scale = max(0.25, min(4.0, rawScale))
        let zoomMode = TDMSChartZoomMode(rawValue: zoomModeRawValue) ?? .xAndY

        if gestureStartXLength == nil {
            gestureStartXLength = visibleXLength ?? xDomain.length
            gestureStartScrollX = scrollX
            gestureStartYDomain = visibleYDomain ?? yDomain.range
        }

        guard let startXLength = gestureStartXLength,
              let startScrollX = gestureStartScrollX,
              let startYDomain = gestureStartYDomain else {
            return
        }

        if zoomMode == .xAxisOnly || zoomMode == .xAndY {
            let minXLength = xDomain.length * 0.005
            let newXLength = min(max(startXLength / scale, minXLength), xDomain.length)
            let xCenter = startScrollX + startXLength * 0.5
            visibleXLength = newXLength
            scrollX = xCenter - newXLength * 0.5
            clampScrollX(to: xDomain)
        }

        if zoomMode == .xAndY {
            let startYLength = startYDomain.upperBound - startYDomain.lowerBound
            let minYLength = yDomain.length * 0.005
            let newYLength = min(max(startYLength / scale, minYLength), yDomain.length)
            let yCenter = (startYDomain.lowerBound + startYDomain.upperBound) * 0.5
            let lower = yCenter - newYLength * 0.5
            let upper = yCenter + newYLength * 0.5
            visibleYDomain = normalizedRange(lower: lower, upper: upper, fallback: yDomain.range)
            clampYDomain(to: yDomain)
        }
    }

    /// Clears cached pinch-gesture start state.
    private func endPinchZoom() {
        gestureStartXLength = nil
        gestureStartScrollX = nil
        gestureStartYDomain = nil
    }

    /// Resets chart viewport when selected series identity changes.
    private func resetDomainsForCurrentSeries() {
        guard let xDomain = domain else {
            visibleXLength = nil
            visibleYDomain = nil
            scrollX = 0
            cursorX = nil
            return
        }
        visibleXLength = xDomain.length
        scrollX = xDomain.min
        if let yDomain {
            visibleYDomain = yDomain.range
        } else {
            visibleYDomain = nil
        }
        cursorX = nil
        endPinchZoom()
    }

    /// Pans the x-axis viewport from trackpad/mouse wheel horizontal scroll.
    private func handleXAxisScroll(deltaX: CGFloat) {
        guard let xDomain = domain else { return }
        let length = visibleXLength ?? xDomain.length
        // Nothing to pan to when the whole domain is already on screen.
        guard length < xDomain.length else { return }
        scrollX -= Double(deltaX) * length / 120.0
        clampScrollX(to: xDomain)
    }

    /// Pans the y-axis viewport from trackpad/mouse wheel vertical scroll.
    private func handleYAxisScroll(deltaY: CGFloat) {
        guard let yDomain = yDomain else { return }
        let current: ClosedRange<Double>
        if let visible = visibleYDomain {
            current = visible
        } else {
            // The full domain already carries its headroom; insetting again here would
            // quietly zoom in on the first scroll.
            current = yDomain.range
            visibleYDomain = current
        }

        let span = max(current.upperBound - current.lowerBound, 1e-12)
        let delta = Double(deltaY) * span / 120.0
        var lower = current.lowerBound + delta
        var upper = current.upperBound + delta

        if lower < yDomain.min {
            upper += yDomain.min - lower
            lower = yDomain.min
        }
        if upper > yDomain.max {
            lower -= upper - yDomain.max
            upper = yDomain.max
        }
        visibleYDomain = normalizedRange(lower: lower, upper: upper, fallback: yDomain.range)
    }

    /// Normalizes numeric bounds into a safe non-degenerate ClosedRange.
    private func normalizedRange(lower: Double, upper: Double, fallback: ClosedRange<Double>) -> ClosedRange<Double> {
        guard lower.isFinite, upper.isFinite else { return fallback }

        var low = lower
        var high = upper
        if low > high {
            swap(&low, &high)
        }

        let fallbackSpan = max(fallback.upperBound - fallback.lowerBound, 1e-9)
        let minSpan = max(fallbackSpan * 1e-9, 1e-12)
        let span = high - low
        if !span.isFinite {
            return fallback
        }
        if span < minSpan {
            let mid = (low + high) * 0.5
            low = mid - minSpan * 0.5
            high = mid + minSpan * 0.5
        }

        if !low.isFinite || !high.isFinite || low > high {
            return fallback
        }
        return low...high
    }
}

enum TDMSDownsampler {
    /// Reduces point count via stride sampling for chart rendering performance.
    static func sample(_ data: TDMSChannelData, maxPoints: Int) -> TDMSChannelData {
        let count = data.values.count
        guard count > maxPoints else { return data }

        let stride = max(1, count / maxPoints)
        var values: [Double] = []
        var times: [Double]? = data.times != nil ? [] : nil
        values.reserveCapacity(count / stride + 1)
        times?.reserveCapacity(count / stride + 1)

        var index = 0
        while index < count {
            values.append(data.values[index])
            if let timeValues = data.times {
                times?.append(timeValues[index])
            }
            index += stride
        }

        return TDMSChannelData(channelID: data.channelID, values: values, stringValues: nil, times: times)
    }
}
