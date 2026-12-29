# Сборка установочного пакета ATSim (Inno Setup 6.6+ / 7.x).
# Пример:  powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1
# При необходимости укажите путь к компилятору:  -Iscc "C:\...\Inno Setup 7\ISCC.exe"
# Номер сборки (третья цифра версии 0.1.N): -BuildNumber 12, переменная ATSIM_BUILD_NUMBER
# или (если не заданы) цифра из Cargo.toml. Старшие цифры (major.minor) берутся из Cargo.toml.
param(
    [string]$Iscc = "",
    [switch]$SkipCargo,
    [string]$BuildNumber = ""
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"

# --- Версия: major.minor из Cargo.toml, третья цифра — номер сборки ---
$cargoText = Get-Content (Join-Path $root 'Cargo.toml') -Raw -Encoding UTF8
if ($cargoText -notmatch '(?m)^version\s*=\s*"(\d+)\.(\d+)\.(\d+)"') {
    throw "Не удалось прочитать версию из Cargo.toml"
}
$major = $Matches[1]; $minor = $Matches[2]; $patch = $Matches[3]
if (-not $BuildNumber) { $BuildNumber = $env:ATSIM_BUILD_NUMBER }
if ($BuildNumber) {
    $BuildNumber = "$BuildNumber".Trim()
    if ($BuildNumber -notmatch '^\d+$') { throw "Номер сборки должен быть целым неотрицательным числом: $BuildNumber" }
    $patch = $BuildNumber
}
$version = "$major.$minor.$patch"
$env:ATSIM_BUILD_NUMBER = $patch
$env:ATSIM_VERSION = $version
Write-Host "==> Версия: $version (сборка $patch)"

if (-not $SkipCargo) {
    Write-Host "==> cargo build --release"
    Push-Location $root
    cmd /c "cargo build --release 2> target\build_rel.log"
    $code = $LASTEXITCODE
    Get-Content (Join-Path $root 'target\build_rel.log') -Encoding UTF8 | Select-Object -Last 4 | ForEach-Object { Write-Host "    $_" }
    Pop-Location
    if ($code -ne 0) { throw "cargo build --release завершился с ошибкой ($code)" }
}

if (-not (Test-Path (Join-Path $root 'assets\atsim.ico'))) {
    Write-Host "==> генерация значков и картинок мастера"
    & (Join-Path $PSScriptRoot 'make_assets.ps1') -Root $root
}

if (-not $Iscc) {
    $candidates = @(
        $env:ISCC,
        (Get-Command ISCC.exe -ErrorAction SilentlyContinue | ForEach-Object { $_.Source }),
        (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 7\ISCC.exe'),
        (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe'),
        'C:\Program Files\Inno Setup 7\ISCC.exe',
        'C:\Program Files\Inno Setup 6\ISCC.exe',
        'C:\Program Files (x86)\Inno Setup 7\ISCC.exe',
        'C:\Program Files (x86)\Inno Setup 6\ISCC.exe',
        (Join-Path $root '.tools\InnoSetup7\ISCC.exe')
    ) | Where-Object { $_ -and (Test-Path $_) }
    if ($candidates.Count -gt 0) { $Iscc = $candidates[0] }
}
if (-not $Iscc -or -not (Test-Path $Iscc)) {
    throw "Не найден ISCC.exe (Inno Setup 6.6+ или 7.x). Установите Inno Setup и передайте -Iscc <путь к ISCC.exe>."
}

$script = Join-Path $PSScriptRoot 'atsim.iss'
Write-Host "==> ISCC: $Iscc (/DAppVersion=$version)"
Push-Location $root
& $Iscc "/DAppVersion=$version" $script
$code = $LASTEXITCODE
Pop-Location
if ($code -ne 0) { throw "ISCC завершился с ошибкой ($code)" }

$dist = Join-Path $root 'dist'
New-Item -ItemType Directory -Force -Path $dist | Out-Null
$setup = Join-Path $dist "ATSim-$version-setup.exe"
$portable = Join-Path $dist "ATSim-$version-portable.exe"
$built = Join-Path $root 'target\release\atsim.exe'
if (-not (Test-Path $setup)) { throw "Установщик не найден: $setup" }
if (-not (Test-Path $built)) { throw "Не найден $built — выполните cargo build --release" }
Copy-Item $built $portable -Force

# --- Контрольные суммы SHA-256 (формат sha256sum: "<hex>  <имя файла>") ---
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
foreach ($f in @($setup, $portable)) {
    $item = Get-Item $f
    $hash = (Get-FileHash -Algorithm SHA256 $f).Hash.ToLower()
    $name = $item.Name
    [System.IO.File]::WriteAllText("$f.sha256", "$hash  $name`n", $utf8NoBom)
    Write-Host ("    {0}  {1}  ({2:N2} МБ)" -f $hash, $name, ($item.Length / 1MB))
}
Write-Host ("Готово: {0} ({1:N2} МБ), версия {2}" -f $setup, ((Get-Item $setup).Length / 1MB), $version)
