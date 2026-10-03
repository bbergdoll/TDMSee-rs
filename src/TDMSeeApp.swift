//
//  TDMSeeApp.swift
//  TDMSee
//
//  Created by Brant Bergdoll on 2/8/26.
//

import SwiftUI
#if os(macOS)
import AppKit
#endif

#if os(macOS)
/// Removes the auto-generated "Edit" menu. TDMSee never edits a document, so Undo/Redo,
/// Cut/Copy/Paste and Select All only add clutter. Emptying SwiftUI's command groups
/// leaves a stub Edit menu behind (macOS injects Emoji & Symbols / Dictation), so the
/// whole menu is dropped from the menu bar here instead. Text fields keep their standard
/// editing shortcuts, which the field editor handles independently of this menu.
final class TDMSAppDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        removeEditMenu()
        // SwiftUI assembles the menu bar after launch and rebuilds it whenever a command's
        // state changes, each time re-adding its default Edit menu. Re-running the removal
        // on every app-update pass keeps it gone; once removed the scan finds nothing and
        // returns immediately, so the repeated check is cheap.
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(removeEditMenu),
            name: NSApplication.didUpdateNotification,
            object: nil
        )
    }

    @objc private func removeEditMenu() {
        guard let mainMenu = NSApp.mainMenu else { return }
        if let editItem = mainMenu.items.first(where: { $0.title == "Edit" || $0.submenu?.title == "Edit" }) {
            mainMenu.removeItem(editItem)
        }
    }
}
#endif

@main
struct TDMSeeApp: App {
#if os(macOS)
    @NSApplicationDelegateAdaptor(TDMSAppDelegate.self) private var appDelegate
#endif
    @StateObject private var viewModel = TDMSViewModel(reader: TDMSReaderFactory.make())
    // Shared chart settings are persisted so menu commands and chart views stay in sync.
    @AppStorage(TDMSChartSettings.cursorEnabledKey) private var chartCursorEnabled = false
    @AppStorage(TDMSChartSettings.zoomModeKey)     private var chartZoomModeRawValue  = TDMSChartZoomMode.xAndY.rawValue
    @AppStorage(TDMSChartSettings.chartStyleKey)   private var chartStyleRawValue     = TDMSChartStyle.line.rawValue

    var body: some Scene {
        WindowGroup {
            ContentView(viewModel: viewModel)
#if os(macOS)
                // A channel table wants vertical room; the previous default opened short
                // enough that only a handful of samples were visible at a time.
                //
                // macOS only. An iPad window is whatever the system gives it, and a 900pt
                // floor is wider than an 11-inch iPad in portrait (834pt), so applying this
                // there clips the layout instead of protecting it.
                .frame(minWidth: 900, minHeight: 600)
#endif
        }
#if os(macOS)
        .defaultSize(width: 1280, height: 900)
        .commands {
            // Replace the default About item so we can show version details.
            CommandGroup(replacing: .appInfo) {
                Button("About TDMSee") {
                    NSApp.orderFrontStandardAboutPanel(options: aboutPanelOptions())
                    NSApp.activate(ignoringOtherApps: true)
                }
            }

            CommandGroup(after: .newItem) {
                Button("Open…") {
                    viewModel.showFileImporter = true
                }
                .keyboardShortcut("o", modifiers: [.command])

                Menu("Open Recent") {
                    ForEach(viewModel.recentFiles) { file in
                        Button(file.menuTitle) {
                            viewModel.openRecent(file)
                        }
                    }

                    if !viewModel.recentFiles.isEmpty {
                        Divider()
                        Button("Clear Menu") {
                            viewModel.clearRecentFiles()
                        }
                    }
                }
                .disabled(viewModel.recentFiles.isEmpty)
            }

            CommandGroup(after: .toolbar) {
                // These post notifications to whichever chart is currently visible.
                Button("Zoom In") {
                    NotificationCenter.default.post(name: .tdmsChartZoomIn, object: nil)
                }
                .keyboardShortcut("=", modifiers: [.command])
                .disabled(viewModel.viewMode != .graph)

                Button("Zoom Out") {
                    NotificationCenter.default.post(name: .tdmsChartZoomOut, object: nil)
                }
                .keyboardShortcut("-", modifiers: [.command])
                .disabled(viewModel.viewMode != .graph)

                Button("Reset Zoom") {
                    NotificationCenter.default.post(name: .tdmsChartResetZoom, object: nil)
                }
                .keyboardShortcut("0", modifiers: [.command])
                .disabled(viewModel.viewMode != .graph)

                Divider()

                Toggle("Cursor", isOn: $chartCursorEnabled)
                    .disabled(viewModel.viewMode != .graph)

                Picker("Chart Style", selection: $chartStyleRawValue) {
                    ForEach(TDMSChartStyle.allCases, id: \.rawValue) { style in
                        Text(style.label).tag(style.rawValue)
                    }
                }
                .disabled(viewModel.viewMode != .graph)

                Picker("Zoom Mode", selection: $chartZoomModeRawValue) {
                    Text("X-Axis Only").tag(TDMSChartZoomMode.xAxisOnly.rawValue)
                    Text("X and Y").tag(TDMSChartZoomMode.xAndY.rawValue)
                }
                .disabled(viewModel.viewMode != .graph)
            }

        }
#endif
    }

#if os(macOS)
    /// The project page. Support, issues and source all live here, so the URL is
    /// written once and reused by the Help menu and the About panel.
    static let repositoryURL = URL(string: "https://github.com/bbergdoll/TDMSee")!

    /// Builds About-panel content including application and build version.
    private func aboutPanelOptions() -> [NSApplication.AboutPanelOptionKey: Any] {
        let bundle = Bundle.main
        let shortVersion = bundle.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "1.0"
        let buildNumber = bundle.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? "1"
        let credits = NSAttributedString(
            string: "TDMS reading by TDMSee's own Swift parser.\n\(Self.repositoryURL.absoluteString)"
        )

        return [
            .applicationVersion: shortVersion,
            .version: "Build \(buildNumber)",
            .credits: credits
        ]
    }
#endif
}
