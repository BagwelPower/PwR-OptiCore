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

## Power and performance

### power.high_performance
- Category / risk: Power / Low. Profile: Gaming. Exclusive with the other power plans.
- Windows versions / editions: all supported versions and editions.
- Changes: `PowerSetActiveScheme(8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c)` (High performance).
  If the plan is not listed (some Modern Standby laptops hide it) it is first
  created with `PowerDuplicateScheme` from that GUID.
- Revert: the previous active plan is re-activated; a duplicated plan is deleted.
- What can break: nothing functionally; higher power draw, heat and fan noise,
  shorter battery life. The UI warns on devices with a battery.
- Sources: [powercfg command-line options](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/powercfg-command-line-options)
  (built-in scheme GUIDs, `/duplicatescheme`), [PowerSetActiveScheme](https://learn.microsoft.com/en-us/windows/win32/api/powrprof/nf-powrprof-powersetactivescheme).

### power.ultimate_performance
- Category / risk: Power / Medium. No profile (manual only). Exclusive with the other power plans.
- Windows versions / editions: Windows 10 1803 (build 17134) and later.
  Microsoft introduced it for Windows 10 Pro for Workstations; on other
  editions the template exists but is hidden and must be duplicated.
- Changes: `PowerDuplicateScheme(e9a42b02-d5df-448d-aa00-03f14749eb61)` →
  `PowerSetActiveScheme(<new GUID>)`.
- Revert: previous plan re-activated, the duplicated plan deleted.
- What can break: as High performance, with clearly higher idle power.
  Microsoft notes it is not available on some battery-powered (Modern
  Standby) systems; duplication then fails and the change is rolled back.
- Sources: [Windows 10 April 2018 Update – Ultimate Performance (Windows Experience Blog)](https://blogs.windows.com/windowsexperience/2018/04/30/whats-new-for-it-pros-in-windows-10-version-1803/),
  [powercfg command-line options](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/powercfg-command-line-options).
  **Verify in VM:** that duplication works on Home/Pro and that the friendly
  name of the copy matches the template (used for the status check).

### performance.game_mode
- Category / risk: Performance / Low. Profile: Gaming.
- Windows versions / editions: Windows 10 1703 (build 15063) and later, all editions.
- Changes: `HKCU\Software\Microsoft\GameBar\AutoGameModeEnabled` = `REG_DWORD 1`.
- Revert: previous value (or its absence) restored.
- What can break: nothing known; it only acts while a game runs.
- Status: an absent value is shown as "unknown" — on current builds Game Mode
  is on by default when the value is absent, but this is not documented.
- Sources: [Use Game Mode while gaming on Windows (Microsoft Support)](https://support.microsoft.com/en-us/windows/use-game-mode-while-gaming-on-windows-c9ce6a7d-5b70-4c0d-8d57-2e8d0bcb9ab4).
  The registry value is what Settings → Gaming → Game Mode writes; it is not
  documented by Microsoft. **Verify in VM** by toggling it in Settings and
  watching the value.

### performance.game_dvr_off
- Category / risk: Performance / Low. Profiles: Gaming, Low-end hardware.
- Windows versions / editions: Pro, Enterprise, Education (Policy CSP applicability); greyed on Home.
- Changes: `HKLM\SOFTWARE\Policies\Microsoft\Windows\GameDVR\AllowGameDVR = REG_DWORD 0` ("Not allowed").
- Revert: previous value (normally absent) restored.
- What can break: Win+G recording/broadcasting is unavailable.
- Source: [Policy CSP – ApplicationManagement/AllowGameDVR](https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-applicationmanagement)
  (registry key `Software\Policies\Microsoft\Windows\GameDVR`, value `AllowGameDVR`, 0 = not allowed;
  "The policy is only enforced in Windows 10 for desktop").

### performance.background_apps
- Category / risk: Performance / **Medium**. Profile: Low-end hardware.
- Windows versions / editions: Pro, Enterprise, Education; Windows 10 1703+.
- Changes: `HKLM\SOFTWARE\Policies\Microsoft\Windows\AppPrivacy\LetAppsRunInBackground = REG_DWORD 2` (Force Deny).
- Revert: previous value restored.
- What can break: Store apps do not sync, update live content or notify while closed
  (relevant e.g. for packaged mail/chat apps). Desktop (Win32) programs are not affected.
- Sources: [Policy CSP – Privacy/LetAppsRunInBackground](https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-privacy)
  (0 user in control, 1 force allow, 2 force deny), [Manage connections … – Background apps](https://learn.microsoft.com/en-us/windows/privacy/manage-connections-from-windows-operating-system-components-to-microsoft-services).

## Background programs (memory held while unused)

These do not "free RAM" by force (that is a placebo, see PROJE.md §7); they stop
programs that start or stay in memory although the user is not using them.

### background.edge_startup_boost_off
- Category / risk: Performance / Low. Profiles: Gaming, Low-end hardware.
- Windows versions / editions: all; Microsoft Edge 88+.
- Changes: `HKLM\SOFTWARE\Policies\Microsoft\Edge\StartupBoostEnabled = REG_DWORD 0`.
- Revert: previous value (normally absent) restored.
- What can break: Edge opens a little slower the first time after sign-in. Edge shows
  "Your browser is managed by your organization" while any Edge policy is set.
- Source: [Microsoft Edge policy – StartupBoostEnabled](https://learn.microsoft.com/en-us/deployedge/microsoft-edge-browser-policies/startupboostenabled)
  (mandatory path `SOFTWARE\Policies\Microsoft\Edge`, REG_DWORD; disabled = startup boost off).

### background.edge_background_off
- Category / risk: Performance / Low. Profiles: Gaming, Low-end hardware.
- Windows versions / editions: all; Microsoft Edge 77+.
- Changes: `HKLM\SOFTWARE\Policies\Microsoft\Edge\BackgroundModeEnabled = REG_DWORD 0`.
- Revert: previous value restored.
- What can break: extensions and web notifications do not run while Edge is closed.
  Same "managed by your organization" note as above.
- Source: [Microsoft Edge policy – BackgroundModeEnabled](https://learn.microsoft.com/en-us/deployedge/microsoft-edge-browser-policies/backgroundmodeenabled)
  ("Continue running background apps after Microsoft Edge closes"; disabled = background mode off).

### background.widgets_off
- Category / risk: Performance / Low. Profiles: Low-end hardware, Privacy.
- Windows versions / editions: Windows 11 21H2 (22000)+, Pro, Enterprise, Education
  (Policy CSP applicability; Home is not listed, so it is greyed there).
- Changes: `HKLM\SOFTWARE\Policies\Microsoft\Dsh\AllowNewsAndInterests = REG_DWORD 0` ("Not allowed").
- Revert: previous value restored.
- What can break: the Widgets board and its taskbar button are gone.
- Source: [Policy CSP – NewsAndInterests/AllowNewsAndInterests](https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-newsandinterests)
  (registry key `Software\Policies\Microsoft\Dsh`, value `AllowNewsAndInterests`, 0 = not allowed).

### background.news_interests_off
- Category / risk: Performance / Low. Profiles: Low-end hardware, Privacy.
- Windows versions / editions: Windows 10 Pro, Business, Enterprise, Education (Policy CSP table:
  not Home, not Windows 11).
- Changes: `HKLM\SOFTWARE\Policies\Microsoft\Windows\Windows Feeds\EnableFeeds = REG_DWORD 0`.
- Revert: previous value restored.
- What can break: the news and weather button on the taskbar is removed.
- Sources: [Policy CSP – Feeds/FeedsEnabled](https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-feeds)
  (0 = turned off completely; ADMX `Feeds.admx`, "Enable news and interests on the taskbar").
  The CSP page gives no registry path; the value `EnableFeeds` under
  `SOFTWARE\Policies\Microsoft\Windows\Windows Feeds` is the one written by that Group Policy
  setting, as used by the CIS Windows 10 benchmark item "Enable news and interests on the taskbar".
  **To verify on the Windows 10 VM** with `gpedit.msc` before release.

## Visual effects

Both use `SystemParametersInfoW` with `SPIF_UPDATEINIFILE | SPIF_SENDCHANGE`
(documented: applied immediately, stored in the user profile, broadcast with
`WM_SETTINGCHANGE`). Each changed setting's previous value is journaled and
restored the same way. Value passing per the documentation: the
`SPI_SET*` actions in the 0x1000 range take the BOOL in `pvParam`,
`SPI_SETDRAGFULLWINDOWS` in `uiParam`, `SPI_SETANIMATION` an `ANIMATIONINFO`.
Font smoothing (ClearType) is never touched.
Source: [SystemParametersInfoW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-systemparametersinfow).

### visual.reduce_animations
- Category / risk: Visual / Low. Profile: Low-end hardware.
- Windows versions / editions: all.
- Changes (each to FALSE): `SPI_SETCLIENTAREAANIMATION` (also Settings →
  Accessibility → Visual effects → Animation effects), `SPI_SETANIMATION`
  (minimise/maximise), `SPI_SETMENUANIMATION`, `SPI_SETMENUFADE`,
  `SPI_SETSELECTIONFADE`, `SPI_SETCOMBOBOXANIMATION`,
  `SPI_SETLISTBOXSMOOTHSCROLLING`, `SPI_SETTOOLTIPANIMATION`, `SPI_SETTOOLTIPFADE`.
- Revert: each setting back to its recorded value.
- What can break: nothing; the interface looks less smooth.

### visual.best_performance
- Category / risk: Visual / Low. No profile (manual).
- Changes: everything in `visual.reduce_animations`, plus `SPI_SETCURSORSHADOW`,
  `SPI_SETDROPSHADOW` and `SPI_SETDRAGFULLWINDOWS` to FALSE.
- Revert: each setting back to its recorded value.
- What can break: nothing; windows have no shadows and show an outline while
  dragging.
- Not included (registry-only, need sign-out, small effect): taskbar
  animations, Aero Peek, thumbnails instead of icons.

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

## Background tasks and services of other programs (Startup page, journaled)

Scheduled tasks and services installed by other programs (updaters, helpers,
"agents") run in the background without appearing in Task Manager's Startup tab.

- Listed: tasks outside the `\Microsoft` Task Scheduler folder whose program is not
  published by "Microsoft Windows"; Win32 services with start type **Automatic** whose
  program is outside the Windows folder, is not `svchost.exe` and whose publisher is not
  Microsoft. Services this application set to Manual stay listed so they can be turned
  back on.
- Turning off: a task is disabled (`IRegisteredTask::put_Enabled(FALSE)`); a service's
  start type goes from Automatic to **Manual** (`ChangeServiceConfigW`, never Disabled),
  so the program can still start it when it needs it. Services are not stopped; the
  change takes effect after a restart. Both are journal entries and can be undone.
- Never changed (shown greyed with the reason): security software (publisher or name of a
  known security vendor) and browser updaters (Edge, Chrome, Firefox maintenance service,
  Brave, Opera), because they deliver security fixes (PROJE.md §4.7).
- Updaters (name or program contains "update") are allowed but carry a warning that the
  program will no longer update itself, security fixes included.
- What can break: a feature of the program that relied on its service or task (e.g. a
  vendor's control panel, automatic sync). The card says to turn it back on if that happens.
- Publisher is the `CompanyName` of the program's version resource (not a signature check);
  it is only used to hide Windows/Microsoft items and to protect security products.
- Sources: [Task Scheduler – IRegisteredTask](https://learn.microsoft.com/en-us/windows/win32/api/taskschd/nn-taskschd-iregisteredtask),
  [EnumServicesStatusExW](https://learn.microsoft.com/en-us/windows/win32/api/winsvc/nf-winsvc-enumservicesstatusexw),
  [ChangeServiceConfigW](https://learn.microsoft.com/en-us/windows/win32/api/winsvc/nf-winsvc-changeserviceconfigw).

## Cleanup (irreversible, not journaled)

| Target | Location (Known Folder based) | Rule |
|---|---|---|
| User temp | `%LOCALAPPDATA%\Temp` | recursive, files unchanged ≥ 24 h |
| Windows temp | `%WINDIR%\Temp` | recursive, files unchanged ≥ 24 h |
| Thumbnail cache | `%LOCALAPPDATA%\Microsoft\Windows\Explorer\thumbcache_*.db` | not recursive |
| Error reports | `%ProgramData%\Microsoft\Windows\WER\ReportArchive`, `ReportQueue` | recursive, ≥ 24 h |
| Browser caches | `%LOCALAPPDATA%\{Google\Chrome, Microsoft\Edge, BraveSoftware\Brave-Browser}\User Data\{Default, Profile *, Guest Profile}\{Cache, Code Cache, GPUCache}`; `%LOCALAPPDATA%\Mozilla\Firefox\Profiles\*\cache2` | recursive, any age; a browser whose program is running is skipped entirely. Only these cache folders: cookies, history, logins, bookmarks and settings live elsewhere in the profile and are never touched (covered by a test). |
| Shader caches | `%LOCALAPPDATA%\D3DSCache`, `NVIDIA\DXCache`, `NVIDIA\GLCache`, `AMD\DxCache`, `AMD\GLCache`, `AMD\VkCache`, `Intel\ShaderCache` | recursive, any age, files in use skipped; **not pre-selected** (games rebuild them and may stutter once). |
| Recycle Bin | all fixed drives | `SHQueryRecycleBinW` per drive for the size, `SHEmptyRecycleBinW(NULL, NULL, SHERB_NOCONFIRMATION \| SHERB_NOPROGRESSUI \| SHERB_NOSOUND)` to empty (the app asks first). Disabled when running as another administrator (the API only empties the process user's bins). Sources: [SHEmptyRecycleBinW](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-shemptyrecyclebinw), [SHQueryRecycleBinW](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-shqueryrecyclebinw). |

Safety: roots must end in the expected folder name and must not be links;
links/junctions inside are never followed or deleted; each file is re-checked
(same modification time, still a regular file) right before deletion; files in
use are skipped and counted; empty sub-folders are removed, roots never.
`%TEMP%`/`%TMP%` are deliberately not used (user-controlled environment of an
elevated process). Prefetch is **not** cleaned (PROJE.md §7). Windows Update files,
the Delivery Optimization cache and `Windows.old` are **not** cleaned either: they belong to
Windows Update / rollback, which this application does not touch (PROJE.md §4.7).

## Privacy

Main sources:
[Manage connections from Windows operating system components to Microsoft services](https://learn.microsoft.com/en-us/windows/privacy/manage-connections-from-windows-operating-system-components-to-microsoft-services)
(sections 18.1 Advertising ID, 18.16 Feedback & diagnostics, 18.22 Activity History),
[Configure Windows diagnostic data in your organization](https://learn.microsoft.com/en-us/windows/privacy/configure-windows-diagnostic-data-in-your-organization),
[Policy CSP – System/AllowTelemetry](https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-system).

### privacy.advertising_id
- Category / risk: Privacy / Low. Profiles: Balanced, Privacy.
- Windows versions / editions: all.
- Changes: `HKLM\SOFTWARE\Policies\Microsoft\Windows\AdvertisingInfo\DisabledByGroupPolicy = REG_DWORD 1`
  (Group Policy "Turn off the advertising ID", documented in section 18.1).
- Revert: previous value (normally absent) restored.
- What can break: nothing; Settings shows the option as managed.

### privacy.tailored_experiences
- Category / risk: Privacy / Low. Profiles: Balanced, Privacy.
- Windows versions / editions: Windows 10 1703+.
- Changes: `HKCU\SOFTWARE\Policies\Microsoft\Windows\CloudContent\DisableTailoredExperiencesWithDiagnosticData = REG_DWORD 1`
  (user Group Policy "Do not use diagnostic data for tailored experiences", section 18.16).
- Revert: previous value restored. Per user (see the different-administrator warning).

### privacy.activity_history
- Category / risk: Privacy / Low. Profile: Privacy.
- Windows versions / editions: Windows 10 1803+.
- Changes: `HKLM\SOFTWARE\Policies\Microsoft\Windows\System`: `EnableActivityFeed`,
  `PublishUserActivities`, `UploadUserActivities` = `REG_DWORD 0` (section 18.22).
- Revert: previous values restored.

### privacy.telemetry_required
- Category / risk: Privacy / Low. Profile: Privacy. Offered on Home, Pro and other non-Enterprise editions.
- Changes: `HKLM\SOFTWARE\Policies\Microsoft\Windows\DataCollection\AllowTelemetry = REG_DWORD 1` (Required / Basic).
- Why not 0: Policy CSP – "This value is only supported on Enterprise,
  Education, and Server editions … Using this setting on other devices is
  equivalent to setting the value of 1." The UI says so.
- Revert: previous value restored. Status: Applied when the value is ≤ 1.

### privacy.telemetry_off
- Category / risk: Privacy / Medium (Microsoft: "not recommended"). Profile: Privacy.
- Windows versions / editions: Enterprise, Education, Server only (otherwise greyed with reason).
- Changes: same value, `REG_DWORD 0` (Security / diagnostic data off).
- Revert: previous value restored.

### privacy.diagtrack_service
- Category / risk: Privacy / **Medium**. Profile: Privacy.
- Changes: service `DiagTrack` ("Connected User Experiences and Telemetry")
  start type → Disabled, then stopped.
- Revert: start type restored first, then the service is started again if it was running.
- **Not documented by Microsoft** as a supported configuration (the
  diagnostic-data article only names the component). May affect Windows
  Insider and features that depend on diagnostic data. Windows Update and
  Defender do not depend on it.
- Not touched: `dmwappushservice` and other services (service optimisation is out of scope for 0.1).

### privacy.telemetry_tasks
- Category / risk: Privacy / **Medium**. Profile: Privacy.
- Changes: disables, when present:
  `\Microsoft\Windows\Application Experience\Microsoft Compatibility Appraiser`,
  `\Microsoft\Windows\Application Experience\ProgramDataUpdater`,
  `\Microsoft\Windows\Customer Experience Improvement Program\Consolidator`,
  `\Microsoft\Windows\Customer Experience Improvement Program\UsbCeip`.
  Missing tasks are skipped (ProgramDataUpdater no longer exists on recent builds).
- Revert: each task re-enabled.
- **Not documented by Microsoft.** The Compatibility Appraiser feeds the
  feature-update compatibility check; disabling it can delay that check.
- **Verify in VM:** that an elevated administrator can change these tasks
  (some tasks under `\Microsoft\Windows` are protected on some builds; the
  change then fails and is rolled back).

## Maintenance

### maintenance.weekly_cleanup
- Category / risk: Cleanup / **Medium** (deletes files on its own). No profile.
- Windows versions / editions: all. Offered only when `pwr-opticore-cli.exe`
  is next to the app **and** under `%ProgramFiles%` (the task starts it
  elevated without a UAC prompt, so it must not be in a user-writable
  folder). Unavailable when running as another administrator.
- Changes: registers the Task Scheduler task `\PwR-OptiCore weekly maintenance`
  (`ITaskFolder::RegisterTask`, `TASK_CREATE`, Task Scheduler 1.2 XML):
  weekly Sunday 12:00 with `StartWhenAvailable`, principal = the signed-in
  administrator, `InteractiveToken`, `HighestAvailable`, not on battery,
  1 hour limit; action `pwr-opticore-cli.exe maintenance`.
- The maintenance run cleans user Temp, Windows Temp and error reports with
  the Cleanup page rules (24 h age, links never followed, locked files
  skipped). Never the Recycle Bin, never tweaks.
- Revert: the task is deleted. An existing task with the same name that the
  app did not create is never overwritten (apply fails instead).
- What can break: nothing; a console window may flash when it runs.
- Sources: [ITaskFolder::RegisterTask](https://learn.microsoft.com/en-us/windows/win32/api/taskschd/nf-taskschd-itaskfolder-registertask),
  [Task Scheduler schema](https://learn.microsoft.com/en-us/windows/win32/taskschd/task-scheduler-schema).

## Preinstalled apps (not journaled; reinstall link instead)

- API: `Windows.Management.Deployment.PackageManager` —
  `FindPackagesByUserSecurityId("")` (current user; frameworks and resource
  packages skipped) and `RemovePackageAsync(fullName)` (current user only;
  other accounts and the provisioned copy are not touched).
  Sources: [PackageManager.RemovePackageAsync](https://learn.microsoft.com/en-us/uwp/api/windows.management.deployment.packagemanager.removepackageasync),
  [FindPackagesForUser](https://learn.microsoft.com/en-us/uwp/api/windows.management.deployment.packagemanager.findpackagesforuser).
- Allow-list only (`crates/opticore-core/src/apps.rs`): Microsoft consumer
  apps (News, Weather, Finance, Sports, Get Help, Tips, Solitaire, Office
  hub, People, Feedback Hub, Maps, Movies & TV, Mixed Reality Portal,
  Skype, 3D Viewer, Print 3D, Paint 3D, To Do, Power Automate, Cortana,
  Dev Home, Family, Clipchamp) and promotional third-party apps (Spotify,
  Disney+, Prime Video, Netflix, TikTok, king.com games, Facebook).
- Never offered: the Store, App Installer, Windows Security, Edge, Photos,
  Calculator, Notepad, Paint, Terminal, Media Player, frameworks — anything
  not on the list.
- Undo: not possible through the journal. The package family name is
  recorded in `removed-apps.json` **before** removal; the UI offers
  `ms-windows-store://pdp/?PFN=<family>` to reinstall from the Store.
- Unavailable when running as another administrator (the API acts on the
  process user).
- Effect: frees disk space and stops those apps' background activity and
  updates; it does not make Windows itself faster.

## Services (start type only)

Source for both: [Guidance on disabling system services on Windows Server with Desktop Experience](https://learn.microsoft.com/en-us/windows-server/security/windows-services/security-guidelines-for-disabling-system-services-in-windows-server)
(written for Windows Server 2016; the guidance says it "only applies to Windows Server 2016 with Desktop Experience, unless you're using it as a desktop replacement for end-users").
We only move services from Automatic to **Manual** — never Disabled, never
stopped — and only for entries the guidance marks "OK to disable".
Services with "No guidance" (e.g. TrkWks) or performance folklore (SysMain,
Windows Search) are intentionally not included.

### services.maps_broker_manual
- Category / risk: Performance / Low. Profile: Low-end hardware.
- Changes: service `MapsBroker` (Downloaded Maps Manager) start type Automatic (delayed) → Manual.
  Guidance: "OK to disable"; "This service is started on-demand by applications accessing downloaded maps."
- Revert: previous start type (and delayed flag) restored.
- Effect: one service fewer after start-up; small.

### services.pca_manual
- Category / risk: Performance / **Medium**. No profile.
- Changes: service `PcaSvc` (Program Compatibility Assistant) start type Automatic → Manual.
  Guidance: "OK to disable"; "If you stop this service, PCA stops working."
- Revert: previous start type restored.
- What can break: no compatibility help for old programs.
