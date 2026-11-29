# Invoked by desktop-dcomp-evidence.ps1 -SelfTest. All images are in memory.
$ErrorActionPreference = 'Stop'
$count = 0

function Assert-Blocked($Expected, [scriptblock] $Action) {
    try { & $Action } catch {
        if ($_.Exception.Message -like "*$Expected*") { return }
        throw
    }
    throw "Expected a blocker containing '$Expected'."
}

function New-RdpSessionFixture {
    $session = [YuauyDesktopEvidence+RdpSession]::new()
    $session.CallerSessionId = 1
    $session.ExplorerSessionId = 1
    $session.ProbeSessionId = 1
    $session.ConnectState = 0
    $session.Protocol = 2
    $session.LockState = 1
    $session.LogonTime = 100
    $session.ConnectTime = 200
    return $session
}

$controller = Join-Path $PSScriptRoot 'desktop-dcomp-evidence.ps1'
$sets = (Get-Command $controller).ParameterSets
$defaultSet = $sets | Where-Object IsDefault
if ($defaultSet.Name -ne 'Local' -or 'RunRdpDiagnostic' -in $defaultSet.Parameters.Name) {
    throw 'The default controller path must be console-only.'
}
$rdpSet = $sets | Where-Object Name -eq 'Rdp'
$rdpSwitch = $rdpSet.Parameters | Where-Object Name -eq 'RunRdpDiagnostic'
if (-not $rdpSwitch.IsMandatory -or 'RunLocal' -in $rdpSet.Parameters.Name) {
    throw 'The RDP diagnostic must have a separate, required opt-in switch.'
}
Assert-Blocked '-RunLocal or -RunRdpDiagnostic' { & $controller -ProbePath 'fixture.exe' }
Assert-Blocked '-RunLocal or -RunRdpDiagnostic' { & $controller -RunRdpDiagnostic:$false -ProbePath 'fixture.exe' }
$count += 4

$nominationSets = @($sets | Where-Object { 'NominatedClientPosition' -in $_.Parameters.Name })
if ($nominationSets.Count -ne 1 -or $nominationSets[0].Name -ne 'Local' -or
    ($nominationSets[0].Parameters | Where-Object Name -eq 'NominatedClientPosition').IsMandatory) {
    throw 'ROI nomination must be optional and available only for console render.'
}
Assert-Blocked '-RunLocal or -RunRdpDiagnostic' {
    & $controller -NominatedClientPosition '128,64' -ProbePath 'fixture.exe'
}
Assert-Blocked 'NominatedClientPosition' {
    & $controller -RunLocal -NominatedClientPosition '128,-64' -ProbePath 'fixture.exe'
}
$count += 3

$witnessSets = @($sets | Where-Object { 'WitnessIconSelection' -in $_.Parameters.Name -or 'LaunchDelaySeconds' -in $_.Parameters.Name })
if ($witnessSets.Count -ne 1 -or $witnessSets[0].Name -ne 'Local') {
    throw 'The icon selection witness and its launch delay must be console-only.'
}
Assert-Blocked 'requires -NominatedClientPosition 32,0' {
    & $controller -RunLocal -WitnessIconSelection -NominatedClientPosition '128,64' -ProbePath 'fixture.exe'
}
Assert-Blocked '-LaunchDelaySeconds requires -WitnessIconSelection' {
    & $controller -RunLocal -LaunchDelaySeconds 5 -ProbePath 'fixture.exe'
}
$parseTokens = $null
$parseErrors = $null
[void][System.Management.Automation.Language.Parser]::ParseFile(
    (Join-Path $PSScriptRoot 'desktop-icon-selection-witness.ps1'), [ref] $parseTokens, [ref] $parseErrors)
if ($parseErrors.Count -ne 0) { throw 'The icon selection witness failed to parse.' }
$count += 4

# Exercise MSAA result validation without loading oleacc.dll or observing a desktop.
$bounds = [YuauyDesktopEvidence+Rect]::new(32, 120, 60, 150)
foreach ($hit in @($null, 0, -1, 3, '1')) {
    Assert-Blocked 'one ListView child' { [YuauyDesktopEvidence]::ReadIconChildId($hit, 2) }
    $count++
}
if ([YuauyDesktopEvidence]::ReadIconChildId(2, 2) -ne 2) { throw 'A valid MSAA child ID was lost.' }
$count++
foreach ($state in @($null, '2097154', -1, 0, 2, 0x200001, 0x208002, 0x210002)) {
    Assert-Blocked 'visible selectable icon' { [YuauyDesktopEvidence]::DecodeIconSelection($state) }
    $count++
}
if ([YuauyDesktopEvidence]::DecodeIconSelection(0x200004) -or
    -not [YuauyDesktopEvidence]::DecodeIconSelection(0x200002)) {
    throw 'MSAA must distinguish focused from selected.'
}
$count++
Assert-Blocked 'list item role' {
    [YuauyDesktopEvidence+IconTarget]::new(1, 2, 0x21, 'fixture', $bounds, 39, 140)
}
Assert-Blocked 'nonempty name' {
    [YuauyDesktopEvidence+IconTarget]::new(1, 2, 0x22, ' ', $bounds, 39, 140)
}
Assert-Blocked 'physical rectangle' {
    [YuauyDesktopEvidence+IconTarget]::new(1, 2, 0x22, 'fixture', $bounds, 60, 140)
}
$count += 3
$target = [YuauyDesktopEvidence+IconTarget]::new(1, 2, 0x22, 'fixture', $bounds, 39, 140)
$target.AssertSame([YuauyDesktopEvidence+IconTarget]::new(1, 2, 0x22, 'fixture', $bounds, 39, 140))
$count++
$shifted = [YuauyDesktopEvidence+Rect]::new(32, 120, 61, 150)
foreach ($change in @(
    [YuauyDesktopEvidence+IconTarget]::new(2, 2, 0x22, 'fixture', $bounds, 39, 140)
    [YuauyDesktopEvidence+IconTarget]::new(1, 3, 0x22, 'fixture', $bounds, 39, 140)
    [YuauyDesktopEvidence+IconTarget]::new(1, 2, 0x22, 'Fixture', $bounds, 39, 140)
    [YuauyDesktopEvidence+IconTarget]::new(1, 2, 0x22, 'fixture', $shifted, 39, 140)
)) {
    Assert-Blocked 'icon identity or physical rectangle changed' { $target.AssertSame($change) }
    $count++
}

$inventorySet = $sets | Where-Object Name -eq 'Inventory'
$inventorySwitch = $inventorySet.Parameters | Where-Object Name -eq 'InventoryBlockers'
if (-not $inventorySwitch.IsMandatory -or
    @($inventorySet.Parameters | Where-Object { $_.Name -in 'RunLocal', 'RunRdpDiagnostic', 'ProbePath', 'EvidenceRoot', 'SelfTest' }).Count -ne 0) {
    throw 'The inventory must have a separate, required opt-in switch and no render or evidence arguments.'
}
Assert-Blocked '-RunLocal or -RunRdpDiagnostic' { & $controller -InventoryBlockers:$false }
try {
    & $controller -InventoryBlockers -RunLocal -ProbePath 'fixture.exe'
    throw 'Conflicting inventory and render switches were accepted.'
} catch {
    if ($_.FullyQualifiedErrorId -notlike 'AmbiguousParameterSet*') { throw }
}
$count += 3

$experimentalSets = @($sets | Where-Object { 'ExperimentalIgnoreCuaOverlay' -in $_.Parameters.Name })
if ($experimentalSets.Count -ne 2 -or 'Local' -notin $experimentalSets.Name -or
    'Inventory' -notin $experimentalSets.Name -or
    @($experimentalSets.Parameters | Where-Object { $_.Name -eq 'ExperimentalIgnoreCuaOverlay' -and $_.IsMandatory }).Count) {
    throw 'CUA exclusion must be optional and available only for console render and inventory.'
}
Assert-Blocked '-RunLocal or -RunRdpDiagnostic' {
    & $controller -ExperimentalIgnoreCuaOverlay -ProbePath 'fixture.exe'
}
Assert-Blocked 'requires the console' {
    $excluded = [System.Collections.Generic.List[YuauyDesktopEvidence+Blocker]]::new()
    [YuauyDesktopEvidence]::SelectDesktop($true, $excluded)
}
$count += 3
foreach ($case in @(
    @{ Experimental = $false; Passed = $true; Result = 'ROI_MARKER_OBSERVED'; Outcome = $null },
    @{ Experimental = $false; Passed = $false; Result = 'BLOCKED'; Outcome = $null },
    @{ Experimental = $true; Passed = $true; Result = 'EXPERIMENTAL_CUA_OVERLAY_UNVERIFIED'; Outcome = 'CHECKS_PASSED' },
    @{ Experimental = $true; Passed = $false; Result = 'EXPERIMENTAL_CUA_OVERLAY_UNVERIFIED'; Outcome = 'BLOCKED' }
)) {
    $renderReport = [ordered]@{ Result = 'BLOCKED'; HostAcceptance = 'BLOCKED' }
    Set-RenderResult $renderReport $case.Passed $case.Experimental
    if ($renderReport.Result -cne $case.Result -or $renderReport.HostAcceptance -cne 'BLOCKED' -or
        $renderReport['DiagnosticOutcome'] -cne $case.Outcome) {
        throw 'Render status or host acceptance did not preserve the strict and experimental outcomes.'
    }
    $count++
}

# Round-trip the inventory output through the same JSON serializer as the controller.
$inventory = [YuauyDesktopEvidence+BlockerInventory]::new()
$inventory.TopLevelCount = 5
$inventory.EligibleMonitors = 1
$blocker = [YuauyDesktopEvidence+Blocker]::new()
$blocker.Hwnd = '0x1234'
$blocker.Pid = 10972
$blocker.ProcessBasename = 'fixture-overlay'
$blocker.Class = 'Fixture"Class'
$blocker.Bounds = [YuauyDesktopEvidence+Rect]::new(-32, 0, 1024, 768)
$blocker.Visible = $true
$blocker.CloakHResult = -1
$inventory.TopLevel.Add($blocker)
$json = ConvertTo-Json -InputObject $inventory -Depth 5
$report = ConvertFrom-Json -InputObject $json
if ($report.Result -cne 'NO_FIT' -or $null -ne $report.Roi -or
    $report.OmittedCount -ne 4 -or $report.EligibleMonitors -ne 1 -or
    $report.TopLevel[0].Bounds.Left -ne -32 -or $report.TopLevel[0].Class -cne 'Fixture"Class' -or
    $report.TopLevel[0].CloakHResult -ne -1 -or $null -ne $report.TopLevel[0].CloakFlags -or
    $null -ne $report.TopLevel[0].ExtendedStyle -or
    $report.TopLevel[0].LayeredAlphaStatus -cne 'unknown_style' -or $json -match '"Title"') {
    throw 'No-fit inventory lost blocker geometry, bounded counts, or unknown metadata.'
}
$count++

$blocker.ExtendedStyle = 0
if ($blocker.LayeredAlphaStatus -cne 'not_layered') { throw 'Known zero extended style was lost.' }
$blocker.ExtendedStyle = 0x80000
$blocker.RecordLayeredAttributes($false, 2, 0)
if ($blocker.LayeredAlphaStatus -cne 'query_failed' -or $null -ne $blocker.GlobalAlpha -or
    $null -ne $blocker.LayeredFlags) { throw 'Failed alpha query was treated as a known value.' }
$blocker.RecordLayeredAttributes($true, 1, 0)
if ($blocker.LayeredAlphaStatus -cne 'no_global_alpha' -or $null -ne $blocker.GlobalAlpha -or
    $blocker.LayeredFlags -ne 1) { throw 'Color-key-only flags were treated as global alpha.' }
$blocker.RecordLayeredAttributes($true, 2, 0)
$blocker.CloakHResult = 0
$blocker.CloakFlags = 0
$inventory.Roi = [YuauyDesktopEvidence+Rect]::new(0, 0, 220, 190)
$report = ConvertFrom-Json -InputObject (ConvertTo-Json -InputObject $inventory -Depth 5)
if ($report.Result -cne 'ROI_FIT' -or $report.Roi.Right -ne 220 -or
    $report.TopLevel[0].LayeredAlphaStatus -cne 'known' -or $null -eq $report.TopLevel[0].GlobalAlpha -or
    $report.TopLevel[0].GlobalAlpha -ne 0 -or $null -eq $report.TopLevel[0].CloakFlags -or
    $report.TopLevel[0].CloakFlags -ne 0) { throw 'Known zero alpha or cloak flags were lost.' }
$count += 4

[YuauyDesktopEvidence]::ValidateConsoleSession(2, 2)
Assert-Blocked 'active console' { [YuauyDesktopEvidence]::ValidateConsoleSession(1, 2) }
Assert-Blocked 'active console' { [YuauyDesktopEvidence]::ValidateConsoleSession(2, [uint32]::MaxValue) }
$count += 3

$session = New-RdpSessionFixture
[YuauyDesktopEvidence]::ValidateRdpSession($session, $true)
$session.ProbeSessionId = $null
[YuauyDesktopEvidence]::ValidateRdpSession($session, $false)
Assert-Blocked 'session ID' { [YuauyDesktopEvidence]::ValidateRdpSession($session, $true) }
$count += 3

foreach ($case in @(
    @{ Field = 'ExplorerSessionId'; Value = 2; Error = 'session ID' },
    @{ Field = 'ProbeSessionId'; Value = 2; Error = 'session ID' },
    @{ Field = 'CallerSessionId'; Value = 0; Error = 'session ID' },
    @{ Field = 'ConnectState'; Value = 4; Error = 'WTSActive' },
    @{ Field = 'Protocol'; Value = 0; Error = 'protocol 2' },
    @{ Field = 'Protocol'; Value = 65535; Error = 'protocol 2' },
    @{ Field = 'LockState'; Value = 0; Error = 'unlocked' },
    @{ Field = 'LockState'; Value = -1; Error = 'unlocked' },
    @{ Field = 'LogonTime'; Value = 0; Error = 'identity unavailable' }
)) {
    $session = New-RdpSessionFixture
    $session.($case.Field) = $case.Value
    Assert-Blocked $case.Error { [YuauyDesktopEvidence]::ValidateRdpSession($session, $true) }
    $count++
}

$before = [YuauyDesktopEvidence+Observation]::new()
$after = [YuauyDesktopEvidence+Observation]::new()
$before.Topology = 'fixture desktop'
$after.Topology = $before.Topology
Assert-SameDesktop $before $after
$before.Session = New-RdpSessionFixture
$before.Session.ProbeSessionId = $null
$after.Session = New-RdpSessionFixture
Assert-SameDesktop $before $after
$count += 2
foreach ($field in @('LogonTime', 'ConnectTime', 'DisconnectTime')) {
    $after.Session = New-RdpSessionFixture
    $after.Session.$field += 1
    Assert-Blocked 'identity changed' { Assert-SameDesktop $before $after }
    $count++
}
$after.Session = New-RdpSessionFixture
$after.Topology = 'changed fixture desktop'
Assert-Blocked 'host bounds' { Assert-SameDesktop $before $after }
$count++
$after.Topology = $before.Topology
$after.ClientX = 1
Assert-Blocked 'ROI coordinates changed' { Assert-SameDesktop $before $after }
$count++

function New-RoiFixtureRect([int] $Left, [int] $Top, [int] $Right, [int] $Bottom) {
    [YuauyDesktopEvidence+Rect]::new($Left, $Top, $Right, $Bottom)
}

$full = New-RoiFixtureRect 0 0 1920 1080
$overlay = New-RoiFixtureRect 0 0 1024 768
$child = New-RoiFixtureRect 1100 0 1300 100
$cua = [YuauyDesktopEvidence+Blocker]::new()
$cua.Hwnd = '0x20042'
$cua.Pid = 10972
$cua.ProcessBasename = 'cua-driver'
$cua.Class = 'Cua.AgentCursorOverlay'
$cua.Bounds = $full
$cua.CloakFlags = 0
$cua.Visible = $true
$cua.ExtendedStyle = 0x080800A0
$cua.RecordLayeredAttributes($false, 0, 0)
$excluded = [System.Collections.Generic.List[YuauyDesktopEvidence+Blocker]]::new()
if ([YuauyDesktopEvidence]::TryExcludeTopLevelCuaOverlay($cua, $null) -or
    -not [YuauyDesktopEvidence]::TryExcludeTopLevelCuaOverlay($cua, $excluded) -or $excluded.Count -ne 1) {
    throw 'The exact overlay identity must be excluded only with explicit opt-in.'
}
$record = ConvertFrom-Json -InputObject (ConvertTo-Json -InputObject $excluded[0] -Depth 5)
if ($record.Hwnd -cne '0x20042' -or $record.Bounds.Right -ne 1920 -or $record.Bounds.Bottom -ne 1080 -or
    $record.LayeredAlphaStatus -cne 'query_failed' -or $null -ne $record.GlobalAlpha) {
    throw 'The exclusion record lost the overlay bounds or unknown alpha status.'
}
$count += 2
foreach ($case in @(
    @{ Field = 'Pid'; Value = $null },
    @{ Field = 'ProcessBasename'; Value = $null },
    @{ Field = 'ProcessBasename'; Value = 'other-driver' },
    @{ Field = 'ProcessBasename'; Value = 'CUA-DRIVER' },
    @{ Field = 'ProcessBasename'; Value = 'cua-driver-helper' },
    @{ Field = 'Class'; Value = $null },
    @{ Field = 'Class'; Value = 'Cua.OtherOverlay' },
    @{ Field = 'Class'; Value = 'cua.AgentCursorOverlay' },
    @{ Field = 'Class'; Value = 'Cua.AgentCursorOverlay2' }
)) {
    $original = $cua.($case.Field)
    $cua.($case.Field) = $case.Value
    if ([YuauyDesktopEvidence]::TryExcludeTopLevelCuaOverlay($cua, $excluded) -or $excluded.Count -ne 1) {
        throw "A nonmatching or unknown $($case.Field) was excluded."
    }
    $cua.($case.Field) = $original
    $count++
}

$roi = [YuauyDesktopEvidence]::SelectRoi($full, $full, @($full), @($overlay), @())
if ($roi.ToString() -cne '1056,0,1276,190') { throw 'ROI did not clear the overlay by 32 pixels.' }
$count++
$band = New-RoiFixtureRect 0 0 1920 768
$roi = [YuauyDesktopEvidence]::SelectRoi($full, $full, @($full), @($band), @())
if ($roi.ToString() -cne '0,800,220,990') { throw 'ROI did not clear the full-width overlay by 32 pixels.' }
$count++
Assert-Blocked '1 top-level, 0 Progman child' {
    [YuauyDesktopEvidence]::SelectRoi($full, $full, @($full), @($full), @())
}
$count++
$worker = New-RoiFixtureRect 900 600 1500 1000
$monitor = New-RoiFixtureRect 0 0 1280 900
$roi = [YuauyDesktopEvidence]::SelectRoi($full, $worker, @($monitor), @($overlay), @())
if ($roi.ToString() -cne '1056,600,1276,790') { throw 'ROI escaped the guarded WorkerW/monitor intersection.' }
$count++
$narrow = New-RoiFixtureRect 1061 600 1500 1000
Assert-Blocked '0 monitor intersections of sufficient size' {
    [YuauyDesktopEvidence]::SelectRoi($full, $narrow, @($monitor), @(), @())
}
$count++
$leftStrip = New-RoiFixtureRect 0 0 110 1080
$rightStrip = New-RoiFixtureRect 110 0 220 1080
Assert-Blocked '0 monitor intersections of sufficient size' {
    [YuauyDesktopEvidence]::SelectRoi($full, $full, @($leftStrip, $rightStrip), @(), @())
}
$count++
$left = New-RoiFixtureRect -1024 -100 0 668
$nominated = [YuauyDesktopEvidence]::MapNominatedRoi($left, 128, 64)
if ($nominated.ToString() -cne '-896,-36,-676,154') {
    throw 'Nominated ROI did not preserve client coordinates and size at a negative screen origin.'
}
[YuauyDesktopEvidence]::CheckOcclusion($nominated, @($overlay), @())
$guardedChild = New-RoiFixtureRect -980 -36 -927 24
Assert-Blocked 'Progman child or its guard band' {
    [YuauyDesktopEvidence]::CheckOcclusion($nominated, @($overlay), @($guardedChild))
}
Assert-Blocked 'Invalid nominated' {
    [YuauyDesktopEvidence]::MapNominatedRoi($left, [int]::MaxValue, 0)
}
$count += 3

$desktopBounds = New-RoiFixtureRect -1024 -100 1920 1080
$roi = [YuauyDesktopEvidence]::SelectRoi($desktopBounds, $desktopBounds, @($full, $left), @($overlay), @())
$reordered = [YuauyDesktopEvidence]::SelectRoi($desktopBounds, $desktopBounds, @($left, $full), @($overlay), @())
if ($roi.ToString() -cne '-1024,-100,-804,90' -or $roi.ToString() -cne $reordered.ToString()) {
    throw 'Negative-origin selection depended on monitor order.'
}
$count++
$adjacent = New-RoiFixtureRect -1100 -100 -1024 100
$roi = [YuauyDesktopEvidence]::SelectRoi($left, $left, @($left), @(), @($adjacent))
if ($roi.ToString() -cne '-992,-100,-772,90') { throw 'ROI ignored a child just outside the host bounds.' }
$count++

$min = [int]::MinValue
$minArea = New-RoiFixtureRect $min $min ($min + 252) ($min + 190)
$minBlocker = New-RoiFixtureRect $min $min ($min + 1) ($min + 1)
Assert-Blocked 'No unobstructed' {
    [YuauyDesktopEvidence]::SelectRoi($minArea, $minArea, @($minArea), @($minBlocker), @())
}
$max = [int]::MaxValue
$maxArea = New-RoiFixtureRect ($max - 220) ($max - 221) $max ($max - 31)
$maxBlocker = New-RoiFixtureRect ($max - 10) ($max - 31) $max $max
Assert-Blocked 'No unobstructed' {
    [YuauyDesktopEvidence]::SelectRoi($maxArea, $maxArea, @($maxArea), @(), @($maxBlocker))
}
$count += 2

$firstOrder = [YuauyDesktopEvidence]::SelectRoi($full, $full, @($full), @($overlay, $child), @())
$secondOrder = [YuauyDesktopEvidence]::SelectRoi($full, $full, @($full), @($child, $overlay), @())
if ($firstOrder.ToString() -cne '1332,0,1552,190' -or $firstOrder.ToString() -cne $secondOrder.ToString()) {
    throw 'ROI selection depended on blocker order.'
}
$count++
[YuauyDesktopEvidence]::CheckOcclusion($firstOrder, @($overlay), @($child))
Assert-Blocked 'overlapping Progman child' {
    [YuauyDesktopEvidence]::CheckOcclusion($firstOrder, @($overlay), @($child, $firstOrder))
}
Assert-Blocked 'overlapping top-level window' {
    [YuauyDesktopEvidence]::CheckOcclusion($firstOrder, @($overlay, $firstOrder), @($child))
}
$count += 3

# The pinned ROI is clear at 32 pixels and blocked at 31 on either side.
$movedChild = New-RoiFixtureRect 1101 0 1301 100
Assert-Blocked 'Progman child or its guard band' {
    [YuauyDesktopEvidence]::CheckOcclusion($firstOrder, @($overlay), @($movedChild))
}
$rightOverlay = New-RoiFixtureRect 1584 0 1920 768
[YuauyDesktopEvidence]::CheckOcclusion($firstOrder, @($overlay, $rightOverlay), @($child))
$movedOverlay = New-RoiFixtureRect 1583 0 1920 768
Assert-Blocked 'top-level window above Progman or its guard band' {
    [YuauyDesktopEvidence]::CheckOcclusion($firstOrder, @($overlay, $movedOverlay), @($child))
}
$count += 3

function New-FixtureBitmap([int] $MarkerPixels) {
    $bitmap = [Drawing.Bitmap]::new(10, 10)
    for ($i = 0; $i -lt 100; $i++) {
        $color = if ($i -lt $MarkerPixels) { [Drawing.Color]::FromArgb(242, 8, 191) } else { [Drawing.Color]::Navy }
        $bitmap.SetPixel(($i % 10), [Math]::Floor($i / 10), $color)
    }
    return ,$bitmap
}

$baseline = New-FixtureBitmap 40
$visible = New-FixtureBitmap 50
$sparse = New-FixtureBitmap 49
try {
    $same = [YuauyDesktopEvidence]::Measure($baseline, $baseline)
    $new = [YuauyDesktopEvidence]::Measure($baseline, $visible)
    $few = [YuauyDesktopEvidence]::Measure($baseline, $sparse)
    $fixtures = @(
        @{ Phase = 'during'; StartMs = 500; EndMs = 520; LiveBefore = $true; LiveAfter = $true; Pixels = $new },
        @{ Phase = 'during'; StartMs = 800; EndMs = 820; LiveBefore = $true; LiveAfter = $true; Pixels = $new }
    )
    $cleanup = @{ Phase = 'after'; LiveBefore = $false; LiveAfter = $false; Pixels = $same }
    $inspect = 'INSPECT_ONLY attach_eligible=true workerw_eligible=true composition=NOT_RUN'
    $stdout = @(
        'READ_ONLY_WORKERW workerw_eligible=true visual_wallpaper=UNVERIFIED'
        'CLEANUP path=dcomp_composition_flip_sequential placement=below_defview frames=10 child_destroyed=true'
        'API_SUBMISSIONS_ONLY placement=below_defview present_s_ok=10 duration_ms=3000 sibling_order_verified=true require_existing_workerw=true parent=Progman child_destroyed=true'
    )

    Assert-ExistingWorkerW 0 $inspect
    Assert-ProbeCleanup 0 $stdout @()
    Assert-VisualEvidence $fixtures $cleanup
    $count++

    Assert-Blocked 'WorkerW' { Assert-ExistingWorkerW 0 ($inspect -replace 'workerw_eligible=true', 'workerw_eligible=false') }
    $count++
    Assert-Blocked 'WorkerW' { Assert-ExistingWorkerW 2 $inspect }
    $count++
    Assert-Blocked 'WorkerW' { Assert-ExistingWorkerW $null $inspect }
    $count++

    if ($same.ExactMarker -ne 40 -or $same.NewMarker -ne 0 -or $same.Changed -ne 0) {
        throw 'Baseline marker color was credited as a new marker.'
    }
    Assert-Blocked 'coverage' { Assert-LiveSample (@{ LiveBefore = $true; LiveAfter = $true; Pixels = $same }) }
    $count++
    Assert-Blocked 'coverage' { Assert-LiveSample (@{ LiveBefore = $true; LiveAfter = $true; Pixels = $few }) }
    $count++

    Assert-Blocked 'two live samples' { Assert-VisualEvidence @($fixtures[0]) $cleanup }
    $count++
    Assert-Blocked 'independent' { Assert-VisualEvidence @($fixtures[0], $fixtures[0]) $cleanup }
    $count++
    Assert-Blocked 'process' { Assert-LiveSample (@{ LiveBefore = $true; LiveAfter = $false; Pixels = $new }) }
    $count++

    Assert-Blocked 'cleanup' { Assert-ProbeCleanup 0 @($stdout[0], $stdout[2]) @() }
    $count++
    Assert-Blocked 'cleanup' { Assert-ProbeCleanup 1 $stdout @() }
    $count++
    Assert-Blocked 'cleanup' { Assert-ProbeCleanup $null $stdout @() }
    $count++
    Assert-Blocked 'cleanup' { Assert-ProbeCleanup 0 $stdout @('CLEANUP_FAILED fixture') }
    $count++
    Assert-Blocked 'post-exit' { Assert-VisualEvidence $fixtures (@{ Phase = 'after'; LiveBefore = $false; LiveAfter = $false; Pixels = $new }) }
    $count++
    Assert-Blocked 'post-exit' { Assert-VisualEvidence $fixtures (@{ Phase = 'after'; LiveBefore = $true; LiveAfter = $true; Pixels = $same }) }
    $count++

    $visible.SetPixel(9, 9, [Drawing.Color]::White)
    $occluded = [YuauyDesktopEvidence]::Measure($baseline, $visible)
    Assert-Blocked 'ambiguous' { Assert-LiveSample (@{ LiveBefore = $true; LiveAfter = $true; Pixels = $occluded }) }
    $count++
} finally {
    $sparse.Dispose()
    $visible.Dispose()
    $baseline.Dispose()
}

$exe = Join-Path ([Environment]::SystemDirectory) 'where.exe'
$runDirectory = Join-Path ([IO.Path]::GetTempPath()) ('dcomp-fixtures-' + [Guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($runDirectory)
try {
    $present = Join-Path $runDirectory 'present.fixture'
    [IO.File]::WriteAllText($present, 'fixture')
    $clock = [Diagnostics.Stopwatch]::StartNew()
    foreach ($case in @(
        @{ Stage = 'inspect'; Pattern = 'present.fixture'; ExitCode = 0 },
        @{ Stage = 'probe'; Pattern = 'missing.fixture'; ExitCode = 1 }
    )) {
        $deadline = $clock.ElapsedMilliseconds + 5000
        $state = @{ TimedOut = $false; Exited = $false; ExitCode = $null; ExitObservedUtc = $null }
        $arguments = '/R "' + $runDirectory + '" ' + $case.Pattern
        if ($case.ExitCode -ne 0) { $arguments = '/Q ' + $arguments }
        $run = Start-Probe $exe $runDirectory $case.Stage $arguments
        try {
            # Exercise collection after a short-lived native process has already exited.
            $alreadyExited = $run.Process.WaitForExit(5000)
            Complete-Probe $run $clock $deadline $state
            if (-not $alreadyExited -or -not $state.Exited -or $state.TimedOut -or
                $null -eq $state.ExitCode -or $state.ExitCode -ne $case.ExitCode) {
                throw "Expected exit code $($case.ExitCode) for $($case.Stage), got '$($state.ExitCode)'."
            }
            $stdoutLog = [IO.File]::ReadAllText((Join-Path $runDirectory "$($case.Stage).stdout.txt"))
            $stderrLog = [IO.File]::ReadAllText((Join-Path $runDirectory "$($case.Stage).stderr.txt"))
            if ($case.ExitCode -eq 0 -and [IO.Path]::GetFileName($stdoutLog.Trim()) -ine $case.Pattern) {
                throw 'The successful process fixture did not capture the expected stdout.'
            }
            if ($stderrLog.Length -ne 0 -or ($case.ExitCode -ne 0 -and $stdoutLog.Length -ne 0)) {
                throw 'The process fixture captured unexpected output.'
            }
            $count++
        } finally { $run.Dispose() }
    }
} finally { [IO.Directory]::Delete($runDirectory, $true) }

Write-Output "Desktop DComp evidence self-test: $count passed (fixtures only)."
