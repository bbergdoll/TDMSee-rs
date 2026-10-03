//
//  TDMSWindowScrubber.swift
//  TDMSee
//

import SwiftUI

/// A track representing a whole channel, with the current read window drawn on it to
/// scale: the highlighted block's width *is* the fraction of the channel being read, so
/// 100,000 points of 500,000 fills a fifth of the track. Dragging the block moves the
/// window; pressing anywhere else jumps it there.
///
/// Reads are expensive on large files, so dragging only moves the draft `start`. The
/// binding updates live (the caller can show the position while you drag) but `onCommit`
/// fires once, when you let go.
struct TDMSWindowScrubber: View {
    /// Total samples in the longest selected channel.
    let total: Int
    /// Size of the read window, in samples.
    let count: Int
    /// Draft start index. Updated continuously while dragging.
    @Binding var start: Int
    var isEnabled: Bool = true
    /// Called when a drag ends, i.e. when it is worth actually re-reading.
    var onCommit: () -> Void

    /// Start index when the current drag began, so the window tracks the cursor exactly
    /// rather than accumulating rounding error.
    @State private var dragAnchor: Int?

    private let trackHeight: CGFloat = 16
    /// A window can be a millionth of the file; keep it visible and grabbable anyway.
    private let minimumWindowWidth: CGFloat = 8

    var body: some View {
        GeometryReader { geometry in
            let width = max(geometry.size.width, 1)
            let samplesPerPoint = Double(max(total, 1)) / Double(width)
            let windowWidth = windowWidth(in: width, samplesPerPoint: samplesPerPoint)
            let offset = offset(in: width, windowWidth: windowWidth, samplesPerPoint: samplesPerPoint)

            ZStack(alignment: .leading) {
                Capsule()
                    .fill(.quaternary)

                Capsule()
                    .fill(fillStyle)
                    .frame(width: windowWidth)
                    .offset(x: offset)
                    .animation(dragAnchor == nil ? .easeOut(duration: 0.12) : nil, value: offset)
            }
            .frame(height: trackHeight)
            .contentShape(Rectangle())
            .gesture(drag(width: width, samplesPerPoint: samplesPerPoint, windowWidth: windowWidth))
        }
        .frame(height: trackHeight)
        .opacity(isEnabled ? 1 : 0.45)
        .accessibilityElement()
        .accessibilityLabel("Read window position")
        .accessibilityValue(accessibilityValue)
        .accessibilityAdjustableAction { direction in
            guard isEnabled else { return }
            let step = max(1, count)
            start = clamped(start + (direction == .increment ? step : -step))
            onCommit()
        }
    }

    // MARK: geometry

    private func windowWidth(in width: CGFloat, samplesPerPoint: Double) -> CGFloat {
        guard total > 0 else { return width }
        let exact = CGFloat(Double(min(count, total)) / samplesPerPoint)
        return min(width, max(minimumWindowWidth, exact))
    }

    private func offset(in width: CGFloat, windowWidth: CGFloat, samplesPerPoint: Double) -> CGFloat {
        guard total > 0 else { return 0 }
        let maximum = max(0, width - windowWidth)
        return min(maximum, max(0, CGFloat(Double(clamped(start)) / samplesPerPoint)))
    }

    private var fillStyle: some ShapeStyle {
        isEnabled ? AnyShapeStyle(Color.accentColor.opacity(dragAnchor == nil ? 0.7 : 0.9))
                  : AnyShapeStyle(Color.secondary.opacity(0.4))
    }

    // MARK: dragging

    private func drag(width: CGFloat, samplesPerPoint: Double, windowWidth: CGFloat) -> some Gesture {
        DragGesture(minimumDistance: 0)
            .onChanged { value in
                guard isEnabled, total > 0 else { return }

                if dragAnchor == nil {
                    // Pressing outside the window centres it under the cursor first, so a
                    // plain click on the track means "show me that part of the file".
                    let pressed = Int(Double(value.startLocation.x) * samplesPerPoint)
                    let visibleSpan = Int(Double(windowWidth) * samplesPerPoint)
                    if pressed < clamped(start) || pressed > clamped(start) + visibleSpan {
                        start = clamped(pressed - count / 2)
                    }
                    dragAnchor = clamped(start)
                }

                let moved = Int((Double(value.translation.width) * samplesPerPoint).rounded())
                start = clamped((dragAnchor ?? 0) + moved)
            }
            .onEnded { _ in
                guard isEnabled, total > 0 else { return }
                dragAnchor = nil
                onCommit()
            }
    }

    /// Keeps the window inside the channel: the last valid start is `total - count`.
    private func clamped(_ value: Int) -> Int {
        min(max(0, value), max(0, total - count))
    }

    private var accessibilityValue: String {
        guard total > 0 else { return "No data" }
        let first = clamped(start)
        let last = min(total, first + count)
        let share = Double(min(count, total)) / Double(total) * 100
        return "\(first.formatted()) to \(last.formatted()) of \(total.formatted()), "
            + "\(share < 0.01 ? "under 0.01" : share.formatted(.number.precision(.fractionLength(share < 1 ? 2 : 0))))% of the channel"
    }
}
