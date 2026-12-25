param(
    [string]$Target = 'x86_64-pc-windows-gnu',
    [string]$VersionOverride = ''
)

$ErrorActionPreference = 'Stop'

$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot '..')
Push-Location $RepoRoot
try {
    # Ensure 64-bit w64devkit and Cargo are on PATH without legacy 32-bit MinGW
    $cleanEntries = ($env:PATH -split ';') | Where-Object { $_ -and $_ -notlike '*MinGW*' }
    $prefix = @()
    $w64Bin = Join-Path $env:USERPROFILE 'w64devkit\bin'
    $cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
    if (Test-Path $w64Bin) { $prefix += $w64Bin }
    if (Test-Path $cargoBin) { $prefix += $cargoBin }
    $env:PATH = (($prefix + $cleanEntries) -join ';')

    if ($VersionOverride) {
        $Version = $VersionOverride.TrimStart('v')
    } else {
        $cargoToml = Get-Content (Join-Path $RepoRoot 'Cargo.toml') -Raw
        if ($cargoToml -match '(?m)^version\s*=\s*"([^"]+)"') {
            $Version = $matches[1]
        } else {
            throw 'Could not parse version from Cargo.toml'
        }
    }

    Write-Host "==> Running unit tests..."
    cargo test --workspace
    if ($LASTEXITCODE -ne 0) { throw "cargo test failed with exit code $LASTEXITCODE" }

    Write-Host "==> Building standalone release binary ($Target)..."
    cargo build --release --target $Target
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }

    $BuiltExe = Join-Path $RepoRoot "target\$Target\release\litemerge.exe"
    if (-not (Test-Path $BuiltExe)) { throw "Built executable not found: $BuiltExe" }

    # Verify PE architecture, subsystem, and DLL imports
    $objdump = Get-Command objdump.exe -ErrorAction SilentlyContinue
    if ($objdump) {
        Write-Host "==> Verifying PE headers and DLL imports..."
        $headers = (& $objdump.Source -f $BuiltExe) -join "`n"
        if ($headers -notmatch 'pei-x86-64') {
            throw "Unexpected binary format (expected pei-x86-64):`n$headers"
        }

        $priv = (& $objdump.Source -p $BuiltExe) -join "`n"
        if ($priv -notmatch 'Subsystem\s+00000002\s+\(Windows GUI\)') {
            throw 'Binary is not compiled with Windows GUI subsystem'
        }

        $dlls = @(
            ($priv -split "`r?`n") |
                Where-Object { $_ -match 'DLL Name:\s*(.+)$' } |
                ForEach-Object { $matches[1].Trim() } |
                Sort-Object -Unique
        )
        Write-Host "    Imported DLLs: $($dlls -join ', ')"

        $allowedSystemDlls = @(
            'kernel32.dll', 'user32.dll', 'gdi32.dll', 'opengl32.dll', 'shell32.dll',
            'ole32.dll', 'oleaut32.dll', 'advapi32.dll', 'combase.dll', 'comctl32.dll',
            'comdlg32.dll', 'dwmapi.dll', 'uxtheme.dll', 'imm32.dll', 'ntdll.dll',
            'msvcrt.dll', 'bcryptprimitives.dll', 'bcrypt.dll', 'propsys.dll',
            'shlwapi.dll', 'winmm.dll', 'userenv.dll', 'ws2_32.dll', 'rpcrt4.dll',
            'crypt32.dll', 'version.dll', 'ucrtbase.dll'
        )
        $forbiddenPatterns = '^(vcruntime|msvcp|libgcc|libwinpthread|libstdc\+\+|webview2loader)'

        foreach ($dll in $dlls) {
            $lower = $dll.ToLowerInvariant()
            if ($lower -match $forbiddenPatterns) {
                throw "Forbidden external runtime DLL dependency found: $dll"
            }
            $isApiSet = $lower -like 'api-ms-win-*' -or $lower -like 'ext-ms-win-*'
            if (-not $isApiSet -and ($allowedSystemDlls -notcontains $lower)) {
                throw "Unexpected non-system DLL dependency found: $dll"
            }
        }
    } else {
        Write-Warning 'objdump.exe not found; skipping PE import verification.'
    }

    # Package final standalone deliverables
    $ReleaseDir = Join-Path $RepoRoot 'release'
    New-Item -ItemType Directory -Path $ReleaseDir -Force | Out-Null

    $running = @(Get-Process -Name 'LiteMerge' -ErrorAction SilentlyContinue)
    foreach ($p in $running) {
        Write-Host "==> Stopping running LiteMerge instance ($($p.Id))..."
        Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
    }
    if ($running.Count -gt 0) { Start-Sleep -Milliseconds 500 }

    $OutExe = Join-Path $ReleaseDir 'LiteMerge.exe'
    Copy-Item $BuiltExe $OutExe -Force

    $PackageName = "LiteMerge-v$Version-windows-x64"
    $ZipPath = Join-Path $ReleaseDir "$PackageName.zip"
    $ShaPath = "$ZipPath.sha256"
    $StageDir = Join-Path ([System.IO.Path]::GetTempPath()) "litemerge_stage_$([guid]::NewGuid().ToString('N'))"
    New-Item -ItemType Directory -Path $StageDir -Force | Out-Null

    try {
        Copy-Item $OutExe (Join-Path $StageDir 'LiteMerge.exe') -Force
        $readmeTxt = @"
LiteMerge v$Version - Lightweight PDF & PPTX Merger (Windows x64)
==================================================================

No installation, Rust, Cargo, LibreOffice, Microsoft Office, or
WebView2 runtime is required for PDF merging or PPTX conversion.
Simply double-click LiteMerge.exe to run.

Features:
- Merge multiple PDF files offline with full quality.
- Convert .pptx presentations to PDF natively in pure Rust (offline).
- Mix PDF and PPTX files together in any order.
- Drag and drop files into the window or click "Browse Files".
- Reorder or remove files before merging.
- Automatically appends (1), (2), ... if the output filename already exists.
- Toggle Light / Dark theme from the header.

Unsupported formats:
- Legacy binary .ppt files are not supported. Save them as .pptx in
  PowerPoint or another presentation editor first.

Privacy:
- 100% local, offline processing. No telemetry, accounts, or internet access.
"@
        Set-Content -Path (Join-Path $StageDir 'README.txt') -Value $readmeTxt -Encoding UTF8

        if (Test-Path $ZipPath) { Remove-Item $ZipPath -Force }
        Compress-Archive -Path (Join-Path $StageDir '*') -DestinationPath $ZipPath -CompressionLevel Optimal -Force

        $hash = (Get-FileHash -Path $ZipPath -Algorithm SHA256).Hash.ToLowerInvariant()
        Set-Content -Path $ShaPath -Value "$hash  $PackageName.zip" -Encoding ASCII
    } finally {
        if (Test-Path $StageDir) { Remove-Item $StageDir -Recurse -Force -ErrorAction SilentlyContinue }
    }

    Write-Host "==> Packaging complete:"
    Get-Item $OutExe, $ZipPath, $ShaPath | Select-Object Name, Length, LastWriteTime
    Write-Host "    SHA256: $hash"
} finally {
    Pop-Location
}
