# Builds Synesthesia.exe next to this script. Needs only Rust, no Visual Studio or MinGW.
#   .\build.ps1          the real thing
#   .\build.ps1 -Dev     quicker to build, for trying changes
#   .\build.ps1 -Test    runs the unit tests
param([switch]$Dev, [switch]$Test)
$ErrorActionPreference = 'Stop'
# A short path outside the project avoids Windows' path length limit.
$target = "$env:USERPROFILE\.cargo-target\synesthesia"
$oldPath = $env:PATH; $oldTarget = $env:CARGO_TARGET_DIR; $oldFlags = $env:CARGO_ENCODED_RUSTFLAGS

try {
    if ((rustc -vV | Select-String '^host:').Line -match 'gnu') {
        $env:CARGO_TARGET_DIR = "$target-tools"
        cargo build --quiet --release --manifest-path "$PSScriptRoot\tools\dlltool\Cargo.toml"
        if ($LASTEXITCODE) { throw 'The build helper could not be built.' }
        $env:PATH = "$target-tools\release;$env:PATH"
    }
    $env:CARGO_TARGET_DIR = $target
    # Rust writes the folders of its libraries into the program, and with them the name of whoever built it.
    $env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=~"
    $manifest = "$PSScriptRoot\Cargo.toml"
    if ($Test) { cargo test --manifest-path $manifest; exit $LASTEXITCODE }
    if ($Dev) { cargo build --manifest-path $manifest } else { cargo build --release --manifest-path $manifest }
    if ($LASTEXITCODE) { throw 'The build failed.' }
    $kind = if ($Dev) { 'debug' } else { 'release' }
    Copy-Item "$target\$kind\synesthesia.exe" "$PSScriptRoot\Synesthesia.exe" -Force
    Write-Host "Ready: $PSScriptRoot\Synesthesia.exe"
} finally {
    $env:PATH = $oldPath; $env:CARGO_TARGET_DIR = $oldTarget; $env:CARGO_ENCODED_RUSTFLAGS = $oldFlags
}
