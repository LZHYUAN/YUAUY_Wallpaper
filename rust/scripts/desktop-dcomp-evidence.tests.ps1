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
