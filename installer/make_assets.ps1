# Генерация графических ресурсов ATSim: значка приложения (.ico) и картинок мастера установки.
# Запуск:  powershell -NoProfile -ExecutionPolicy Bypass -File installer\make_assets.ps1
param(
    [string]$Root = (Split-Path -Parent $PSScriptRoot)
)
Add-Type -AssemblyName System.Drawing
$ErrorActionPreference = 'Stop'

$assetsDir = Join-Path $Root 'assets'
$instDir = Join-Path $Root 'installer'
New-Item -ItemType Directory -Force $assetsDir | Out-Null

function New-RoundedPath([single]$x, [single]$y, [single]$w, [single]$h, [single]$r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = [single](2 * $r)
    if ($d -gt $w) { $d = $w }
    if ($d -gt $h) { $d = $h }
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    return $p
}

function New-Color([string]$hex) { return [System.Drawing.ColorTranslator]::FromHtml($hex) }

# Рисует фирменный значок (микросхема с выводами и янтарным светодиодом) в квадрате size x size.
# Если withBg = $true — на синем скруглённом фоне, иначе только сам чип (для тёмных панелей).
function Draw-Logo($g, [single]$size, [bool]$withBg = $true) {
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $u = $size / 64.0
    if ($withBg) {
        $bg = New-RoundedPath 0 0 $size $size ([single](14.0 * $u))
        $rect = New-Object System.Drawing.RectangleF(0, 0, $size, $size)
        $brush = New-Object System.Drawing.Drawing2D.LinearGradientBrush($rect, (New-Color '#0067C0'), (New-Color '#2390EE'), [single]90.0)
        $g.FillPath($brush, $bg)
        $brush.Dispose(); $bg.Dispose()
    }
    # Выводы: по четыре с каждой стороны
    $pinCol = if ($withBg) { New-Color '#E9EFF6' } else { New-Color '#DCE9FA' }
    $pinBrush = New-Object System.Drawing.SolidBrush($pinCol)
    $pinW = [single](2.2 * $u)
    foreach ($i in 0..3) {
        $p = [single]((23.0 + $i * 6.0) * $u)
        $g.FillRectangle($pinBrush, [single]($p - $pinW / 2), [single](9.5 * $u), $pinW, [single](9.0 * $u))
        $g.FillRectangle($pinBrush, [single]($p - $pinW / 2), [single](45.5 * $u), $pinW, [single](9.0 * $u))
        $g.FillRectangle($pinBrush, [single](9.5 * $u), [single]($p - $pinW / 2), [single](9.0 * $u), $pinW)
        $g.FillRectangle($pinBrush, [single](45.5 * $u), [single]($p - $pinW / 2), [single](9.0 * $u), $pinW)
    }
    $pinBrush.Dispose()
    # Корпус микросхемы
    $body = New-RoundedPath ([single](17.5 * $u)) ([single](17.5 * $u)) ([single](29.0 * $u)) ([single](29.0 * $u)) ([single](4.5 * $u))
    $bodyBrush = New-Object System.Drawing.SolidBrush((New-Color '#1A212D'))
    $edgePen = New-Object System.Drawing.Pen((New-Color '#0A0E15'), [single]([Math]::Max(1.0, 1.4 * $u)))
    $g.FillPath($bodyBrush, $body)
    $g.DrawPath($edgePen, $body)
    # Внутренняя рамка кристалла
    $inner = New-RoundedPath ([single](22.0 * $u)) ([single](22.0 * $u)) ([single](20.0 * $u)) ([single](20.0 * $u)) ([single](2.2 * $u))
    $innerPen = New-Object System.Drawing.Pen((New-Color '#44526A'), [single]([Math]::Max(1.0, 1.2 * $u)))
    $g.DrawPath($innerPen, $inner)
    # Янтарный светодиод в центре
    $cx = [single](32.0 * $u); $cy = [single](32.0 * $u)
    $glow = New-Object System.Drawing.SolidBrush((New-Color '#FFA928'))
    $g.FillEllipse($glow, [single]($cx - 6.6 * $u), [single]($cy - 6.6 * $u), [single](13.2 * $u), [single](13.2 * $u))
    $glow.Dispose()
    $core = New-Object System.Drawing.SolidBrush((New-Color '#FFD35A'))
    $g.FillEllipse($core, [single]($cx - 4.1 * $u), [single]($cy - 4.1 * $u), [single](8.2 * $u), [single](8.2 * $u))
    $core.Dispose()
    $hi = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(150, 255, 255, 255))
    $g.FillEllipse($hi, [single]($cx - 2.6 * $u), [single]($cy - 2.8 * $u), [single](2.4 * $u), [single](2.4 * $u))
    $hi.Dispose()
    $body.Dispose(); $bodyBrush.Dispose(); $edgePen.Dispose(); $inner.Dispose(); $innerPen.Dispose()
}

# ---------------- ICO ----------------
function Get-IconFrames([int]$size) {
    $bmp = New-Object System.Drawing.Bitmap($size, $size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.Clear([System.Drawing.Color]::Transparent)
    Draw-Logo $g ([single]$size) $true
    $g.Dispose()
    $rect = New-Object System.Drawing.Rectangle(0, 0, $size, $size)
    $data = $bmp.LockBits($rect, [System.Drawing.Imaging.ImageLockMode]::ReadOnly, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $stride = $data.Stride
    $bytes = New-Object byte[] ($stride * $size)
    [System.Runtime.InteropServices.Marshal]::Copy($data.Scan0, $bytes, 0, $bytes.Length)
    $bmp.UnlockBits($data)
    $bmp.Dispose()
    return ,@($size, $bytes, $stride)
}

function Build-IcoFrame([int]$size, $pixels, [int]$stride) {
    # 32-битный DIB (XOR + AND маска), строки снизу вверх
    $ms = New-Object System.IO.MemoryStream
    $bw = New-Object System.IO.BinaryWriter($ms)
    $andRow = [int]([Math]::Floor(($size + 31) / 32) * 4)
    $bw.Write([uint32]40)
    $bw.Write([int32]$size)
    $bw.Write([int32]($size * 2))
    $bw.Write([uint16]1)
    $bw.Write([uint16]32)
    $bw.Write([uint32]0)
    $bw.Write([uint32]($size * $size * 4 + $andRow * $size))
    $bw.Write([int32]0); $bw.Write([int32]0)
    $bw.Write([uint32]0); $bw.Write([uint32]0)
    for ($y = $size - 1; $y -ge 0; $y--) {
        for ($x = 0; $x -lt $size; $x++) {
            $o = $y * $stride + $x * 4
            # BGRA
            $bw.Write([byte]$pixels[$o + 0])
            $bw.Write([byte]$pixels[$o + 1])
            $bw.Write([byte]$pixels[$o + 2])
            $bw.Write([byte]$pixels[$o + 3])
        }
    }
    # AND-маска: 1 = прозрачный
    for ($y = $size - 1; $y -ge 0; $y--) {
        $row = New-Object byte[] $andRow
        for ($x = 0; $x -lt $size; $x++) {
            if ($pixels[$y * $stride + $x * 4 + 3] -eq 0) {
                $row[[int][Math]::Floor($x / 8)] = $row[[int][Math]::Floor($x / 8)] -bor (0x80 -shr ($x % 8))
            }
        }
        $bw.Write($row)
    }
    $bw.Flush()
    return $ms.ToArray()
}

function Build-PngFrame([int]$size) {
    $bmp = New-Object System.Drawing.Bitmap($size, $size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.Clear([System.Drawing.Color]::Transparent)
    Draw-Logo $g ([single]$size) $true
    $g.Dispose()
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    return $ms.ToArray()
}

$icoSizes = @(16, 24, 32, 48, 64, 128, 256)
$frames = @()
foreach ($s in $icoSizes) {
    if ($s -eq 256) {
        $frames += ,@($s, (Build-PngFrame $s))
    } else {
        $f = Get-IconFrames $s
        $frames += ,@($s, (Build-IcoFrame $s $f[1] $f[2]))
    }
}
$icoPath = Join-Path $assetsDir 'atsim.ico'
$fs = [System.IO.File]::Create($icoPath)
$bw = New-Object System.IO.BinaryWriter($fs)
$bw.Write([uint16]0); $bw.Write([uint16]1); $bw.Write([uint16]$frames.Count)
$offset = 6 + 16 * $frames.Count
foreach ($fr in $frames) {
    $s = $fr[0]; $data = $fr[1]
    $bw.Write([byte]($(if ($s -ge 256) { 0 } else { $s })))
    $bw.Write([byte]($(if ($s -ge 256) { 0 } else { $s })))
    $bw.Write([byte]0); $bw.Write([byte]0)
    $bw.Write([uint16]1); $bw.Write([uint16]32)
    $bw.Write([uint32]$data.Length)
    $bw.Write([uint32]$offset)
    $offset += $data.Length
}
foreach ($fr in $frames) { $bw.Write([byte[]]$fr[1]) }
$bw.Flush(); $fs.Close()
Write-Output "ICO: $icoPath ($((Get-Item $icoPath).Length) bytes, $($frames.Count) sizes)"

# ---------------- Картинки мастера установки (Inno Setup) ----------------
# Большая картинка 492x942 (пропорция 164:314) — левая панель Welcome/Finish.
$W = 492; $H = 942
$bmp = New-Object System.Drawing.Bitmap($W, $H, [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
$g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
$rect = New-Object System.Drawing.Rectangle(0, 0, $W, $H)
$bg = New-Object System.Drawing.Drawing2D.LinearGradientBrush($rect, (New-Color '#0A2A55'), (New-Color '#0C5AA8'), [single]90.0)
$g.FillRectangle($bg, $rect)
$bg.Dispose()
# Декоративные полупрозрачные круги
$c1 = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(18, 255, 255, 255))
$g.FillEllipse($c1, -170, -190, 520, 520)
$g.FillEllipse($c1, 250, 560, 420, 420)
$c1.Dispose()
$c2 = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(14, 255, 255, 255))
$g.FillEllipse($c2, 300, -140, 300, 300)
$c2.Dispose()
# Дорожки-«провода» на фоне
$tracePen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(40, 255, 255, 255), 2.0)
foreach ($y in @(64, 112, 160, 190)) {
    $g.DrawLine($tracePen, 30, $y, 132, $y)
    $g.DrawLine($tracePen, 360, $y, 462, $y)
}
foreach ($y in @(742, 780, 812, 850)) {
    $g.DrawLine($tracePen, 56, $y, 170, $y)
    $g.DrawLine($tracePen, 330, $y, 440, $y)
}
$tracePen.Dispose()
# Значок на светлой «карточке»
$card = New-RoundedPath 116 150 260 260 44
$cardBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(235, 255, 255, 255))
$g.FillPath($cardBrush, $card)
$cardPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(60, 255, 255, 255), 2.0)
$g.DrawPath($cardPen, $card)
$card.Dispose(); $cardBrush.Dispose(); $cardPen.Dispose()
$g.TranslateTransform(156, 190)
Draw-Logo $g ([single]180) $true
$g.ResetTransform()
# Заголовок и подписи
$sf = New-Object System.Drawing.StringFormat
$sf.Alignment = [System.Drawing.StringAlignment]::Center
$white = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 246, 250, 255))
$soft = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(230, 198, 224, 250))
$faint = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(190, 158, 196, 234))
$fontTitle = New-Object System.Drawing.Font('Segoe UI', [single]58, [System.Drawing.FontStyle]::Bold, [System.Drawing.GraphicsUnit]::Pixel)
$fontSub = New-Object System.Drawing.Font('Segoe UI', [single]25, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
$fontSmall = New-Object System.Drawing.Font('Segoe UI', [single]20, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
$fontVer = New-Object System.Drawing.Font('Segoe UI', [single]18, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
$g.DrawString('ATSim', $fontTitle, $white, (New-Object System.Drawing.PointF(246, 474)), $sf)
$g.DrawString('Отладчик и симулятор схем', $fontSub, $soft, (New-Object System.Drawing.PointF(246, 548)), $sf)
$g.DrawString('для 8-битных AVR', $fontSub, $soft, (New-Object System.Drawing.PointF(246, 580)), $sf)
$linePen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(80, 255, 255, 255), 2.0)
$g.DrawLine($linePen, 170, 636, 322, 636)
$linePen.Dispose()
$g.DrawString('ATtiny13  ·  ATmega8', $fontSmall, $faint, (New-Object System.Drawing.PointF(246, 662)), $sf)
$g.DrawString('Rust · egui  ·  версия 0.1.0', $fontVer, $faint, (New-Object System.Drawing.PointF(246, 874)), $sf)
$g.Dispose()
$largePath = Join-Path $instDir 'wizard-large.png'
$bmp.Save($largePath, [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()
Write-Output "Wizard large: $largePath"

# Маленькая квадратная картинка 160x160 (верхний правый угол страниц мастера)
$S = 160
$bmp = New-Object System.Drawing.Bitmap($S, $S, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.Clear([System.Drawing.Color]::Transparent)
Draw-Logo $g ([single]$S) $true
$g.Dispose()
$smallPath = Join-Path $instDir 'wizard-small.png'
$bmp.Save($smallPath, [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()
Write-Output "Wizard small: $smallPath"
