param(
    [int[]]$Counts = @(100, 1000, 10000),
    [int]$Repeats = 5,
    [long]$Seed = 1729,
    [string]$OutputPath = "docs/performance-sprint-01-results.json"
)

$ErrorActionPreference = 'Stop'
if ($Repeats -lt 3) { throw 'Repeats must be at least 3 for a useful distribution.' }
if ($Counts | Where-Object { $_ -lt 1 -or $_ -gt 100000 }) { throw 'Counts must be in 1..100000.' }

$repo = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$cli = Join-Path $repo 'rust/target/release/vemi-dev.exe'
if (-not (Test-Path -LiteralPath $cli)) {
    & cargo build --release --manifest-path (Join-Path $repo 'rust/Cargo.toml') -p vemi-cli
    if ($LASTEXITCODE -ne 0) { throw "Release CLI build failed: $LASTEXITCODE" }
}

$out = if ([IO.Path]::IsPathRooted($OutputPath)) { $OutputPath } else { Join-Path $repo $OutputPath }
$outDir = Split-Path -Parent $out
New-Item -ItemType Directory -Force -Path $outDir | Out-Null
$scratch = Join-Path ([IO.Path]::GetTempPath()) ("vemi-perf60-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $scratch | Out-Null

function Get-Percentile([double[]]$Values, [double]$Percentile) {
    $sorted = @($Values | Sort-Object)
    $rank = [Math]::Max(1, [Math]::Ceiling($Percentile * $sorted.Count))
    return [double]$sorted[$rank - 1]
}

$runs = [Collections.Generic.List[object]]::new()
try {
    foreach ($count in $Counts) {
        for ($iteration = 1; $iteration -le $Repeats; $iteration++) {
            $runDir = Join-Path $scratch ("n{0}-r{1}" -f $count, $iteration)
            $vault = Join-Path $runDir 'vault'
            $report = Join-Path $runDir 'result.json'
            New-Item -ItemType Directory -Path $runDir | Out-Null
            $clock = [Diagnostics.Stopwatch]::StartNew()
            & $cli --vault $vault benchmark --count $count --seed $Seed --output $report | Out-Null
            $exit = $LASTEXITCODE
            $clock.Stop()
            if ($exit -ne 0) { throw "Benchmark failed for count=$count repeat=$iteration (exit $exit). Synthetic data kept at $scratch" }
            $measurement = Get-Content -LiteralPath $report -Raw | ConvertFrom-Json
            $runs.Add([pscustomobject]@{
                count = $count
                repeat = $iteration
                seed = $Seed
                processWallMs = [Math]::Round($clock.Elapsed.TotalMilliseconds, 3)
                timings = $measurement.timings
                host = [pscustomobject]@{ os = $measurement.os; arch = $measurement.arch; rust = $measurement.rust; debugBuild = $measurement.debugBuild }
            })
        }
    }

    $summary = foreach ($count in $Counts) {
        $selected = @($runs | Where-Object count -eq $count)
        $names = @('fixtureIndexMs', 'coldOpenMs', 'fullReindexMs', 'ftsSearchMs', 'listFirstPageMs', 'getMaterialMs', 'captureTextMs', 'updateMetadataMs', 'softDeleteMs', 'doctorMs', 'sqliteRebuildMs')
        $operations = [ordered]@{}
        foreach ($name in $names) {
            $values = @($selected | ForEach-Object { [double]$_.timings.$name })
            $operations[$name] = [pscustomobject]@{
                p50 = Get-Percentile $values 0.50
                p95 = Get-Percentile $values 0.95
                samples = $values
            }
        }
        $wallValues = @($selected | ForEach-Object { [double]$_.processWallMs })
        [pscustomobject]@{
            materials = $count
            repetitions = $selected.Count
            operations = $operations
            processWallMs = [pscustomobject]@{ p50 = Get-Percentile $wallValues 0.50; p95 = Get-Percentile $wallValues 0.95; samples = $wallValues }
        }
    }

    $payload = [pscustomobject]@{
        schemaVersion = 1
        generatedAtUtc = [DateTime]::UtcNow.ToString('o')
        seed = $Seed
        repetitions = $Repeats
        percentiles = 'nearest-rank'
        method = 'Fresh deterministic synthetic Vault per sample; release CLI; command timings are end-to-end Rust storage calls (refresh/reconcile + SQLite + deserialization where applicable). processWallMs also includes CLI process startup. Warm OS page cache; no disk-cold claim.'
        runs = @($runs)
        summary = @($summary)
        scratchDirectory = Join-Path '%TEMP%' (Split-Path $scratch -Leaf)
    }
    $payload | ConvertTo-Json -Depth 12 | Set-Content -LiteralPath $out -Encoding utf8
    Write-Output "Results: $out"
    Write-Output "Synthetic vaults retained at: $scratch"
} catch {
    Write-Output "Synthetic vaults retained at: $scratch"
    throw
}
