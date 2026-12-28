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
    '/other/nestest.*', '/apu_mixer/', '/apu_reset/', '/apu_test/', '/blargg_apu_2005.07.30/',
    '/blargg_ppu_tests_2005.09.15b/', '/branch_timing_tests/', '/cpu_dummy_reads/', '/cpu_dummy_writes/',
    '/cpu_exec_space/', '/cpu_interrupts_v2/', '/cpu_reset/', '/cpu_timing_test6/',
    '/dmc_dma_during_read4/', '/instr_misc/', '/instr_test-v5/', '/instr_timing/', '/mmc3_test_2/',
    '/oam_read/',
    '/oam_stress/', '/ppu_open_bus/', '/ppu_read_buffer/', '/ppu_vbl_nmi/', '/read_joy3/', '/scanline/',
    '/sprdma_and_dmc_dma/', '/sprite_hit_tests_2005.10.05/', '/sprite_overflow_tests/', '/vbl_nmi_timing/')

Get-Suite 'accuracy-coin' 'https://github.com/100thCoin/AccuracyCoin.git' '725a87f04f9162a46c665d032056f3b1858281cb' @(
    '/LICENSE', '/AccuracyCoin.nes')

# Holy Mapperel comes as a 7-Zip file, which the tar in Windows can unpack.
$mapperel = Join-Path $root 'holy-mapperel'
if (-not (Test-Path $mapperel)) {
    $archive = Join-Path $root 'holy-mapperel.7z'
    $ProgressPreference = 'SilentlyContinue'
    Invoke-WebRequest -UseBasicParsing -OutFile $archive `
        'https://github.com/pinobatch/holy-mapperel/releases/download/v0.02/holy-mapperel-bin-0.02.7z'
    $expected = '70f85671e21f293599baebb662faeb06a4c04e9c9ceb283d96d4197f09e4ce7a'
    if ((Get-FileHash $archive -Algorithm SHA256).Hash -ne $expected) {
        Remove-Item $archive
        throw 'holy-mapperel.7z has the wrong checksum'
    }
    $unpacked = "$mapperel.tmp"
    if (Test-Path $unpacked) { Remove-Item -Recurse -Force $unpacked }
    New-Item -ItemType Directory $unpacked | Out-Null
    if ($env:OS -eq 'Windows_NT') {
        & (Join-Path $env:SystemRoot 'System32\tar.exe') -xf $archive -C $unpacked
    } else {
        7z x "-o$unpacked" $archive | Out-Null
    }
    if ($LASTEXITCODE -ne 0) { throw 'unpacking holy-mapperel.7z failed' }
    Rename-Item $unpacked 'holy-mapperel'
    Remove-Item $archive
}

Write-Host 'Test data ready.'
