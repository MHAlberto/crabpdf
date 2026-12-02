[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^(x86_64|i686|aarch64)-(pc-windows-msvc|unknown-linux-gnu|apple-darwin)$')][string]$Target,
    [string]$Python = 'python',
    [switch]$Ocr,
    [switch]$Statistics,
    [switch]$ReadingGuide,
    [switch]$PdfOrganizer,
    [switch]$PdfEditor
)
$ErrorActionPreference = 'Stop'
$selected = @($Ocr, $Statistics, $ReadingGuide, $PdfOrganizer, $PdfEditor) | Where-Object { $_ }
if (@($selected).Count -gt 1) { throw 'Elige una herramienta por invocación.' }
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
Push-Location -LiteralPath $root
try {
    $packageDir = Join-Path $root 'artifacts/site-extensions'
    New-Item -ItemType Directory -Force $packageDir | Out-Null
    if ($Ocr) {
        & $Python 'extensions/math-ocr/package.py' $Target
        if ($LASTEXITCODE) { throw 'No se pudo empaquetar OCR.' }
        return
    }
    $name = if ($Statistics) { 'reading-stats' }
        elseif ($ReadingGuide) { 'reading-guide' }
        elseif ($PdfOrganizer) { 'pdf-organizer' }
        elseif ($PdfEditor) { 'pdf-editor' }
        else { 'pomodoro' }
    $folder = Join-Path $root "artifacts/extension-build/$name-$Target"
    New-Item -ItemType Directory -Force $folder | Out-Null
    $manifest = [IO.File]::ReadAllText((Join-Path $root "extensions/$name/extension.toml"))
    $manifest.Replace('@TARGET@', $Target).Replace('@EXE@', '') | Set-Content -LiteralPath (Join-Path $folder 'extension.toml') -Encoding utf8NoBOM
    Copy-Item -LiteralPath 'LICENSE' -Destination (Join-Path $folder 'LICENSE') -Force
    $archive = Join-Path $packageDir "$name-$Target.zip"
    $stream = [IO.File]::Create($archive)
    try {
        $zip = [IO.Compression.ZipArchive]::new($stream, [IO.Compression.ZipArchiveMode]::Create, $true)
        try {
            foreach ($file in @('extension.toml', 'LICENSE')) {
                $source = Join-Path $folder $file
                if ($PdfOrganizer -or $PdfEditor) {
                    $entry = $zip.CreateEntry($file, [IO.Compression.CompressionLevel]::Optimal)
                    $entry.LastWriteTime = [DateTimeOffset]'2000-01-01T00:00:00Z'
                    $inputFile = [IO.File]::OpenRead($source)
                    try {
                        $zipFile = $entry.Open()
                        try { $inputFile.CopyTo($zipFile) } finally { $zipFile.Dispose() }
                    } finally { $inputFile.Dispose() }
                } else {
                    [IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                        $zip, $source, $file, [IO.Compression.CompressionLevel]::Optimal
                    ) | Out-Null
                }
            }
        } finally { $zip.Dispose() }
    } finally { $stream.Dispose() }
    Write-Output $archive
} finally { Pop-Location }
