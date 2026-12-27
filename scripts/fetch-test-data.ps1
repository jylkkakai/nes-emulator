# Downloads the third-party test suites into test-data/ (not tracked by Git).
# The unpacked SingleStepTests files take about 1.2 GB. Safe to run again.
$ErrorActionPreference = 'Stop'
$root = Join-Path (Split-Path $PSScriptRoot -Parent) 'test-data'
New-Item -ItemType Directory -Force $root | Out-Null

function Invoke-Git {
    git @args
    if ($LASTEXITCODE -ne 0) { throw "git $args failed" }
}

# Gets the files matching $patterns at a pinned commit, so that the tests don't change underneath us.
function Get-Suite($name, $url, $commit, [string[]]$patterns) {
    $dir = Join-Path $root $name
    if (-not (Test-Path $dir)) {
        Invoke-Git clone --quiet --no-checkout --depth 1 --filter=blob:none --sparse $url $dir
    }
    Invoke-Git -C $dir sparse-checkout set --no-cone @patterns
    Invoke-Git -C $dir fetch --quiet --depth 1 --filter=blob:none origin $commit
    Invoke-Git -C $dir -c advice.detachedHead=false checkout --quiet $commit
}

Get-Suite 'singlestep' 'https://github.com/SingleStepTests/65x02.git' '2f6980a2d95757486c7bee24355c360e40e2a224' @(
    '/LICENSE', '/nes6502/v1/')

Get-Suite 'nes-test-roms' 'https://github.com/christopherpow/nes-test-roms.git' '95d8f621ae55cee0d09b91519a8989ae0e64753b' @(
    '/other/nestest.*', '/blargg_ppu_tests_2005.09.15b/', '/branch_timing_tests/', '/cpu_dummy_writes/',
    '/cpu_exec_space/', '/cpu_reset/', '/cpu_timing_test6/', '/instr_misc/', '/instr_test-v5/', '/instr_timing/',
    '/oam_read/', '/oam_stress/', '/ppu_open_bus/', '/ppu_vbl_nmi/', '/scanline/', '/sprite_hit_tests_2005.10.05/',
    '/sprite_overflow_tests/', '/vbl_nmi_timing/')

Write-Host 'Test data ready.'
