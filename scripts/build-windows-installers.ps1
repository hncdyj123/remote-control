param(
    [ValidateSet("all", "exe", "msi", "portable")]
    [string]$Format = "all",
    [switch]$SkipCargoBuild
)

$ErrorActionPreference = "Stop"
$RootDir = Split-Path -Parent $PSScriptRoot
$ClientDir = Join-Path $RootDir "client-rust"
$InstallerDir = Join-Path $ClientDir "installer"
$DistWinDir = Join-Path $RootDir "dist\windows"
$ClientExe = Join-Path $RootDir "target\release\rc-client.exe"
$IconPath = Join-Path $InstallerDir "app.ico"

# Inherit persisted Windows User environment variables when launched from a non-login shell
foreach ($varName in @("RUSTUP_HOME", "CARGO_HOME", "INNO_SETUP_DIR", "WIX")) {
    if (-not (Get-Item "Env:$varName" -ErrorAction SilentlyContinue)) {
        $userVal = [Environment]::GetEnvironmentVariable($varName, "User")
        if ($userVal) {
            Set-Item "Env:$varName" -Value $userVal
        }
    }
}
$userPath = [Environment]::GetEnvironmentVariable("Path", "User")
if ($userPath) {
    foreach ($entry in ($userPath -split ";")) {
        if ($entry -and ($env:Path -notlike "*$entry*")) {
            $env:Path = "$entry;$env:Path"
        }
    }
}

function Get-CargoPackageVersion {
    param([string]$CargoTomlPath)
    $content = Get-Content -Path $CargoTomlPath -Raw
    if ($content -match '(?m)^\s*version\s*=\s*"([^"]+)"') {
        return $Matches[1]
    }
    return "1.0.0"
}

function New-AppIconFile {
    param([string]$OutputPath)
    Add-Type -AssemblyName System.Drawing

    $sizes = @(16, 32, 48, 64, 128, 256)
    $pngBlobs = New-Object System.Collections.Generic.List[byte[]]

    foreach ($size in $sizes) {
        $bmp = New-Object System.Drawing.Bitmap($size, $size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
        for ($y = 0; $y -lt $size; $y++) {
            for ($x = 0; $x -lt $size; $x++) {
                $fx = ($x + 0.5) * (32.0 / $size)
                $fy = ($y + 0.5) * (32.0 / $size)

                $half = 14.0
                $cx = [Math]::Abs($fx - 16.0)
                $cy = [Math]::Abs($fy - 16.0)
                $r = 6.5
                $qx = [Math]::Max($cx - ($half - $r), 0.0)
                $qy = [Math]::Max($cy - ($half - $r), 0.0)
                $dist = [Math]::Sqrt($qx * $qx + $qy * $qy) - $r

                if ($dist -le 0.5) {
                    $alpha = [Math]::Max(0.0, [Math]::Min(1.0, 0.5 - $dist))
                    $t = [Math]::Max(0.0, [Math]::Min(1.0, $fy / 32.0))
                    # Desktop & Mobile Rose-Pink gradient: #E03B56 (224,59,86) -> #CA2E48 (202,46,72)
                    $red = [int](224.0 * (1.0 - $t) + 202.0 * $t)
                    $green = [int](59.0 * (1.0 - $t) + 46.0 * $t)
                    $blue = [int](86.0 * (1.0 - $t) + 72.0 * $t)

                    $onMonitorOuter = ($fx -ge 7.0 -and $fx -le 25.0 -and $fy -ge 8.0 -and $fy -le 20.0)
                    $inMonitorInner = ($fx -ge 9.0 -and $fx -le 23.0 -and $fy -ge 10.0 -and $fy -le 18.0)
                    $onStand = (($fx -ge 14.0 -and $fx -le 18.0 -and $fy -ge 20.0 -and $fy -le 22.5) -or
                                ($fx -ge 11.0 -and $fx -le 21.0 -and $fy -ge 22.0 -and $fy -le 23.8))
                    $dotDx = $fx - 16.0
                    $dotDy = $fy - 14.0
                    $onDot = (($dotDx * $dotDx + $dotDy * $dotDy) -le 4.2)

                    if (($onMonitorOuter -and -not $inMonitorInner) -or $onStand -or $onDot) {
                        $red = 255; $green = 255; $blue = 255
                    }

                    $aByte = [int][Math]::Round($alpha * 255.0)
                    $bmp.SetPixel($x, $y, [System.Drawing.Color]::FromArgb($aByte, $red, $green, $blue))
                } else {
                    $bmp.SetPixel($x, $y, [System.Drawing.Color]::FromArgb(0, 0, 0, 0))
                }
            }
        }
        $ms = New-Object System.IO.MemoryStream
        $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
        $pngBlobs.Add($ms.ToArray())
        $ms.Dispose()
        $bmp.Dispose()
    }

    $outStream = New-Object System.IO.MemoryStream
    $writer = New-Object System.IO.BinaryWriter($outStream)
    # ICONDIR header
    $writer.Write([uint16]0)
    $writer.Write([uint16]1)
    $writer.Write([uint16]$sizes.Count)

    $offset = 6 + (16 * $sizes.Count)
    for ($i = 0; $i -lt $sizes.Count; $i++) {
        $sz = $sizes[$i]
        $blob = $pngBlobs[$i]
        $dimByte = if ($sz -ge 256) { [byte]0 } else { [byte]$sz }
        $writer.Write($dimByte)
        $writer.Write($dimByte)
        $writer.Write([byte]0)
        $writer.Write([byte]0)
        $writer.Write([uint16]1)
        $writer.Write([uint16]32)
        $writer.Write([uint32]$blob.Length)
        $writer.Write([uint32]$offset)
        $offset += $blob.Length
    }
    foreach ($blob in $pngBlobs) {
        $writer.Write($blob)
    }
    $writer.Flush()
    [System.IO.File]::WriteAllBytes($OutputPath, $outStream.ToArray())
    $writer.Dispose()
    $outStream.Dispose()
}

function Find-Iscc {
    $cmd = Get-Command "ISCC.exe" -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    $candidates = @()
    if ($env:INNO_SETUP_DIR) { $candidates += (Join-Path $env:INNO_SETUP_DIR "ISCC.exe") }
    $candidates += @(
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
        "${env:ProgramFiles}\Inno Setup 6\ISCC.exe",
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
    )
    foreach ($p in $candidates) {
        if ($p -and (Test-Path $p)) { return $p }
    }
    return $null
}

function Find-WixBin {
    $candle = Get-Command "candle.exe" -ErrorAction SilentlyContinue
    if ($candle) { return (Split-Path -Parent $candle.Source) }

    $candidates = @()
    if ($env:WIX) {
        $candidates += (Join-Path $env:WIX "bin")
        $candidates += $env:WIX
    }
    $candidates += @(
        "${env:ProgramFiles(x86)}\WiX Toolset v3.14\bin",
        "${env:ProgramFiles(x86)}\WiX Toolset v3.11\bin",
        "${env:ProgramFiles}\WiX Toolset v3.14\bin"
    )
    foreach ($dir in $candidates) {
        if ($dir -and (Test-Path (Join-Path $dir "candle.exe")) -and (Test-Path (Join-Path $dir "light.exe"))) {
            return $dir
        }
    }
    return $null
}

$Version = Get-CargoPackageVersion (Join-Path $ClientDir "Cargo.toml")
Write-Host "==> RemoteControl Windows Packaging (version: $Version, format: $Format)" -ForegroundColor Cyan

if (-not $SkipCargoBuild) {
    Write-Host "==> [1/4] Building Rust Windows Desktop Client (release)..." -ForegroundColor Cyan
    Push-Location $ClientDir
    try {
        cargo build --release
        if ($LASTEXITCODE -ne 0) { throw "Rust client release build failed" }
    } finally {
        Pop-Location
    }
} elseif (-not (Test-Path $ClientExe)) {
    throw "rc-client.exe not found at $ClientExe. Run without -SkipCargoBuild first."
}

New-Item -ItemType Directory -Force -Path $DistWinDir | Out-Null
New-Item -ItemType Directory -Force -Path $InstallerDir | Out-Null

Write-Host "==> Regenerating multi-resolution rose-pink app.ico..." -ForegroundColor Cyan
New-AppIconFile -OutputPath $IconPath

if ($Format -eq "all" -or $Format -eq "portable") {
    Write-Host "==> [2/4] Copying standalone portable executable..." -ForegroundColor Cyan
    $PortableOut = Join-Path $DistWinDir "rc-client-$Version-x64-portable.exe"
    Copy-Item -Path $ClientExe -Destination $PortableOut -Force
}

if ($Format -eq "all" -or $Format -eq "exe") {
    Write-Host "==> [3/4] Building Windows .exe installer (Inno Setup 6)..." -ForegroundColor Cyan
    $iscc = Find-Iscc
    if (-not $iscc) {
        throw "Inno Setup 6 (ISCC.exe) not found. Install via: winget install --id JRSoftware.InnoSetup --exact"
    }

    $innoDir = Split-Path -Parent $iscc
    $zhIsl = @(
        (Join-Path $innoDir "Languages\ChineseSimplified.isl"),
        (Join-Path $innoDir "Languages\Unofficial\ChineseSimplified.isl")
    ) | Where-Object { Test-Path $_ } | Select-Object -First 1

    $issArgs = @(
        "/DMyAppVersion=$Version",
        "/DMyAppExeSource=$ClientExe",
        "/DMyOutputDir=$DistWinDir"
    )
    if ($zhIsl) {
        $issArgs += "/DHasChineseSimplified"
        $issArgs += "/DChineseSimplifiedIsl=$zhIsl"
    }
    $issArgs += (Join-Path $InstallerDir "rc-client.iss")

    & $iscc @issArgs
    if ($LASTEXITCODE -ne 0) { throw "Inno Setup (.exe) build failed" }
}

if ($Format -eq "all" -or $Format -eq "msi") {
    Write-Host "==> [4/4] Building Windows .msi installer (WiX Toolset v3)..." -ForegroundColor Cyan
    $wixBin = Find-WixBin
    if (-not $wixBin) {
        throw "WiX Toolset v3 (candle.exe / light.exe) not found. Install via: winget install --id WiXToolset.WiXToolset --exact"
    }

    $candle = Join-Path $wixBin "candle.exe"
    $light = Join-Path $wixBin "light.exe"
    $objDir = Join-Path $ClientDir "target\wix"
    New-Item -ItemType Directory -Force -Path $objDir | Out-Null

    $wixObj = Join-Path $objDir "rc-client.wixobj"
    $msiOut = Join-Path $DistWinDir "RemoteControl-$Version-x64.msi"

    & $candle `
        -nologo `
        -arch x64 `
        "-dProductVersion=$Version" `
        "-dClientExePath=$ClientExe" `
        "-dInstallerDir=$InstallerDir" `
        -ext WixUIExtension `
        -ext WixUtilExtension `
        -out $wixObj `
        (Join-Path $InstallerDir "rc-client.wxs")
    if ($LASTEXITCODE -ne 0) { throw "WiX candle.exe failed" }

    $lightArgs = @(
        "-nologo",
        "-ext", "WixUIExtension",
        "-ext", "WixUtilExtension",
        "-cultures:zh-cn",
        "-spdb"
    )
    if ($env:GITHUB_ACTIONS -eq "true") {
        $lightArgs += "-sval"
    }
    $lightArgs += @("-out", $msiOut, $wixObj)

    & $light @lightArgs
    if ($LASTEXITCODE -ne 0) { throw "WiX light.exe failed" }
}

Write-Host "==> Done! Windows packages generated in: $DistWinDir" -ForegroundColor Green
Get-ChildItem -Path $DistWinDir | Select-Object Name, Length, LastWriteTime
