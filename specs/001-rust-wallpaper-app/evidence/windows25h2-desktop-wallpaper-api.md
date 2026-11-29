# Windows 11 desktop wallpaper API diagnostic

On build `26200.9974`, the controlled Explorer restart after Lively exited left Progman without a direct WorkerW. The read-only recheck more than 60 seconds after the restart still reported `direct_WorkerW_absent` and `workerw_eligible=false`. The bounded recovery and cold-start probes both skipped and cleaned up as designed. [Independent-host restart evidence](windows25h2-existing-workerw-dcomp-2026-11-28.md#independent-host-restart-and-cold-start-result-2026-11-29).

`IDesktopWallpaper` manages wallpaper images and slideshows. Its documented interface has no desktop HWND creation or discovery contract. Microsoft limits Active Desktop to Windows XP or earlier. Independent WorkerW initialization therefore remains unresolved through these interfaces. [IDesktopWallpaper](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nn-shobjidl_core-idesktopwallpaper), [Active Desktop](https://learn.microsoft.com/en-us/windows/win32/lwef/active-desktop-interface).

A same-path experiment would need to establish Picture mode before the call and preserve the rest of the personalization state. `GetStatus` reports slideshow flags and `GetWallpaper` reports the displayed image path. Neither has a documented way to tell whether an image path comes from Picture mode or Windows Spotlight. The setter is documented to enable a disabled background, and its contract gives no same-path refresh or state-preservation guarantee. Even an exact, readable path therefore leaves eligibility unverified. The diagnostic provides inspection only. [Background modes](https://support.microsoft.com/en-au/windows/experience/personalization/change-the-desktop-background-in-windows), [GetStatus](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-idesktopwallpaper-getstatus), [GetWallpaper](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-idesktopwallpaper-getwallpaper), [Enable](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-idesktopwallpaper-enable), [SetWallpaper](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-idesktopwallpaper-setwallpaper).

## Read-only collection

The following commands are for a future local Windows session. Run from `rust/`.

```powershell
cargo run --locked --offline --target x86_64-pc-windows-msvc --bin probe_desktop_dcomp -- --inspect
cargo run --locked --offline --target x86_64-pc-windows-msvc --features wallpaper-diagnostic --bin probe_wallpaper -- --inspect
```

The first command reports existing WorkerW topology without attaching. The second activates `IDesktopWallpaper` locally, reads the status flags, requires exactly one registered monitor with a nonempty attached rectangle, and queries `GetWallpaper(NULL)` for the displayed path. Detached monitors can count toward the registration total, so those configurations may skip. A nonempty path is printed locally. For a regular file on a fixed drive, the probe reads one byte to check access and skips paths with reparse points or offline or recall attributes. That read establishes file access only. [GetMonitorDevicePathCount](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-idesktopwallpaper-getmonitordevicepathcount), [GetMonitorRECT](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-idesktopwallpaper-getmonitorrect).

Exit `0` means the read-only wallpaper inventory completed, `2` means the inventory skipped, and `1` means a usage or API error. `refresh_eligibility=UNVERIFIED` applies even after exit `0`. This probe has no write mode, so the topology command supplies baseline evidence only. No Windows run or refresh result was collected for this change.
