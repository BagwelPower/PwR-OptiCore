# Changelog

All notable changes. Versions follow [Semantic Versioning](https://semver.org/).

## 1.0.0-rc.1 — first release candidate

### Features
- **Overview:** hardware, Windows version and edition, current usage
  (memory excluding the app itself), programs using the most memory,
  last boot time and boot history from the Windows Event Log,
  recommended profile with reasons, before/after report across a restart.
- **Startup:** Run keys and Startup folders with publisher and recorded
  boot impact; enable/disable the Task Manager way; Windows Security items
  protected.
- **Performance:** High/Ultimate Performance power plans, Game Mode,
  Game DVR, background Store apps, visual effects (applied immediately),
  two services to Manual.
- **Cleanup:** temp folders, thumbnail cache, error reports, Recycle Bin
  (size shown and confirmed first); weekly automatic cleanup task;
  removal of preinstalled Store apps from a reviewed list with Store links
  to reinstall.
- **Privacy:** advertising ID, tailored experiences, activity history,
  diagnostic data level (honest per edition), DiagTrack, telemetry tasks.
- **Profiles:** Balanced, Gaming, Low-end, Privacy; editable list;
  restore point; export/import of profile files.
- **Undo:** every change journaled before it is made; undo one or all;
  history; automatic rollback on errors and after crashes.
- **Command line:** `pwr-opticore-cli` with the same rules.
- **Updates:** at start-up (can be turned off) and from Settings, the
  public release list on GitHub is checked; a banner offers the new
  version. Nothing is downloaded or installed without the user.
- Turkish and English, light/dark theme, keyboard navigation, software
  rendering fallback, diagnostic report, crash message.

### Security
- Data folder owned by Administrators and writable only by administrators;
  untrusted pre-existing folders are quarantined; journal entries not
  written by an elevated process are ignored.
- Per-user changes go to the signed-in user when another administrator
  approved the UAC prompt.
- The only network access is the update check (an HTTPS GET of the public
  GitHub releases list through Windows' own WinHTTP; nothing about the
  computer is sent). Download links are accepted only if they point to the
  project's own GitHub releases.
