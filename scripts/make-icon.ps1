# Draws the app icon: a page with a bright scan line, inside viewfinder corners.
# This script is the source of assets\icon.png and assets\icon.ico; no other artwork is used.
#   powershell -NoProfile -File scripts\make-icon.ps1
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$folder = Join-Path (Split-Path -Parent $PSScriptRoot) 'assets'
New-Item -ItemType Directory -Force $folder | Out-Null

function New-Color([string]$hex) { [System.Drawing.ColorTranslator]::FromHtml($hex) }

function New-RoundRect([single]$x, [single]$y, [single]$w, [single]$h, [single]$r) {
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $path.AddArc($x, $y, 2 * $r, 2 * $r, 180, 90)
    $path.AddArc($x + $w - 2 * $r, $y, 2 * $r, 2 * $r, 270, 90)
    $path.AddArc($x + $w - 2 * $r, $y + $h - 2 * $r, 2 * $r, 2 * $r, 0, 90)
    $path.AddArc($x, $y + $h - 2 * $r, 2 * $r, 2 * $r, 90, 90)
    $path.CloseFigure()
    , $path
}

function Get-IconPng([int]$size) {
    $bmp = New-Object System.Drawing.Bitmap $size, $size
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'
    $g.PixelOffsetMode = 'HighQuality'
    $g.ScaleTransform($size / 256, $size / 256)

    $back = New-Object System.Drawing.SolidBrush (New-Color '#12324A')
    $g.FillPath($back, (New-RoundRect 4 4 248 248 48))

    # Small sizes: fewer and thicker strokes.
    $small = $size -le 32
    if (-not $small) {
        $corner = New-Object System.Drawing.Pen (New-Color '#7FB6D6'), 9
        $corner.StartCap = $corner.EndCap = 'Round'
        $corner.LineJoin = 'Round'
        foreach ($c in @(@(32, 32, 1, 1), @(224, 32, -1, 1), @(32, 224, 1, -1), @(224, 224, -1, -1))) {
            $x, $y, $dx, $dy = $c
            $g.DrawLines($corner, [System.Drawing.PointF[]]@(
                    (New-Object System.Drawing.PointF ($x + 30 * $dx), $y),
                    (New-Object System.Drawing.PointF $x, $y),
                    (New-Object System.Drawing.PointF $x, ($y + 30 * $dy))))
        }
    }

    $page = if ($small) { @(44, 28, 168, 200) } else { @(66, 48, 124, 160) }
    $paper = New-Object System.Drawing.SolidBrush (New-Color '#F7F4EC')
    $g.FillPath($paper, (New-RoundRect $page[0] $page[1] $page[2] $page[3] 10))
    $line = New-Object System.Drawing.Pen (New-Color '#35424D'), $(if ($small) { 20 } else { 10 })
    $line.StartCap = $line.EndCap = 'Round'
    $rows = if ($small) { @(@(76, 1.0), @(182, 0.6)) } else { @(@(78, 1.0), @(102, 0.85), @(154, 1.0), @(178, 0.55)) }
    foreach ($row in $rows) {
        $left = $page[0] + 26
        $g.DrawLine($line, [single]$left, [single]$row[0], [single]($left + ($page[2] - 52) * $row[1]), [single]$row[0])
    }

    $beam = New-Object System.Drawing.SolidBrush (New-Color '#18B58A')
    $thick = if ($small) { 30 } else { 14 }
    $g.FillPath($beam, (New-RoundRect 22 (128 - $thick / 2) 212 $thick ($thick / 2 - 0.5)))
    $g.Dispose()

    $stream = New-Object System.IO.MemoryStream
    $bmp.Save($stream, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    , $stream.ToArray()
}

[IO.File]::WriteAllBytes((Join-Path $folder 'icon.png'), (Get-IconPng 256))

# An .ico file: a header, one 16 byte entry for each size, then the pictures.
$sizes = 16, 24, 32, 48, 64, 128, 256
$pictures = @{}
foreach ($size in $sizes) { $pictures[$size] = Get-IconPng $size }
$out = New-Object System.IO.MemoryStream
$w = New-Object System.IO.BinaryWriter $out
$w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
foreach ($size in $sizes) {
    $w.Write([byte]($size % 256)); $w.Write([byte]($size % 256)); $w.Write([uint16]0)
    $w.Write([uint16]1); $w.Write([uint16]32)
    $w.Write([uint32]$pictures[$size].Length); $w.Write([uint32]$offset)
    $offset += $pictures[$size].Length
}
foreach ($size in $sizes) { $w.Write([byte[]]$pictures[$size]) }
$w.Flush()
[IO.File]::WriteAllBytes((Join-Path $folder 'icon.ico'), $out.ToArray())
