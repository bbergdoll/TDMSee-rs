import Foundation

enum TDMSChartSettings {
    // UserDefaults keys for global chart behavior toggles.
    static let cursorEnabledKey = "tdms.chart.cursorEnabled"
    static let zoomModeKey     = "tdms.chart.zoomMode"
    static let chartStyleKey   = "tdms.chart.style"
}

extension Notification.Name {
    // Chart command notifications used by menu items and toolbar actions.
    static let tdmsChartZoomIn = Notification.Name("tdms.chart.zoomIn")
    static let tdmsChartZoomOut = Notification.Name("tdms.chart.zoomOut")
    static let tdmsChartResetZoom = Notification.Name("tdms.chart.resetZoom")
}
