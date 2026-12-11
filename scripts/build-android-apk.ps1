param(
    [ValidateSet("arm64-v8a", "all")]
    [string]$Abi = "arm64-v8a",
    [switch]$SkipRustBuild,
    [switch]$DebugApk
)

$ErrorActionPreference = "Stop"
$RootDir = Split-Path -Parent $PSScriptRoot
$MobileDir = Join-Path $RootDir "client-mobile"
$FfiDir = Join-Path $RootDir "crates\rc-mobile-ffi"
$AndroidDir = Join-Path $MobileDir "android"
$JniLibsDir = Join-Path $AndroidDir "app\src\main\jniLibs"
$DistMobileDir = Join-Path $RootDir "dist\mobile"

# Inherit persisted Windows User environment variables when launched from a non-login shell
foreach ($varName in @(
    "RUSTUP_HOME", "CARGO_HOME", "JAVA_HOME",
    "ANDROID_HOME", "ANDROID_SDK_ROOT", "ANDROID_NDK_HOME",
    "PUB_CACHE", "GRADLE_USER_HOME",
    "FLUTTER_STORAGE_BASE_URL", "PUB_HOSTED_URL"
)) {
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
if ($env:ANDROID_HOME -and -not $env:ANDROID_SDK_ROOT) {
    $env:ANDROID_SDK_ROOT = $env:ANDROID_HOME
}
if ($env:ANDROID_HOME -and -not $env:ANDROID_NDK_HOME) {
    $ndkRoot = Join-Path $env:ANDROID_HOME "ndk"
    if (Test-Path $ndkRoot) {
        $latestNdk = Get-ChildItem $ndkRoot -Directory -ErrorAction SilentlyContinue | Sort-Object Name | Select-Object -Last 1
        if ($latestNdk) {
            $env:ANDROID_NDK_HOME = $latestNdk.FullName
        }
    }
}
if (-not $env:USERPROFILE) {
    $env:USERPROFILE = [Environment]::GetFolderPath("UserProfile")
}
if (-not $env:LOCALAPPDATA -and $env:USERPROFILE) {
    $env:LOCALAPPDATA = Join-Path $env:USERPROFILE "AppData\Local"
}
if (-not $env:APPDATA -and $env:USERPROFILE) {
    $env:APPDATA = Join-Path $env:USERPROFILE "AppData\Roaming"
}
if (-not $env:HTTP_PROXY) {
    $reg = Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Internet Settings" -ErrorAction SilentlyContinue
    if ($reg -and $reg.ProxyEnable -eq 1 -and $reg.ProxyServer -and ($reg.ProxyServer -notmatch "=")) {
        $proxyUrl = if ($reg.ProxyServer -match "^https?://") { $reg.ProxyServer } else { "http://$($reg.ProxyServer)" }
        $env:HTTP_PROXY = $proxyUrl
        $env:HTTPS_PROXY = $proxyUrl
    }
}

function Require-Command {
    param([string]$Name, [string]$Hint)
    if (-not (Get-Command $Name -ErrorAction SilentlyContinue)) {
        throw "Required tool '$Name' not found in PATH. $Hint"
    }
}

Write-Host "==> RemoteControl Android APK Build (ABI: $Abi)" -ForegroundColor Cyan

Require-Command "flutter" "Install Flutter SDK: https://docs.flutter.dev/get-started/install/windows"
if (-not $SkipRustBuild) {
    Require-Command "cargo" "Install Rust toolchain via rustup."
    Require-Command "cargo-ndk" "Install via: cargo install cargo-ndk"
}

# 1. Bootstrap Flutter android/ folder if not yet generated
if (-not (Test-Path $AndroidDir)) {
    Write-Host "==> [1/4] Generating Android platform scaffold (com.rc.mobile)..." -ForegroundColor Cyan
    Push-Location $MobileDir
    try {
        flutter create --platforms=android --org com.rc --project-name rc_mobile .
        if ($LASTEXITCODE -ne 0) { throw "flutter create android failed" }
    } finally {
        Pop-Location
    }
}

# Ensure INTERNET & ACCESS_NETWORK_STATE permissions in AndroidManifest.xml
$ManifestPath = Join-Path $AndroidDir "app\src\main\AndroidManifest.xml"
if (Test-Path $ManifestPath) {
    $manifest = Get-Content -Path $ManifestPath -Raw -Encoding UTF8
    $modified = $false
    if ($manifest -notmatch "android\.permission\.INTERNET") {
        $manifest = $manifest -replace "(<manifest[^>]*>)", "`$1`n    <uses-permission android:name=`"android.permission.INTERNET`" />"
        $modified = $true
    }
    if ($manifest -notmatch "android\.permission\.ACCESS_NETWORK_STATE") {
        $manifest = $manifest -replace "(<manifest[^>]*>)", "`$1`n    <uses-permission android:name=`"android.permission.ACCESS_NETWORK_STATE`" />"
        $modified = $true
    }
    if ($modified) {
        Set-Content -Path $ManifestPath -Value $manifest -Encoding UTF8
        Write-Host "    Added INTERNET & ACCESS_NETWORK_STATE permissions to AndroidManifest.xml" -ForegroundColor DarkGray
    }
}

# 2. Cross-compile Rust rc-mobile-ffi into jniLibs/*.so
if (-not $SkipRustBuild) {
    Write-Host "==> [2/4] Cross-compiling rc-mobile-ffi for Android ($Abi)..." -ForegroundColor Cyan
    New-Item -ItemType Directory -Force -Path $JniLibsDir | Out-Null

    $targets = @("arm64-v8a")
    $rustTargets = @("aarch64-linux-android")
    if ($Abi -eq "all") {
        $targets += "armeabi-v7a"
        $rustTargets += "armv7-linux-androideabi"
    }

    foreach ($rt in $rustTargets) {
        rustup target add $rt | Out-Null
    }

    $ndkArgs = @("ndk")
    foreach ($t in $targets) {
        $ndkArgs += "-t"
        $ndkArgs += $t
    }
    $ndkArgs += @("-o", $JniLibsDir, "build", "--release")

    Push-Location $FfiDir
    try {
        & cargo @ndkArgs
        if ($LASTEXITCODE -ne 0) { throw "cargo ndk build failed" }
    } finally {
        Pop-Location
    }
}

# 3. Optional free self-signed JKS keystore generation (no store account / AppID needed)
$KeystorePath = Join-Path $AndroidDir "rc-release-keystore.jks"
$KeyPropsPath = Join-Path $AndroidDir "key.properties"
if (-not $DebugApk -and -not (Test-Path $KeystorePath)) {
    $keytool = Get-Command "keytool" -ErrorAction SilentlyContinue
    if ($keytool) {
        Write-Host "==> [3/4] Generating free local self-signed Android keystore..." -ForegroundColor Cyan
        $storePass = if ($env:RC_KEYSTORE_PASS) {
            $env:RC_KEYSTORE_PASS
        } else {
            $rngBytes = New-Object byte[] 16
            [System.Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($rngBytes)
            ([System.BitConverter]::ToString($rngBytes) -replace "-", "").ToLowerInvariant()
        }
        & keytool -genkeypair -v `
            -keystore $KeystorePath `
            -keyalg RSA `
            -keysize 2048 `
            -validity 10000 `
            -alias rc_mobile `
            -storepass $storePass `
            -keypass $storePass `
            -dname "CN=RemoteControl, OU=Mobile, O=RC, L=Local, ST=Local, C=CN"
        if ($LASTEXITCODE -eq 0) {
            $props = "storePassword=$storePass`nkeyPassword=$storePass`nkeyAlias=rc_mobile`nstoreFile=rc-release-keystore.jks`n"
            $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
            [System.IO.File]::WriteAllText($KeyPropsPath, $props, $utf8NoBom)
            Write-Host "    Self-signed keystore created at $KeystorePath (never commit this file)." -ForegroundColor DarkGray
        }
    }
}

# 4. Build Flutter APK
Write-Host "==> [4/4] Building Flutter Android APK..." -ForegroundColor Cyan
Push-Location $MobileDir
try {
    flutter pub get
    if ($LASTEXITCODE -ne 0) { throw "flutter pub get failed" }

    if ($DebugApk) {
        flutter build apk --debug
    } elseif ($Abi -eq "arm64-v8a") {
        flutter build apk --release --split-per-abi --target-platform android-arm64
    } else {
        flutter build apk --release --split-per-abi --target-platform android-arm,android-arm64
    }
    if ($LASTEXITCODE -ne 0) { throw "flutter build apk failed" }
} finally {
    Pop-Location
}

New-Item -ItemType Directory -Force -Path $DistMobileDir | Out-Null
$ApkOutputDir = Join-Path $MobileDir "build\app\outputs\flutter-apk"
$Apks = Get-ChildItem -Path $ApkOutputDir -Filter "*.apk" -ErrorAction SilentlyContinue
foreach ($apk in $Apks) {
    $dest = Join-Path $DistMobileDir ("RemoteControl-" + $apk.Name)
    Copy-Item -Path $apk.FullName -Destination $dest -Force
}

Write-Host "==> Done! Android APK(s) generated in: $DistMobileDir" -ForegroundColor Green
Get-ChildItem -Path $DistMobileDir -Filter "*.apk" | Select-Object Name, Length, LastWriteTime
