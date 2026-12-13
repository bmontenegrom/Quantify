# Deploy de Quantify

Guía para correr Quantify en producción/laboratorio, especialmente cuando se accede
desde varias PCs en una LAN.

## Variables de entorno

| Variable | Default | Descripción |
|----------|---------|-------------|
| `APP_BIND_ADDR` | `127.0.0.1:8080` | Dirección y puerto donde escucha el server. Para LAN: `0.0.0.0:8080`. |
| `DATABASE_URL` | `sqlite:data/quantify.db` | Ruta de la base SQLite. |
| `UPLOAD_DIR` | `data/uploads` | Carpeta de archivos subidos. |
| `APP_SECRET_KEY` | _(efímera)_ | Clave para derivar los tokens CSRF (HMAC-SHA256). **Obligatoria en deploy real.** |
| `APP_SECURE_COOKIES` | `false` | Si es `true`/`1`, agrega el flag `Secure` a la cookie de sesión (requiere HTTPS/TLS). |

## `APP_SECRET_KEY`: por qué es obligatoria en producción

Los tokens CSRF se derivan con `HMAC-SHA256(APP_SECRET_KEY, session_token)`. Las **sesiones
persisten en SQLite** y sobreviven a un reinicio del server, pero la clave efímera **no**.

Si no configurás `APP_SECRET_KEY`:

1. Al arrancar, el server genera una clave aleatoria y emite un `WARN`.
2. Tras un reinicio, los usuarios siguen logueados (su cookie de sesión sigue siendo válida),
   pero el token CSRF que tienen en memoria ya no coincide con el que deriva la clave nueva.
3. **La primera mutación (guardar, eliminar, revisar) devuelve `403`** hasta que recargan la
   página, momento en que `GET /api/auth/me` les entrega un token CSRF fresco.

Para evitar ese fallo silencioso, configurá una clave **estable y secreta**:

```bash
# Generá una vez y guardala en el entorno (no la commitees):
export APP_SECRET_KEY="$(openssl rand -hex 32)"   # o: uuidgen
```

> Como salvaguarda, el server **se niega a arrancar** si `APP_SECURE_COOKIES=true` (señal de
> deploy con TLS) y `APP_SECRET_KEY` no está configurada.

## Ejemplo: LAN de laboratorio (sin TLS)

```bash
export APP_BIND_ADDR="0.0.0.0:8080"
export DATABASE_URL="sqlite:/var/lib/quantify/quantify.db"
export UPLOAD_DIR="/var/lib/quantify/uploads"
export APP_SECRET_KEY="$(openssl rand -hex 32)"   # generala una vez y dejala fija
export APP_SECURE_COOKIES="false"                 # HTTP plano dentro de la LAN
./quantify
```

Las PCs cliente acceden a `http://<ip-del-server>:8080`.

## Backups

`scripts/backup-db.sh` (o `.ps1` en Windows) usa `sqlite3 <db> ".backup"` (backup online de SQLite,
seguro con el server corriendo y con `-wal` pendiente) para copiar la base a
`data/backups/quantify-<timestamp>.db`. Respeta `DATABASE_URL` si está definida. Requiere el
binario `sqlite3` en el PATH de la máquina de backup. Con el mismo timestamp guarda los archivos
subidos (todo `UPLOAD_DIR`, por defecto `data/uploads`: los CSV de las entregas y las guías de las
prácticas en `files/`) en
`data/backups/quantify-<timestamp>-files.tar.gz` (`.zip` en Windows), después de respaldar la
base. `UPLOAD_DIR` no debe contener la carpeta de backups ni ser ella: en ese caso el script avisa y
no archiva los archivos subidos. Si falla el archivado de los archivos, el script solo avisa y el
backup de la base queda igual. Los scripts resuelven `UPLOAD_DIR` y `DATABASE_URL` desde la raíz del
repo: si el server no corre desde ahí, definí `UPLOAD_DIR` con una ruta absoluta (y la misma en el
server y en el backup). La base y los archivos se respaldan en dos momentos: si se borra una guía o
un CSV justo en el medio, el backup restaurado puede listar un archivo que no está (su descarga da 404).

Para restaurar, con el server detenido, reemplazá la base por el `.db` y extraé el archivo
comprimido en `UPLOAD_DIR`. Desde la raíz del repo (las rutas por defecto son relativas a ella):

```bash
mkdir -p "${UPLOAD_DIR:-data/uploads}"
tar -xzf data/backups/quantify-<timestamp>-files.tar.gz -C "${UPLOAD_DIR:-data/uploads}"
```

```powershell
$uploads = if ($env:UPLOAD_DIR) { $env:UPLOAD_DIR } else { 'data/uploads' }
New-Item -ItemType Directory -Force -Path $uploads | Out-Null
Expand-Archive data/backups/quantify-<timestamp>-files.zip -DestinationPath $uploads -Force
```

El `.zip` de Windows se restaura con `Expand-Archive` en Windows: `Compress-Archive` de PowerShell
5.1 guarda las rutas con barra invertida y otras herramientas pueden no recrear las subcarpetas. Si
no hay `.zip` de ese timestamp, la carpeta estaba vacía, falló el archivado (ver el aviso del script)
o `UPLOAD_DIR` contiene la carpeta de backups. Para un deploy LAN, programalo diario con
cron (`0 3 * * * bash /ruta/a/quantify/scripts/backup-db.sh`) o una tarea del Task Scheduler
equivalente.

## Ejemplo: detrás de un reverse proxy con TLS

Si terminás TLS en nginx/Caddy y servís por HTTPS:

```bash
export APP_BIND_ADDR="127.0.0.1:8080"   # solo accesible por el proxy
export APP_SECRET_KEY="$(openssl rand -hex 32)"
export APP_SECURE_COOKIES="true"        # la cookie solo viaja por HTTPS
export APP_TRUST_PROXY="true"           # la IP del cliente sale de X-Forwarded-For
./quantify
```

En nginx, subí el límite del cuerpo del pedido para que entren las guías de las prácticas, que
pueden pesar hasta 10 MB:

```nginx
location / {
    client_max_body_size 11m;
    proxy_pass http://127.0.0.1:8080;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
}
```

## Capas de seguridad activas

- **CSRF**: token HMAC-SHA256 derivado de la sesión, validado en todo `POST/PUT/PATCH/DELETE`
  (excepto `login` y `logout`). El frontend lo manda en el header `X-CSRF-Token`.
- **Rate-limiting de login**: 5 intentos fallidos consecutivos por email (o cédula) bloquean ese
  email durante 15 minutos; el contador se resetea con un login exitoso o al expirar el bloqueo.
  Además, 30 intentos fallidos en 15 minutos desde una misma IP bloquean esa IP 15 minutos (los
  logins correctos no cuentan), para frenar el barrido de cédulas. Detrás de un proxy, definí
  `APP_TRUST_PROXY=true` para que la IP salga de la última entrada de `X-Forwarded-For`, la que
  agrega el proxy; sin proxy no lo definas, porque el encabezado lo podría inventar el cliente.
  Supone un solo proxy adelante de la app: con dos (por ejemplo una CDN y nginx), la última entrada
  es la de la CDN y todos los que pasan por el mismo nodo comparten el límite. En ese caso, que
  nginx reemplace `X-Forwarded-For` por la IP real del cliente (`real_ip_header`).
- **Clave inicial de los alumnos importados**: es su cédula y vale 30 días desde la importación.
  Después, el admin le resetea la clave y el alumno completa el primer ingreso con esa clave.
- **Cookies**: `HttpOnly` + `SameSite=Lax` siempre; `Secure` cuando `APP_SECURE_COOKIES=true`.
- **Contraseñas**: hash Argon2.
- **Cuenta inicial**: en una base sin usuarios se crea solo `admin@quantify.local`, con la
  contraseña de `SEED_ADMIN_PASSWORD`. Es obligatoria en el primer arranque: sin ella (o con solo
  espacios, o con menos de 8 caracteres) el server no arranca. Solo con `SEED_DEMO_DATA=true` se usa `admin123` si falta. El resto de las cuentas se crean desde la UI. Si dejás la tabla de
  usuarios vacía, el próximo arranque vuelve a crear el admin.
- **Un solo proceso**: los bloqueos que serializan la edición de una práctica viven en memoria.
  Quantify corre como un único proceso; para correr varias instancias contra la misma base habría
  que mover esa validación dentro de la transacción de escritura (`begin_write`).
- **Datos de prueba**: `SEED_DEMO_DATA=true` agrega en una base nueva `docente@quantify.local`,
  `estudiante@quantify.local` (con `SEED_TEACHER_PASSWORD` y `SEED_STUDENT_PASSWORD`), la inscripción
  del estudiante y entregas de prueba. Viene apagada: no la definas en producción.
