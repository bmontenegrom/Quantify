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

sqlite3 "$db_path" ".backup '$dest'"
echo "Backup creado: $dest"

upload_dir="${UPLOAD_DIR:-data/uploads}"
if [ -d "$upload_dir" ]; then
  upload_abs="$(cd "$upload_dir" && pwd -P)"
  backup_abs="$(cd "$backup_dir" && pwd -P)"
  case "$backup_abs/" in
    "$upload_abs"/*)
      echo "Aviso: UPLOAD_DIR contiene la carpeta de backups: no se archivan los uploads" >&2
      exit 0
      ;;
  esac
  files_dest="$backup_dir/quantify-$timestamp-files.tar.gz"
  status=0
  tar -czf "$files_dest" -C "$upload_abs" . || status=$?
  if [ "$status" -eq 0 ]; then
    echo "Backup de archivos creado: $files_dest"
  elif [ "$status" -eq 1 ] && tar --version 2>/dev/null | grep -q GNU; then
    echo "Backup de archivos creado: $files_dest"
    echo "Aviso: algunos archivos cambiaron durante el archivado (tar salió con 1); $files_dest puede estar incompleto." >&2
  else
    echo "Aviso: no se pudieron archivar los archivos subidos (tar salió con $status); el backup de la base quedó en $dest." >&2
  fi
fi
