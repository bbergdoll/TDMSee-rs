# TDMSee privacy policy

Last updated: December 20, 2026

This policy covers the TDMSee desktop app and the `tdmsee` command line tool.

**TDMSee does not collect, send or share any personal information.** It has no accounts,
advertising, analytics or telemetry, and it does not connect to the internet. Your files
are processed on your own computer.

## What TDMSee reads

TDMSee reads the TDMS files you open. It never changes them and never uploads them.

## What TDMSee stores on your computer

- **Settings.** The app keeps one file, `settings.json`, with your chart and inspector
  preferences and the full paths of the last five files you opened. The paths are there
  for the Open Recent menu. The contents of those files are not stored.
- **Exports.** When you export data, TDMSee writes it to the place you choose.
- **Clipboard.** Text is copied or pasted only when you ask for it.

The settings file is in a `TDMSee` folder in your user configuration folder:

| System | Location |
|---|---|
| Windows | `%APPDATA%\TDMSee` (Windows may keep the Microsoft Store version's copy in the app's own private folder) |
| macOS | `~/Library/Application Support/TDMSee` |
| Linux | `$XDG_CONFIG_HOME/TDMSee`, or `~/.config/TDMSee` |

This file is not encrypted; it is protected by your user account like your other files.
To remove the recent file paths, choose **Clear Menu** in Open Recent. To remove all the
settings, close TDMSee and delete the folder.

## Other services

- **Links.** TDMSee's help and About links open GitHub in your web browser, only when you
  click them. [GitHub's privacy statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement)
  applies there, and to downloads from GitHub.
- **Microsoft Store.** If you install TDMSee from the Microsoft Store, Microsoft handles
  the download and updates under the
  [Microsoft Privacy Statement](https://privacy.microsoft.com/privacystatement).
  Depending on your Windows settings, Microsoft may also collect usage and crash
  information, and may share reports about it with the developer. TDMSee does not collect
  or send that information itself.

## Changes and questions

Changes to this policy are published on this page with a new date. If you have a
question, open an issue at <https://github.com/bbergdoll/TDMSee-rs/issues>. Issues are
public, so leave out anything private.
