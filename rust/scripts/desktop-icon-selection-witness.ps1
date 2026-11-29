# Dot-sourced only by the console evidence controller's explicit witness mode.
function Get-IconWitnessSample([int] $ProbePid, $Expected) {
    $before = [YuauyDesktopEvidence]::Observe($ProbePid, $false, $desktop, $excludedCuaOverlays)
    Assert-SameDesktop $desktop $before
    if ($ProbePid -ne 0) {
        if ($probe.HasExited) { throw 'The probe exited before the UIA read.' }
        if ($null -eq $report.IconSelectionWitness.Window) {
            $report.IconSelectionWitness.Window = $before.ProbeWindow
        }
        if ($before.ProbeWindow -ne $report.IconSelectionWitness.Window) {
            throw 'The live probe HWND changed during the selection witness.'
        }
    }
    $list = [YuauyDesktopEvidence]::GetConsoleIconList($before)
    if ($null -ne $Expected -and $list -ne $Expected.List) {
        throw 'The Explorer icon list HWND changed.'
    }
    $explorerPid = [YuauyDesktopEvidence]::GetObservedExplorerPid($before)
    try {
        $root = [System.Windows.Automation.AutomationElement]::FromHandle($list)
        $info = $root.Current
        if ($info.ProcessId -ne $explorerPid -or $info.NativeWindowHandle -ne $list.ToInt32()) {
            throw 'UIA root identity mismatch.'
        }
        $kind = [System.Windows.Automation.PropertyCondition]::new(
            [System.Windows.Automation.AutomationElement]::ControlTypeProperty,
            [System.Windows.Automation.ControlType]::ListItem)
        $items = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, $kind)
        $matchesAtPoint = @(
            foreach ($item in $items) {
                $itemInfo = $item.Current
                $bounds = $itemInfo.BoundingRectangle
                if (-not $itemInfo.IsOffscreen -and
                    $bounds.Left -le 39 -and 39 -lt $bounds.Right -and
                    $bounds.Top -le 140 -and 140 -lt $bounds.Bottom) {
                    [pscustomobject]@{ Item = $item; Owner = $itemInfo.ProcessId; Bounds = $bounds }
                }
            }
        )
    } catch {
        throw 'UIA could not read items from the verified Explorer icon list.'
    }
    if ($matchesAtPoint.Count -ne 1 -or $matchesAtPoint[0].Owner -ne $explorerPid) {
        throw 'UIA did not identify exactly one Explorer icon at physical point (39,140).'
    }
    $target = $matchesAtPoint[0]
    try {
        $runtimeId = $target.Item.GetRuntimeId() -join ','
        $pattern = $null
        $supported = $target.Item.TryGetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern, [ref] $pattern)
    } catch {
        throw 'UIA could not read the nominated icon identity or selection pattern.'
    }
    if (-not $runtimeId -or -not $supported) {
        throw 'UIA did not expose the nominated icon identity and selection pattern.'
    }
    if ($null -ne $Expected -and ($runtimeId -cne $Expected.RuntimeId -or -not $target.Bounds.Equals($Expected.Bounds))) {
        throw 'The nominated icon identity or physical rectangle changed.'
    }
    try {
        $startUtc = [DateTime]::UtcNow.ToString('o')
        $startTicks = $clock.ElapsedTicks
        $selected = $pattern.Current.IsSelected
        $endTicks = $clock.ElapsedTicks
        $endUtc = [DateTime]::UtcNow.ToString('o')
    } catch {
        throw 'UIA could not read the nominated icon selected state.'
    }
    $after = [YuauyDesktopEvidence]::Observe($ProbePid, $false, $desktop, $excludedCuaOverlays)
    Assert-SameDesktop $desktop $after
    if ([YuauyDesktopEvidence]::GetConsoleIconList($after) -ne $list -or
        $after.ProbeWindow -ne $before.ProbeWindow -or ($ProbePid -ne 0 -and $probe.HasExited)) {
        throw 'The icon list or live probe identity changed across the UIA read.'
    }
    return @{
        List = $list; RuntimeId = $runtimeId; Bounds = $target.Bounds
        Read = [ordered]@{
            Selected = $selected; StartTicks = $startTicks; EndTicks = $endTicks
            StartUtc = $startUtc; EndUtc = $endUtc
        }
    }
}

function Watch-IconSelection($Initial) {
    $last = Get-IconWitnessSample $probe.Id $Initial
    if ($last.Read.Selected) { throw 'The target must still be unselected at the first live read.' }
    Write-Host 'ICON_WITNESS_READY. Single-click the desktop at physical (39,140) now.'
    while (-not $probe.HasExited -and $clock.ElapsedMilliseconds -lt $probeDeadline) {
        Start-Sleep -Milliseconds 50
        if ($probe.HasExited) { break }
        $current = Get-IconWitnessSample $probe.Id $Initial
        if ($current.Read.Selected) {
            if ($last.Read.EndTicks -ge $current.Read.StartTicks) {
                throw 'The selected-state reads lack ordered monotonic timing.'
            }
            $report.IconSelectionWitness.Transition = [ordered]@{
                LastUnselected = $last.Read; FirstSelected = $current.Read
            }
            return
        }
        $last = $current
    }
    throw 'No verified unselected-to-selected transition was observed during the live probe.'
}
