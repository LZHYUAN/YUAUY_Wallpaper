# Dot-sourced only by the console evidence controller's explicit witness mode.
function Get-IconWitnessSample([int] $ProbePid, $Expected) {
    $before = [YuauyDesktopEvidence]::Observe($ProbePid, $false, $desktop, $excludedCuaOverlays)
    Assert-SameDesktop $desktop $before
    if ($ProbePid -ne 0) {
        if ($probe.HasExited) { throw 'The probe exited before the MSAA read.' }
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
    $expectedTarget = if ($null -ne $Expected) { $Expected.Target }
    $witness = $report.IconSelectionWitness
    $sample = [YuauyDesktopEvidence]::ReadIconSelection(
        $before, $list, $expectedTarget, $witness.PointX, $witness.PointY, $clock)
    $after = [YuauyDesktopEvidence]::Observe($ProbePid, $false, $desktop, $excludedCuaOverlays)
    Assert-SameDesktop $desktop $after
    if ([YuauyDesktopEvidence]::GetConsoleIconList($after) -ne $list -or
        $after.ProbeWindow -ne $before.ProbeWindow -or ($ProbePid -ne 0 -and $probe.HasExited)) {
        throw 'The icon list or live probe identity changed across the MSAA read.'
    }
    if ($ProbePid -ne 0 -and $clock.ElapsedMilliseconds -ge $probeDeadline) {
        throw 'The witness deadline elapsed during the MSAA read.'
    }
    return @{
        List = $list; Target = $sample.Target
        Read = [ordered]@{
            Selected = $sample.Selected; StartTicks = $sample.StartTicks; EndTicks = $sample.EndTicks
            StartUtc = $sample.StartUtc; EndUtc = $sample.EndUtc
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
