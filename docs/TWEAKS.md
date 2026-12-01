# Tweaks — technical reference

Every optimisation shipped in PwR OptiCore is documented here: what it changes
(registry paths, services, scheduled tasks), on which Windows versions and
editions it applies, its risk level, how it is reverted, and the sources that
back up its effect. A tweak is only added to the code after it has an entry
here (see PROJE.md §1 "Plasebo yok" and §7).

## Entry template

```
### <tweak id>
- Category / risk:
- Windows versions / editions:
- Changes (exact paths, value names, types, old → new):
- Revert:
- What can break:
- Sources:
```

_No tweaks yet — they arrive from stage 4 on._

---

## Startup manager (not a catalogue tweak, but journaled the same way)

- **Sources:** `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`,
  `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Run`,
  `HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run`, the user
  Startup folder (`FOLDERID_Startup`) and the common Startup folder
  (`FOLDERID_CommonStartup`).
- **Disable mechanism (same as Task Manager):** a REG_BINARY value with the
  item's name under `...\CurrentVersion\Explorer\StartupApproved\Run`
  (`Run32` for the WOW6432Node key, `StartupFolder` for the folders), in HKCU
  or HKLM matching the source. The Run value / shortcut is never touched.
- **Value format — undocumented by Microsoft.** Observed behaviour, confirmed
  by several independent write-ups but *not* by official documentation:
  12 bytes; first byte `0x02` = enabled, `0x03` = disabled (Windows also
  writes `0x06`/`0x07`). We treat an odd first byte as disabled. When
  disabling we write `03 00 00 00` + the current time as FILETIME; when
  enabling, `02` + eleven zero bytes. The meaning of the trailing 8 bytes is
  not confirmed. **Must be checked against Task Manager in the VM.**
- **Undo:** if the current state was set by us, toggling back reverts the
  journal entry (the original value, or its absence, is restored exactly).
- **Protected:** `SecurityHealthSystray.exe` / `MSASCuiL.exe` (Windows
  Security) are shown but cannot be changed (PROJE.md §4.7).
- **"Estimated impact":** only real data — Diagnostics-Performance event 101
  ("application caused a slow start-up") with `Name`, `TotalTime`,
  `DegradationTime`. Field names from third-party references, not Microsoft
  documentation; verify in the VM. Without such an event we say "not
  recorded" instead of guessing.
- Sources: [hexacorn: Beyond good ol' Run key, Part 104](https://www.hexacorn.com/blog/?p=5992),
  [Windows Incident Response: StartupApproved\Run](https://windowsir.blogspot.com/2022/07/startupapprovedrun-pt-ii.html),
  [Diagnostics-Performance event 101 fields](https://detection-wiki-dev.pages.dev/microsoft-windows-diagnostics-performance/101),
  [EventLog XP: boot performance diagnostics](https://eventlogxp.com/blog/windows-boot-performance-diagnostics-part-2).

## Cleanup (irreversible, not journaled)

| Target | Location (Known Folder based) | Rule |
|---|---|---|
| User temp | `%LOCALAPPDATA%\Temp` | recursive, files unchanged ≥ 24 h |
| Windows temp | `%WINDIR%\Temp` | recursive, files unchanged ≥ 24 h |
| Thumbnail cache | `%LOCALAPPDATA%\Microsoft\Windows\Explorer\thumbcache_*.db` | not recursive |
| Error reports | `%ProgramData%\Microsoft\Windows\WER\ReportArchive`, `ReportQueue` | recursive, ≥ 24 h |

Safety: roots must end in the expected folder name and must not be links;
links/junctions inside are never followed or deleted; each file is re-checked
(same modification time, still a regular file) right before deletion; files in
use are skipped and counted; empty sub-folders are removed, roots never.
`%TEMP%`/`%TMP%` are deliberately not used (user-controlled environment of an
elevated process). Prefetch is **not** cleaned (PROJE.md §7).
