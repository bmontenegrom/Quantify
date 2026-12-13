#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

db_url="${DATABASE_URL:-sqlite:data/quantify.db}"
case "$db_url" in
  sqlite:*) db_path="${db_url#sqlite:}" ;;
  *) echo "DATABASE_URL no apunta a SQLite ($db_url); hace el backup a mano." >&2; exit 1 ;;
esac

if [ ! -e "$db_path" ]; then
  echo "No existe $db_path; nada para respaldar." >&2
  exit 1
fi

if ! command -v sqlite3 >/dev/null 2>&1; then
  echo "Falta el binario sqlite3 en PATH; instalalo (necesario para un backup consistente, un cp crudo puede quedar incompleto si hay -wal pendiente)." >&2
  exit 1
fi

backup_dir="data/backups"
mkdir -p "$backup_dir"
timestamp="$(date +%Y%m%d-%H%M%S)"
dest="$backup_dir/quantify-$timestamp.db"

files_dir="${UPLOAD_DIR:-data/uploads}/files"
if [ -d "$files_dir" ]; then
  files_dest="$backup_dir/quantify-$timestamp-files.tar.gz"
  tar -czf "$files_dest" -C "$files_dir" . || [ $? -eq 1 ]
  echo "Backup de archivos creado: $files_dest"
fi

sqlite3 "$db_path" ".backup '$dest'"
echo "Backup creado: $dest"

