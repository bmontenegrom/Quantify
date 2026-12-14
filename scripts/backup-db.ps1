$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)

$dbUrl = if ($env:DATABASE_URL) { $env:DATABASE_URL } else { 'sqlite:data/quantify.db' }
if ($dbUrl -notlike 'sqlite:*') {
    throw "DATABASE_URL no apunta a SQLite ($dbUrl); hace el backup a mano."
}
$dbPath = $dbUrl.Substring('sqlite:'.Length)

if (-not (Test-Path $dbPath)) {
    throw "No existe $dbPath; nada para respaldar."
}

if (-not (Get-Command sqlite3 -ErrorAction SilentlyContinue)) {
    throw "Falta el binario sqlite3 en PATH; instalalo (necesario para un backup consistente, un copy crudo puede quedar incompleto si hay -wal pendiente)."
}

$backupDir = "data/backups"
New-Item -ItemType Directory -Force -Path $backupDir | Out-Null
$timestamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$dest = (Join-Path (Resolve-Path -LiteralPath $backupDir).Path "quantify-$timestamp.db") -replace '\\', '/'

sqlite3 $dbPath ".backup '$dest'"
Write-Host "Backup creado: $dest"

$uploadDir = if ($env:UPLOAD_DIR) { $env:UPLOAD_DIR } else { 'data/uploads' }
$filesDest = $null
try {
    if (Test-Path -LiteralPath $uploadDir) {
        $backupFull = (Resolve-Path -LiteralPath $backupDir).Path.TrimEnd('\') + '\'
        $uploadFull = (Resolve-Path -LiteralPath $uploadDir).Path.TrimEnd('\') + '\'
        $items = Get-ChildItem -Force -LiteralPath $uploadDir
        if ($backupFull.StartsWith($uploadFull, [StringComparison]::OrdinalIgnoreCase)) {
            Write-Warning "UPLOAD_DIR contiene la carpeta de backups: no se archivan los uploads"
        } elseif ($items) {
            $filesDest = Join-Path (Resolve-Path -LiteralPath $backupDir).Path "quantify-$timestamp-files.zip"
            Compress-Archive -LiteralPath $items.FullName -DestinationPath $filesDest -Force
            Write-Host "Backup de archivos creado: $filesDest"
        }
    }
} catch {
    if ($filesDest) { Remove-Item -LiteralPath $filesDest -Force -ErrorAction SilentlyContinue }
    Write-Warning "No se pudieron archivar los archivos subidos ($($_.Exception.Message)); el backup de la base quedó en $dest."
}
