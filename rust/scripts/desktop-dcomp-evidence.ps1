[CmdletBinding(DefaultParameterSetName = 'Local')]
param(
    [Parameter(ParameterSetName = 'Local')][switch] $RunLocal,
    [Parameter(Mandatory, ParameterSetName = 'Rdp')][switch] $RunRdpDiagnostic,
    [Parameter(ParameterSetName = 'Local')]
    [Parameter(ParameterSetName = 'Rdp')][string] $ProbePath,
    [Parameter(ParameterSetName = 'Local')]
    [Parameter(ParameterSetName = 'Rdp')][string] $EvidenceRoot,
    [Parameter(Mandatory, ParameterSetName = 'Inventory')][switch] $InventoryBlockers,
    [Parameter(ParameterSetName = 'Local')]
    [Parameter(ParameterSetName = 'Inventory')][switch] $ExperimentalIgnoreCuaOverlay,
    [Parameter(ParameterSetName = 'Local')]
    [ValidatePattern('\A[0-9]+,[0-9]+\z')][string] $NominatedClientPosition,
    [Parameter(ParameterSetName = 'Local')][switch] $WitnessIconSelection,
    [Parameter(ParameterSetName = 'Local')][ValidateRange(0, 60)][int] $LaunchDelaySeconds,
    [Parameter(Mandatory, ParameterSetName = 'SelfTest')][switch] $SelfTest
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$durationMs = if ($WitnessIconSelection) { 10000 } else { 3000 }
$experimentalCuaResult = 'EXPERIMENTAL_CUA_OVERLAY_UNVERIFIED'

function Set-RenderResult($Report, [bool] $ChecksPassed, [bool] $Experimental) {
    if ($Experimental) {
        $Report.Result = $experimentalCuaResult
        $Report.DiagnosticOutcome = if ($ChecksPassed) { 'CHECKS_PASSED' } else { 'BLOCKED' }
    } elseif ($ChecksPassed) {
        $Report.Result = 'ROI_MARKER_OBSERVED'
    }
}

function Assert-ExistingWorkerW($ExitCode, $Lines) {
    if ($null -eq $ExitCode -or $ExitCode -ne 0 -or @(@($Lines) -cmatch '^INSPECT_ONLY .*\battach_eligible=true .*\bworkerw_eligible=true composition=NOT_RUN\b').Count -ne 1) {
        throw 'Read-only inspection did not verify an existing eligible WorkerW.'
    }
}

function Assert-ProbeCleanup($ExitCode, $Stdout, $Stderr) {
    $cleanup = @(@($Stdout) -cmatch '^CLEANUP .*\bplacement=below_defview frames=[1-9][0-9]* .*\bchild_destroyed=true\b')
    $summary = @(@($Stdout) -cmatch "^API_SUBMISSIONS_ONLY .*\bplacement=below_defview .*\bpresent_s_ok=[1-9][0-9]* .*\bduration_ms=$durationMs sibling_order_verified=true require_existing_workerw=true parent=Progman child_destroyed=true\b")
    $hostReadback = @(@($Stdout) -cmatch '^READ_ONLY_WORKERW .*\bworkerw_eligible=true\b')
    if ($null -eq $ExitCode -or $ExitCode -ne 0 -or $cleanup.Count -ne 1 -or $summary.Count -ne 1 -or
        $hostReadback.Count -ne 1 -or @($Stderr).Count -ne 0) {
        throw 'Probe exit, successful Present, WorkerW, or owned-window cleanup could not be verified.'
    }
}

function Assert-LiveSample($Sample) {
    if ($Sample.LiveBefore -ne $true -or $Sample.LiveAfter -ne $true) {
        throw 'The probe process was not live throughout the capture.'
    }
    if ($null -eq $Sample.Pixels -or $Sample.Pixels.Total -le 0 -or
        $Sample.Pixels.NewMarker * 10 -lt $Sample.Pixels.Total) {
        throw 'New exact-marker coverage is below 10% of the ROI.'
    }
    if ($Sample.Pixels.OtherChanged -ne 0) {
        throw 'The live ROI is ambiguous because some changes do not match the marker.'
    }
}

function Assert-VisualEvidence($During, $After) {
    if (@($During).Count -ne 2) { throw 'Exactly two live samples are required.' }
    if ($During[0].Phase -ne 'during' -or $During[1].Phase -ne 'during' -or
        $During[0].EndMs -le $During[0].StartMs -or $During[1].EndMs -le $During[1].StartMs -or
        $During[1].StartMs - $During[0].EndMs -lt 200) {
        throw 'The live captures lack independent, ordered timing.'
    }
    foreach ($sample in $During) { Assert-LiveSample $sample }
    if ($After.Phase -ne 'after' -or $After.LiveBefore -ne $false -or $After.LiveAfter -ne $false -or
        $null -eq $After.Pixels -or $After.Pixels.Changed -ne 0) {
        throw 'The post-exit ROI did not verify a return to the baseline.'
    }
}

if ($env:OS -ne 'Windows_NT' -or $PSVersionTable.PSEdition -ne 'Desktop') {
    throw 'Use Windows PowerShell 5.1 (powershell.exe).'
}
$rdp = $PSCmdlet.ParameterSetName -eq 'Rdp' -and $RunRdpDiagnostic.IsPresent
if (-not $SelfTest -and -not $InventoryBlockers -and ((-not $RunLocal -and -not $rdp) -or -not $ProbePath)) {
    throw 'Pass -RunLocal or -RunRdpDiagnostic with -ProbePath for an already-built local probe, or pass -InventoryBlockers or -SelfTest.'
}
if ($WitnessIconSelection -and $NominatedClientPosition -cne '32,0') {
    throw 'The icon witness requires -NominatedClientPosition 32,0.'
}
if ($PSBoundParameters.ContainsKey('LaunchDelaySeconds') -and -not $WitnessIconSelection) {
    throw '-LaunchDelaySeconds requires -WitnessIconSelection.'
}
Add-Type -AssemblyName System.Drawing, Accessibility
if (-not ('YuauyDesktopEvidence' -as [type])) {
    Add-Type -Path (Join-Path $PSScriptRoot 'desktop-dcomp-evidence.cs') -ReferencedAssemblies System.Drawing, System, Accessibility
}

$excludedCuaOverlays = $null
if ($ExperimentalIgnoreCuaOverlay) {
    $excludedCuaOverlays = [System.Collections.Generic.List[YuauyDesktopEvidence+Blocker]]::new()
}

if ($InventoryBlockers) {
    try {
        $inventory = [YuauyDesktopEvidence]::InventoryBlockers($excludedCuaOverlays)
        if ($ExperimentalIgnoreCuaOverlay) {
            ConvertTo-Json -InputObject ([ordered]@{
                Result = $experimentalCuaResult; DiagnosticOutcome = $inventory.Result
                ExcludedCuaOverlays = $excludedCuaOverlays; Inventory = $inventory
            }) -Depth 6
        } else {
            ConvertTo-Json -InputObject $inventory -Depth 5
        }
    } catch {
        $failure = [ordered]@{ Result = 'BLOCKED'; Reason = $_.Exception.GetBaseException().Message }
        if ($ExperimentalIgnoreCuaOverlay) {
            $failure.Result = $experimentalCuaResult
            $failure.DiagnosticOutcome = 'BLOCKED'
            $failure.ExcludedCuaOverlays = $excludedCuaOverlays
        }
        ConvertTo-Json -InputObject $failure -Depth 5
        exit 2
    }
    if ($inventory.Result -eq 'NO_FIT') { exit 2 }
    if ($ExperimentalIgnoreCuaOverlay) { exit 3 }
    return
}

if (-not $PSBoundParameters.ContainsKey('EvidenceRoot')) {
    $EvidenceRoot = Join-Path $PSScriptRoot '..\target\private-evidence'
}

function Get-LocalPath([string] $Path) {
    $full = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Path)
    if ($full -notmatch '^[A-Za-z]:\\' -or [IO.DriveInfo]::new($full.Substring(0, 3)).DriveType -ne 'Fixed') {
        throw 'Probe and evidence paths must be on a local fixed drive.'
    }
    # Check parent entries first so a junction cannot redirect a later lookup.
    $current = $full.Substring(0, 3)
    foreach ($part in ($full.Substring(3) -split '\\')) {
        if (-not $part) { continue }
        $current = Join-Path $current $part
        if (Test-Path -LiteralPath $current) {
            if ((Get-Item -LiteralPath $current -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
                throw 'Probe and evidence paths must not traverse reparse points.'
            }
        }
    }
    return $full
}

function Start-Probe([string] $Exe, [string] $Directory, [string] $Stage, [string] $Arguments) {
    return [YuauyEvidenceProcess]::new($Exe, $Arguments, $Directory, $Stage)
}

function Complete-Probe($Run, $Clock, $DeadlineMs, $State) {
    $process = $Run.Process
    try {
        $remaining = [Math]::Max(0, $DeadlineMs - $clock.ElapsedMilliseconds)
        if (-not $process.WaitForExit([int]$remaining)) {
            $State.TimedOut = $true
            if (-not $process.HasExited) {
                try { $process.Kill() } catch { if (-not $process.HasExited) { throw } }
            }
            if (-not $process.WaitForExit(2000)) { throw 'Timed-out probe process is still running.' }
        }
    } finally {
        $State.Exited = $process.HasExited
        $State.ExitObservedUtc = [DateTime]::UtcNow.ToString('o')
        if ($State.Exited) { $State.ExitCode = $process.ExitCode }
    }
    try { $Run.Drain() } finally {
        if ($State.TimedOut) { throw 'Probe timed out. Normal cleanup is unverified.' }
    }
}

function Assert-SameDesktop($Expected, $Observation) {
    if ($Observation.Topology -cne $Expected.Topology -or
        $Observation.X -ne $Expected.X -or $Observation.Y -ne $Expected.Y -or
        $Observation.Width -ne $Expected.Width -or $Observation.Height -ne $Expected.Height -or
        $Observation.ClientX -ne $Expected.ClientX -or $Observation.ClientY -ne $Expected.ClientY) {
        throw 'Explorer, host bounds, or ROI coordinates changed.'
    }
    [YuauyDesktopEvidence]::AssertSameRdpSession($Expected.Session, $Observation.Session)
}

function Save-Sample([string] $Name, [string] $Phase, [bool] $ExpectLive) {
    $pidToCheck = if ($ExpectLive) { $probe.Id } else { 0 }
    $before = [YuauyDesktopEvidence]::Observe($pidToCheck, $rdp, $desktop, $excludedCuaOverlays)
    Assert-SameDesktop $desktop $before
    $liveBefore = $null -ne $probe -and -not $probe.HasExited
    if ($liveBefore -ne $ExpectLive) { throw "Unexpected probe process state before $Name." }
    $utcStart = [DateTime]::UtcNow.ToString('o')
    $start = $clock.Elapsed.TotalMilliseconds
    $image = [YuauyDesktopEvidence]::Capture($before)
    $keep = $false
    try {
        $end = $clock.Elapsed.TotalMilliseconds
        $utcEnd = [DateTime]::UtcNow.ToString('o')
        $after = [YuauyDesktopEvidence]::Observe($pidToCheck, $rdp, $desktop, $excludedCuaOverlays)
        $liveAfter = $null -ne $probe -and -not $probe.HasExited
        Assert-SameDesktop $desktop $after
        if ($liveAfter -ne $ExpectLive -or $before.ProbeWindow -ne $after.ProbeWindow) {
            throw "Probe process or window changed during $Name."
        }

        $reference = if ($null -eq $baseline) { $image } else { $baseline }
        $pixels = [YuauyDesktopEvidence]::Measure($reference, $image)
        $fileName = "$Name.png"
        $file = Join-Path $runDirectory $fileName
        $image.Save($file, [Drawing.Imaging.ImageFormat]::Png)
        $entry = [ordered]@{
            Phase = $Phase; File = $fileName; Sha256 = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash
            StartUtc = $utcStart; EndUtc = $utcEnd; StartMs = $start; EndMs = $end
            LiveBefore = $liveBefore; LiveAfter = $liveAfter; Window = $before.ProbeWindow
            Pixels = $pixels; NewMarkerFraction = $pixels.NewMarker / $pixels.Total
        }
        if ($rdp) { $entry.Session = $before.Session }
        $report.Samples += $entry
        if ($null -eq $baseline) {
            $keep = $true
            return ,$image
        }
        return $entry
    } finally {
        if (-not $keep) { $image.Dispose() }
    }
}

if ($SelfTest) {
    & (Join-Path $PSScriptRoot 'desktop-dcomp-evidence.tests.ps1')
    return
}

$exe = Get-LocalPath $ProbePath
if ([IO.Path]::GetFileName($exe) -ine 'probe_desktop_dcomp.exe' -or -not [IO.File]::Exists($exe)) {
    throw 'Select the already-built probe_desktop_dcomp.exe.'
}
$root = Get-LocalPath $EvidenceRoot
$runDirectory = Join-Path $root ("dcomp-" + [DateTime]::UtcNow.ToString('yyyyMMddTHHmmssZ') + '-' + [Guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($runDirectory)
$report = [ordered]@{
    SchemaVersion = 1; Result = 'BLOCKED'; Reasons = @(); IconsPreserved = $null
    HostAcceptance = 'BLOCKED'; StartedUtc = [DateTime]::UtcNow.ToString('o')
    WindowsBuild = $null
    ProbePath = $exe; ProbeSha256 = $null; DurationMs = $durationMs
    MarkerRgb = '#F208BF'; MinimumNewMarkerFraction = 0.10
    Desktop = $null; Inspection = $null; Probe = $null; Samples = @()
    OwnedWindowAbsentAfterExit = $null; ProbeCleanupConfirmed = $false; FinishedUtc = $null
}
if ($rdp) { $report.SessionMode = 'RDP_DIAGNOSTIC' }
if ($ExperimentalIgnoreCuaOverlay) { $report.ExcludedCuaOverlays = $excludedCuaOverlays }
if ($WitnessIconSelection) {
    $report.IconSelectionWitness = [ordered]@{
        Provider = 'MSAA'; PointX = 39; PointY = 140; StopwatchFrequency = [Diagnostics.Stopwatch]::Frequency
        LaunchDelaySeconds = $LaunchDelaySeconds; IconListWindow = $null; ChildId = $null
        Bounds = $null; Window = $null; Transition = $null
    }
}
$checksPassed = $false
$clock = [Diagnostics.Stopwatch]::StartNew()
$attachment = $null
$probe = $null
$baseline = $null
$liveWindows = @()
try {
    if ($WitnessIconSelection) {
        . (Join-Path $PSScriptRoot 'desktop-icon-selection-witness.ps1')
    }
    $version = Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
    $report.WindowsBuild = "$($version.CurrentBuildNumber).$($version.UBR)"
    $report.ProbeSha256 = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
    if ($rdp) {
        $desktop = [YuauyDesktopEvidence]::SelectDesktop($rdp)
        $report.Desktop = $desktop
    }
    $report.Inspection = @{ Pid = $null; TimedOut = $false; Exited = $false; ExitCode = $null; ExitObservedUtc = $null }
    $inspectDeadline = $clock.ElapsedMilliseconds + 5000
    $inspection = Start-Probe $exe $runDirectory 'inspect' '--inspect'
    try {
        $report.Inspection.Pid = $inspection.Process.Id
        Complete-Probe $inspection $clock $inspectDeadline $report.Inspection
    } finally { $inspection.Dispose() }
    Assert-ExistingWorkerW $report.Inspection.ExitCode (Get-Content -LiteralPath (Join-Path $runDirectory 'inspect.stdout.txt'))

    if (-not $rdp) {
        if ($PSBoundParameters.ContainsKey('NominatedClientPosition')) {
            $coordinates = $NominatedClientPosition.Split(',')
            $clientX = [int]::Parse($coordinates[0], [Globalization.CultureInfo]::InvariantCulture)
            $clientY = [int]::Parse($coordinates[1], [Globalization.CultureInfo]::InvariantCulture)
            $report.NominatedClientPosition = [ordered]@{ X = $clientX; Y = $clientY }
            $desktop = [YuauyDesktopEvidence]::SelectNominatedConsoleDesktop($clientX, $clientY, $excludedCuaOverlays)
        } else {
            $desktop = [YuauyDesktopEvidence]::SelectDesktop($rdp, $excludedCuaOverlays)
        }
        $report.Desktop = $desktop | Select-Object Topology, ProbeWindow, X, Y, Width, Height, ClientX, ClientY
    }
    if ($WitnessIconSelection) {
        if ($desktop.X -gt 39 -or $desktop.X + $desktop.Width -le 39 -or
            $desktop.Y -gt 140 -or $desktop.Y + $desktop.Height -le 140) {
            throw 'The physical icon point falls outside the mapped probe ROI.'
        }
        $initialIcon = Get-IconWitnessSample 0 $null
        $report.IconSelectionWitness.IconListWindow = $initialIcon.List.ToInt64()
        $report.IconSelectionWitness.ChildId = $initialIcon.Target.ChildId
        $report.IconSelectionWitness.Bounds = $initialIcon.Target.Bounds
        if ($initialIcon.Read.Selected) { throw 'Start with the target icon unselected.' }
        if ($LaunchDelaySeconds -gt 0) {
            Write-Host "Icon witness launch in $LaunchDelaySeconds seconds. Wait for ICON_WITNESS_READY."
            Start-Sleep -Seconds $LaunchDelaySeconds
            $beforeLaunch = Get-IconWitnessSample 0 $initialIcon
            if ($beforeLaunch.Read.Selected) { throw 'The target became selected before launch.' }
        }
    } else {
        $baseline = Save-Sample 'before-1' 'before' $false
        Start-Sleep -Milliseconds 250
        $control = Save-Sample 'before-2' 'before' $false
        if ($control.Pixels.Changed -ne 0) { throw 'ROI baseline is unstable.' }
    }
    Assert-SameDesktop $desktop ([YuauyDesktopEvidence]::Observe(0, $rdp, $desktop, $excludedCuaOverlays))

    $report.Probe = @{ Pid = $null; LaunchRequestedUtc = [DateTime]::UtcNow.ToString('o'); TimedOut = $false; Exited = $false; ExitCode = $null; ExitObservedUtc = $null }
    $launchMs = $clock.ElapsedMilliseconds
    $probeDeadline = $launchMs + $durationMs + 5000
    $arguments = "--attach-modern --duration-ms $durationMs --require-existing-workerw --client-position $($desktop.ClientX) $($desktop.ClientY)"
    $attachment = Start-Probe $exe $runDirectory 'probe' $arguments
    $probe = $attachment.Process
    $report.Probe.Pid = $probe.Id
    $visible = $false
    while (-not $probe.HasExited -and $clock.ElapsedMilliseconds -lt $launchMs + 5000) {
        $visible = [YuauyDesktopEvidence]::ProbeVisible()
        if ($visible) { break }
        Start-Sleep -Milliseconds 50
    }
    if (-not $visible) { throw 'The probe child never became visible within the startup window.' }
    if ($WitnessIconSelection) {
        Watch-IconSelection $initialIcon
    } else {
        Start-Sleep -Milliseconds 200
        $first = Save-Sample 'during-1' 'during' $true
        $liveWindows += $first.Window
        Start-Sleep -Milliseconds 250
        $second = Save-Sample 'during-2' 'during' $true
        $liveWindows += $second.Window
        if ($second.Window -ne $first.Window) { throw 'The owned probe HWND changed between live samples.' }
    }
} catch {
    $report.Reasons += $_.Exception.Message
} finally {
    if ($null -ne $attachment) {
        try {
            Complete-Probe $attachment $clock $probeDeadline $report.Probe
            $stdout = @(Get-Content -LiteralPath (Join-Path $runDirectory 'probe.stdout.txt'))
            $stderr = @(Get-Content -LiteralPath (Join-Path $runDirectory 'probe.stderr.txt'))
            Assert-ProbeCleanup $report.Probe.ExitCode $stdout $stderr
            $report.ProbeCleanupConfirmed = $true

            # Verify named child absence even if no live frame could be scored.
            $postExit = [YuauyDesktopEvidence]::Observe(0, $rdp, $desktop, $excludedCuaOverlays)
            Assert-SameDesktop $desktop $postExit
            if ($WitnessIconSelection -and $null -ne $report.IconSelectionWitness.Window) {
                $liveWindows += $report.IconSelectionWitness.Window
            }
            $report.OwnedWindowAbsentAfterExit = $true
            foreach ($window in $liveWindows) {
                if ([YuauyDesktopEvidence]::IsWindow([IntPtr]::new([long]$window))) {
                    $report.OwnedWindowAbsentAfterExit = $false
                    throw 'A captured probe HWND remains after exit.'
                }
            }
            if ($WitnessIconSelection) {
                if ([YuauyDesktopEvidence]::GetConsoleIconList($postExit) -ne $initialIcon.List) {
                    throw 'The Explorer icon list HWND changed before post-exit readback.'
                }
                if ($null -eq $report.IconSelectionWitness.Transition) {
                    throw 'The live icon selection transition is unverified.'
                }
            } else {
                Start-Sleep -Milliseconds 250
                $after = Save-Sample 'after' 'after' $false
                Assert-VisualEvidence @($report.Samples | Where-Object { $_.Phase -eq 'during' }) $after
            }
            $checksPassed = $report.Reasons.Count -eq 0
        } catch {
            $report.Reasons += $_.Exception.Message
        } finally { $attachment.Dispose() }
    }
    if ($null -ne $baseline) { $baseline.Dispose() }
    $report.FinishedUtc = [DateTime]::UtcNow.ToString('o')
    Set-RenderResult $report $checksPassed $ExperimentalIgnoreCuaOverlay.IsPresent
    if ($WitnessIconSelection) {
        $report.IconSelectionWitness.Outcome = if ($checksPassed) { 'ICON_SELECTION_WITNESSED' } else { 'BLOCKED' }
        if ($checksPassed -and -not $ExperimentalIgnoreCuaOverlay) { $report.Result = 'ICON_SELECTION_WITNESSED' }
    }
    $report | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $runDirectory 'evidence.json') -Encoding UTF8
}

Write-Output "Evidence directory $runDirectory"
$modeLabel = if ($rdp) { ' session_mode=RDP_DIAGNOSTIC' } else { '' }
if ($ExperimentalIgnoreCuaOverlay) { $modeLabel = " diagnostic_outcome=$($report.DiagnosticOutcome)" }
if ($WitnessIconSelection) { $modeLabel += " icon_witness=$($report.IconSelectionWitness.Outcome)" }
Write-Output "$($report.Result) host_acceptance=$($report.HostAcceptance) icons=UNVERIFIED$modeLabel"
if ($WitnessIconSelection) {
    [ordered]@{
        Witness = $report.IconSelectionWitness; Probe = $report.Probe
        ProbeCleanupConfirmed = $report.ProbeCleanupConfirmed
        OwnedWindowAbsentAfterExit = $report.OwnedWindowAbsentAfterExit
    } | ConvertTo-Json -Depth 6 -Compress
}
if (-not $checksPassed) {
    foreach ($reason in $report.Reasons) { Write-Output $reason }
    exit 2
}
if ($ExperimentalIgnoreCuaOverlay) { exit 3 }
