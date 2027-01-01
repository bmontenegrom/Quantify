# Quantify

[![CI](https://github.com/bmontenegrom/Quantify/actions/workflows/ci.yml/badge.svg?branch=development)](https://github.com/bmontenegrom/Quantify/actions/workflows/ci.yml)
[![Licencia: MIT](https://img.shields.io/badge/licencia-MIT-blue.svg)](LICENSE)
![Rust](https://img.shields.io/badge/Rust-000000?logo=rust&logoColor=white)
![Axum](https://img.shields.io/badge/Axum-0.8-8A2BE2)
![SQLite](https://img.shields.io/badge/SQLite-003B57?logo=sqlite&logoColor=white)
![JavaScript](https://img.shields.io/badge/JavaScript-F7DF1E?logo=javascript&logoColor=black)

Web app para cursos de laboratorio de cualquier disciplina experimental (física, química, biología,
ingeniería…). El docente define cada práctica en un editor: qué se mide, con qué instrumentos, qué
fórmulas derivan los resultados y qué análisis se hace (estadístico, ajuste lineal o curva). Los
estudiantes cargan sus medidas **a mano en un formulario**, y el sistema calcula los resultados con
sus incertidumbres según la GUM (tipo A, tipo B por instrumento, combinada y expandida, propagadas
analíticamente) y deja las entregas disponibles para revisión docente.

Nada del motor es específico de una materia: las prácticas, las magnitudes, las unidades y los
instrumentos son datos que configura el docente. Las prácticas de ejemplo que trae la biblioteca son
las del curso de Física 103, y sirven como referencia para armar las propias.

## Funcionalidades

**Prácticas configurables**
- Editor de prácticas: magnitudes medidas, datos de cátedra (con o sin incertidumbre), intermedias
  calculadas por réplica o sobre los promedios, mensurandos, derivadas por punto y agregados.
- Tres tipos de análisis: estadístico (réplicas por magnitud), regresión lineal (fórmulas de eje
  sobre una serie de puntos) y curva (dispersión sin ajuste).
- Prácticas en varias partes, cada una con su análisis, y determinaciones (la misma medida repetida
  por operador, muestra o condición, cada una con su instrumento).
- Borrador y publicación con versiones: las entregas quedan en la versión con que se hicieron.
- Biblioteca de plantillas, "Nueva desde plantilla" y exportar/importar una práctica como archivo.
- Modo guiado para armar una práctica paso a paso, y "Probar" con datos de ejemplo antes de publicar.
- Avisos del editor: unidades no reconocidas, chequeo dimensional de las fórmulas y casos en que la
  incertidumbre puede no ser exacta.
- Catálogo de constantes físicas y químicas, y sinónimos de magnitudes físicas.
- Archivos de la práctica (guías, planillas, imágenes; hasta 10 MB cada uno): los sube y los borra quien
  edita la práctica desde el panel «Guías», y los alumnos de los cursos donde está habilitada los
  descargan desde el formulario de la práctica.
- Adjuntos de la entrega (hasta 10 por entrega, 10 MB cada uno): los integrantes los suben y los
  borran desde el detalle de la entrega mientras la puedan editar (entrega de formulario, pendiente,
  sin resultados publicados, dentro del plazo de edición y con el curso activo); el docente los
  descarga desde la revisión.

**Carga de medidas**
- Formulario por práctica, con filas de réplica, tabla de puntos para la regresión y columnas que se
  calculan en vivo mientras el alumno carga.
- Cronómetro integrado para medir tiempos desde el formulario.
- Unidades estructuradas: el alumno carga en la unidad que elija del desplegable y el motor convierte.
- Catálogo de instrumentos por curso, con escalas, modelo de incertidumbre tipo B (resolución,
  apreciación o fabricante) y calibración; exportable e importable.

**Incertidumbres**
- Tipo A (`s/√n`), tipo B según la escala del instrumento, combinada y expandida con un factor de
  cobertura k configurable por práctica y por parte (1 a 4, `k = 2` por defecto) o con la t de
  Student a un nivel de confianza (68,27, 90, 95, 95,45 o 99 %), donde cada resultado se expande
  con sus propios grados de libertad efectivos (ν_eff truncado al entero inferior, como la GUM) y todos ven `U (t, 95 %)` y `ν` junto a cada U (si ν
  queda indefinido, U se expande con k = 2; cuando la causa es el ajuste, por ejemplo una regresión
  con 2 puntos, un aviso lo dice);
  cada dato de cátedra con U declara el k con el que se dio.
- Propagación analítica con números duales (derivadas exactas, sin diferencias finitas), con las
  correlaciones como fuentes compartidas: una magnitud que entra por varios caminos cuenta una vez.
- Grados de libertad efectivos (Welch–Satterthwaite) de cada resultado con U: tipo A `n − 1`, tipo B
  y datos de cátedra ∞, pendiente y ordenada del ajuste `n − 2`. El docente ve la columna ν y
  `ν_eff` junto a cada U; U no cambia.
- U de los mensurandos, de las intermedias y derivadas por punto (tabla "Por corrida") y de los
  agregados; las intermedias por réplica respetan que las lecturas de una réplica se tomaron juntas.
- Regresión lineal con pendiente, ordenada, sus incertidumbres y R²; interpolación inversa con la U
  de la recta; barras de error en el gráfico; las magnitudes compartidas de los ejes se suman a la U
  de la recta (el panel muestra la U del ajuste y la total).
- Regresión ponderada (opcional, por práctica o por parte; «Ajuste» en el editor): pesos
  `1/u(y)²` con la incertidumbre propia de cada punto en el eje y (ISO/TS 28037 §6); x se toma
  exacta. u de pendiente y ordenada salen solo de los pesos, ν por Welch–Satterthwaite (∞ si todo
  es tipo B, también con 2 puntos) y, con más de 2 puntos, χ² con n − 2 grados de libertad: si
  supera el cuantil 1 − α (α de la práctica) aparece un aviso, U no cambia. Las magnitudes
  compartidas y los datos de cátedra por punto no entran en los pesos ni en χ²: se suman a la U
  total como en el ajuste común; las barras de error del gráfico sí las incluyen. Una magnitud
  medida en los dos ejes entra entera en u(y). Si algún punto no tiene u(y) utilizable (falta, es
  0 o no es finita) se usa el ajuste común con un aviso. La opción solo se borra al
  cambiar a mano el tipo de análisis de ese nivel (la práctica sin partes, o la parte) fuera de
  regresión lineal; cualquier otra edición la conserva y se ignora mientras no haya regresión.
- Expresión del resultado por curso: cifras significativas de U (1, 2 o automático: 2 si empieza
  con 1 o 2) y notación (automática, decimal o científica); el valor se redondea a los decimales
  de U.
- Avisos cuando una U no se puede calcular o cae en un quiebre de la fórmula.

**Curso y revisión**
- Cursos, grupos, subgrupos (con nombre opcional, que ponen sus integrantes o el docente; el docente los asigna en un tablero por grupo, con arrastrar, "Repartir" y excepciones por práctica), estudiantes y prácticas habilitadas por curso.
- Mover un informe a otro grupo o subgrupo desde la entrega: sus integrantes se mueven con él para esa práctica y se invita al subgrupo de destino. Un estudiante que ya entregó una práctica queda en el subgrupo de ese informe aunque el docente le cambie el habitual. Cada estudiante integra un solo informe por práctica en el curso.
- Fechas de entrega por grupo: cada grupo tiene día y horario, y cada práctica habilitada su
  semana en el curso; de ahí salen la clase y la fecha máxima de entrega (una semana después),
  que el docente puede cambiar para un grupo (p. ej. una clase recuperada otro día). Pasado ese
  día (hora de Uruguay) el alumno ya no entrega ni edita; el docente sí.
- Roles admin, docente y estudiante. Una cuenta docente también puede cursar: quien administra un
  curso la inscribe desde «Estudiantes», salvo que sea del personal de ese curso (primero hay que
  quitarla) o que tenga entregas propias ahí. A quien administra el instituto del curso lo inscribe
  un admin u otra persona que administre ese instituto (o se inscribe por su cuenta), y mientras lo
  cursa deja de administrar ese curso. Las cuentas admin no se inscriben.
- Quien enseña y cursa ve en un mismo menú «Donde enseño» y «Donde curso», cada sección con sus
  cursos. Mientras el curso está activo no puede editar ni duplicar las prácticas habilitadas en él
  («La cursás» en el catálogo): las edita otra persona que administre el instituto o un admin.
- Importación de inscriptos desde el ODS de bedelía: vista previa (cuentas nuevas, alumnos que ya
  tienen cuenta, avisos y errores) y confirmación; cada horario es un grupo y reimportar no duplica.
  Una cuenta docente se inscribe como estudiante con las mismas reglas que a mano; si no se puede,
  la fila lleva un aviso.
  Los alumnos nuevos entran con su cédula como usuario y clave, y en el primer ingreso eligen su
  clave y cargan su email. Se puede entrar con email o con cédula.
- Institutos o cátedras: cada curso y cada práctica pertenecen a un instituto. El admin crea los
  institutos y nombra a quién los administra; quien administra un instituto crea sus cursos, suma
  docentes al instituto y administra todos sus cursos. El catálogo de prácticas es por instituto
  (las plantillas de la biblioteca y exportar/importar sirven para compartirlas).
- Personal docente por curso: cada curso tiene sus docentes, elegidos entre los del instituto, y en
  cada uno el admin o quien administra el instituto marca quién lo administra (estructura del curso
  y prácticas) y quién es docente común (revisión, notas y grupos). Como docente, cada persona ve
  solo los cursos donde está asignada, y puede administrar uno y ser docente común en otro.
- Duplicar un curso (el admin o quien administra su instituto), incluso archivado, con otro nombre
  y periodo: copia grupos, prácticas, instrumentos, personal y valores de referencia (salvo los de
  resultados borrados) y el esquema de calificación (categorías e ítems), sin alumnos, entregas
  ni notas.
- Revisión docente de cada entrega; el docente puede habilitar que el alumno vea el cálculo
  automático y compare sus propios resultados, con una tolerancia por mensurando para el valor y
  otra para U.
- Pruebas de compatibilidad en "medido vs teórico": t = Δ/√(u₁² + u₂²) con incertidumbres estándar
  y ν de Welch–Satterthwaite, contra la t de Student a la significación de la práctica (1, 5 o 10 %),
  a dos colas o a una (medido mayor o menor que el teórico, por resultado); solo el docente ve el
  veredicto.
- Valores de referencia por resultado en cada práctica del curso, para el curso, un grupo o un
  subgrupo (vale el más específico), con U y k: la entrega muestra el apartamiento % y la prueba
  de compatibilidad del resultado de la app y del cargado por el alumno. El alumno la ve si el
  docente activa «Mostrar al alumno» y habilita los resultados de su entrega.
- Esquema de calificación por curso: categorías (pregunta, informe, parcial, examen, concepto u
  otro) con ítems que se cargan en su propia escala y aportan una parte del total; en una categoría
  de ítems iguales el total se reparte entre ellos. Totales y porcentajes por categoría y del curso
  en la libreta y en la pestaña Notas del alumno; dejar la nota vacía la borra.
- Escala de notas configurable por curso (UdelaR por defecto, plantilla 0–12), estados del curso
  por umbral de % y mínimo % opcional por categoría: cada alumno tiene nota, estado y mínimos
  faltantes. El docente los ve siempre; el alumno, cuando el curso publica el resultado final.
- Tablas de usuarios, estudiantes, grupos, instrumentos y prácticas con búsqueda (sin distinguir
  mayúsculas ni tildes), orden por columna y paginación de a 25; la lista de entregas se busca por
  alumno, grupo, subgrupo, curso o práctica, junto con los filtros.
- Vistas densas: el editor de práctica y la ficha del curso se arman con secciones plegables con su
  resumen (las que tienen contenido arrancan abiertas, las vacías y «Guías» cerradas; lo que el
  usuario abre o cierra se recuerda mientras dure la sesión y los avisos y errores quedan siempre a
  la vista). Las magnitudes de entrada siguen en el orden del formulario con un chip de color por
  tipo; «Referencias» se abre desde la fila de cada práctica habilitada; las entregas son filas de un
  renglón (el docente las ve dentro de plegables por curso, grupo y subgrupo; el alumno, en una
  lista simple); los
  instrumentos del mismo equipo («Tester EXTECH MN35 (voltaje)», «… (resistencia)») se muestran
  agrupados; los grupos muestran «N integrantes» desplegable; y la libreta del docente es una grilla
  alumnos × ítems con subtotal por categoría y total general.

## Stack

- **Backend**: Rust + Axum 0.8, SQLite vía `sqlx` 0.9, Tokio.
- **Frontend**: HTML/CSS/JS estático (`static/`) servido por el backend con `ServeDir`. La lógica
  pura y los selectores se extraen a `static/lib.js` (ES module) para poder testearlos.
- **PDF**: [pdfmake](https://pdfmake.github.io/docs/) 0.3.16 (MIT) en `static/vendor/pdfmake/` y las
  fuentes DejaVu Sans 2.37 (Regular y Bold; libres, con griego, flechas y símbolos matemáticos) en
  `static/vendor/fonts/`, cada uno con su `LICENSE`. `static/pdf.js` los carga solo al pedir el primer
  PDF. Para actualizar pdfmake, bajar `build/pdfmake.min.js` y `LICENSE` de
  `https://cdn.jsdelivr.net/npm/pdfmake@<versión>/` y cambiar la versión acá; `vfs_fonts.js` (Roboto)
  no hace falta.
- **Auth**: sesiones por cookie `quantify_session` (12 h); hash de contraseña Argon2id (re-hash
  transparente de hashes SHA-256 legacy en el primer login).
- **Motor de cálculo**: `src/uncertainty.rs` (tipo A/B/combinada/expandida y combinación de fuentes)
  y `src/computation.rs` (entrega por formulario: cablea la definición de la práctica, el catálogo
  de instrumentos y las lecturas crudas, evalúa las fórmulas con `evalexpr` y propaga las
  incertidumbres con números duales).
- **Tests**: backend con `cargo test`; frontend con `node --test` sobre `static/lib.js`.

SQLite simplifica el arranque en Windows y el primer deploy local. La persistencia está concentrada
en `src/db.rs`, así que migrar a PostgreSQL más adelante es directo si el uso crece.

## Desarrollo en Windows

Requisitos:

- Rust stable
- PowerShell

Ejecutar:

```powershell
$env:SEED_DEMO_DATA="true"
cargo run
```

Al arrancar, la app **se configura sola**: crea `data/quantify.db`, corre las migraciones y siembra
prácticas, usuarios y el contexto académico de prueba. Cuando veas en el log
`Quantify listening on http://127.0.0.1:8080`, ya está arriba.

Abrir:

```text
http://localhost:8080
```

Usuarios iniciales de desarrollo. En una base sin usuarios se crea siempre el admin; el docente, el
estudiante, su inscripción y las entregas de prueba se crean solo con `SEED_DEMO_DATA=true`. Sin
esa variable, el primer arranque exige `SEED_ADMIN_PASSWORD`:

```text
admin@quantify.local       / admin123
docente@quantify.local     / docente123
estudiante@quantify.local  / estudiante123
```

Variables útiles:

```powershell
$env:APP_BIND_ADDR="127.0.0.1:8080"
$env:DATABASE_URL="sqlite:data/quantify.db"
$env:UPLOAD_DIR="data/uploads"
$env:SEED_DEMO_DATA="true"            # cuentas y entregas de prueba
$env:SEED_ADMIN_PASSWORD="cambiar-esto"
$env:SEED_TEACHER_PASSWORD="cambiar-esto"
$env:SEED_STUDENT_PASSWORD="cambiar-esto"
cargo run
```

Para **empezar de cero** (volver a importar las prácticas de la biblioteca), detené el server y corré:

```powershell
.\scripts\dev-reset.ps1    # en Linux/macOS: ./scripts/dev-reset.sh
```

El script borra la base (`data\quantify.db*`) y los uploads (`data\uploads`), respetando
`DATABASE_URL`/`UPLOAD_DIR` si están definidas; el próximo `cargo run` vuelve a sembrar todo (los datos de prueba, con `SEED_DEMO_DATA=true`).

## Cómo se carga una entrega

La carga es **por formulario**, no por archivo. En la pestaña **Entregas** el estudiante:

1. Elige **Curso → Grupo → Práctica → Subgrupo**.
2. Aparecen los campos de la práctica según su tipo de análisis:

   **Prácticas estadísticas** — un bloque por magnitud. Cada bloque tiene una o más filas de
   réplica (el alumno agrega las que midió) y un selector de instrumento y escala del catálogo;
   una magnitud que se repite por determinación tiene un selector en cada determinación.
   Los campos `is_given` (dato aportado por la cátedra como `valor ± U`) se muestran pre-cargados
   y no requieren instrumento.

   **Prácticas de regresión lineal** — una tabla de puntos: el alumno agrega una fila por
   medición (p. ej. una frecuencia), cargando los valores crudos de ese punto. Las fórmulas de
   eje `x_formula` / `y_formula` (definidas en la práctica) derivan las coordenadas `(x, y)` de
   cada punto; el ajuste lineal `y = m·x + b` se calcula sobre esa serie.

   **Prácticas de curva** — la misma tabla de puntos, pero sin ajuste: el resultado es el gráfico de
   dispersión de una o más curvas (con eje x logarítmico si la práctica lo pide).

3. Al enviar (`POST /api/submissions/form`), el sistema calcula automáticamente:
   - por cada magnitud: media, **incertidumbre tipo A** (`s/√n`, solo si hay réplicas) y **tipo B**
     (según el modelo de la escala elegida: `resolución` → `paso/(2√3)`, `apreciación` →
     `apreciación/√6`, `fabricante` → `(pct·|v| + coef·paso + fijo) / 2`), combinada `u_c` y
     expandida `U = 2·u_c`. Con una escala de `apreciación`, quien mide puede ingresar la suya, por
     magnitud o por determinación; por punto (curvas y regresiones) no;
   - los **mensurandos derivados** evaluando la fórmula de la práctica y propagando las
     incertidumbres con números duales (derivadas exactas), con las correlaciones entre entradas;
   - en regresión: **pendiente**, **intercepto**, sus incertidumbres (la del ajuste y, si un eje usa
     magnitudes compartidas, la total), **R²**, los mensurandos que dependan de `slope` o
     `intercept`, la U de cada intermedia y derivada por punto y de los agregados, y un **gráfico
     SVG** con la nube de puntos, sus barras de error y la recta ajustada.

El docente puede habilitar que el estudiante vea el cálculo automático desde la revisión.
Una vez habilitado, el estudiante puede guardar sus propios resultados (`valor ± U`)
para **compararlos** con el cálculo automático (tabla de diferencias absolutas y relativas).

> Existe además un endpoint heredado de carga por CSV (`POST /api/submissions`, multipart) que
> calcula estadística básica por columna y una regresión entre las dos primeras columnas numéricas.
> La UI actual usa el formulario; el CSV se mantiene por compatibilidad.

## Prácticas de la biblioteca (ejemplos de Física 103)

Las prácticas de ejemplo son las del curso de Física 103: plantillas JSON
en `templates/practices/<id>.json`. Una base nueva (sin prácticas) las importa al arrancar,
publicadas y habilitadas en el curso de ejemplo; después cada práctica se edita desde el admin como
cualquier otra. El docente también puede crear un
borrador desde una plantilla ("Nueva desde plantilla") o exportar e importar una práctica como
archivo.

| id | Nombre | Tipo de análisis |
|----|--------|------------------|
| `p1-estadistica` | Tratamiento estadístico de Datos (péndulo, tres operadores) | estadístico |
| `p2-cc` | Corriente continua (serie, paralelo y curva de potencia) | curva |
| `p3-relajacion` | Relajación Exponencial (medida directa y desfasaje, en dos partes) | regresión lineal |
| `fluidos-1` | Fluidos I | regresión lineal |
| `fluidos-2` | Fluidos II | regresión lineal |
| `viscosidad` | Viscosidad | regresión lineal |
| `filtros` | Filtros | curva |
| `ca-rlc` | Corriente Alterna (RLC) | estadístico |
| `hidrostatica` | Hidrostática y Tensión Superficial | estadístico |

> Una base existente no vuelve a importar la biblioteca. Para empezar de cero en desarrollo, borrá
> `data/quantify.db` antes de arrancar.

### P1 — Tratamiento estadístico (`p1-estadistica`)

Péndulo simple medido por **3 operadores**, cada uno en su pestaña (determinaciones "Operador",
sin promedio). Datos comunes: `L` (longitud del péndulo, dato de cátedra con U) y `t_med`
(tiempo de semiamplitud, sin U). Cada operador mide su serie de períodos `T` con el cronómetro;
ninguno es obligatorio.

Mensurandos: `gamma = 2·ln2/t_med` (común), y por operador `g = 4π²·L/T²` y
`Q = π·t_med/(T·ln2)`. El alumno informa `g` y `Q` de cada operador (`g#1`, `Q#1`, …).

### P2 — Corriente continua (`p2-cc`, una sola entrega)

Una sola práctica real con tres partes temáticas (tabs **Serie**, **Paralelo** y **Curva de
potencia** que alternan secciones del mismo formulario, sin cambiar de entrega):

- **Compartidas** (medidas UNA vez con el óhmetro, valen para las tres partes): `R1`, `R2`, `R3`.
- **Por parte** (la fuente y el amperímetro pueden cambiar entre armados): `Vg_s`/`RA_s` (serie),
  `Vg_p`/`RA_p` (paralelo), `Vg_c`/`RA_c` (curva de potencia).
- **Voltajes experimentales** medidos con multímetro en cada circuito: `VR1_s`…`VR3_s` y
  `VR1_p`…`VR3_p`. El análisis las compara contra las teóricas automáticas en la tabla
  **"Medido vs teórico"** (valor ± U del instrumento vs valor ± U propagada).
- **Curva de potencia** (por punto): `R` (carga variable) e `I`, con la columna **P = I²·R**
  calculada en vivo al tipear y la curva P vs R.

Mensurandos (los `*_t` teóricos y los finales los entrega también el alumno como resultado final):

```
Serie:     I_s     = Vg_s / (R1 + R2 + R3 + RA_s)
           VRi_s_t = Vg_s · Ri / (R1 + R2 + R3 + RA_s)          (i = 1, 2, 3)
Paralelo:  Req     = R1 + RA_p + R2·R3 / (R2 + R3)
           I_p     = Vg_p / Req
           VR1_p_t = Vg_p · R1 / Req
           VR2_p_t = VR3_p_t = Vg_p · (R2·R3/(R2+R3)) / Req
Potencia:  RP_max_t = RA_c + R2·R3 / (R2 + R3)                  (Rth)
           P_max_t  = Vg_c² / (4·Rth)
           P_max_e  = máx(P) de la tabla                        (alias P_max)
           RP_max_e = R en el punto de máx(P)                   (alias R_at_P_max)
```

`P_max_e`, `P_max_t`, `RP_max_e` y `RP_max_t` se entregan y muestran **sin incertidumbre**
(el mensurando tiene `has_uncertainty = 0`). Los alias de extremos (`{S}_max`,
`{T}_at_{S}_max`) los inyecta el camino `curva` del motor con U = 0; como `check_formula` de la
UI admin no los conoce, las fórmulas de `P_max_e`/`RP_max_e` no son editables desde la pestaña
Prácticas.

### P3 — Relajación exponencial

#### Parte 1 — Medida directa de τ (estadístico)

| símbolo | nombre | unidad | nota |
|---------|--------|--------|------|
| `R` | Resistencia | Ω | medida por el alumno |
| `Rint` | Resistencia interna de la fuente | Ω | dato dado por la cátedra |
| `C` | Capacitancia | F | medida por el alumno |
| `T_oc` | Período de la onda cuadrada | s | referencia: debe ser ≈ 10·τ_exp |
| `tmedio` | Tiempo de semidescarga t₁/₂ | s | medido sobre la curva exponencial |

Mensurandos derivados:

```
tau_teorico = (R + Rint) · C
tau_exp     = tmedio / ln(2)
```

`T_oc` no entra en las fórmulas; se carga como verificación de la condición experimental
(el capacitor debe descargarse completamente antes del siguiente semiciclo).

#### Parte 2 — Desfasaje por figura de Lissajous (regresión lineal)

El alumno carga **una fila por frecuencia**, con los valores leídos del osciloscopio:

| símbolo | nombre | unidad |
|---------|--------|--------|
| `f` | Frecuencia | Hz |
| `a` | Amplitud de la elipse (semieje vertical) | div |
| `b` | Intersección de la elipse con el eje vertical | div |

Fórmulas de eje (calculadas por punto antes del ajuste):

```
x = 2·π·f              (ω, rad/s)
y = b / √(a² − b²)    (tg φ)
```

El ajuste `tg φ = ω·RC` es lineal en ω con `b_intercept = 0`; la **pendiente es τ = RC**.

Mensurando derivado: `tau = slope` (s).

### Hidrostática y Tensión Superficial (`hidrostatica`, una sola entrega, dos partes)

#### Parte 1 — Densidad de la goma por Arquímedes (balanza de Mohr)

Se pesa la goma (`m_goma`, balanza digital) y se mide la densidad del fluido (`rho_f`,
densímetro). Con la goma sumergida se reequilibra la balanza colocando pesas en las **9 ranuras
calibradas** (`b1..b9` = 1 cm .. 9 cm; el brazo fijo del que pende la goma es `b_E` = 10 cm). El
balance de torques da:

```
E · b_E = Σ mᵢ · g · bᵢ        ⇒  E = (Σ mᵢ·bᵢ) · g / b_E
E / P = ρ_f / ρ_goma           ⇒  ρ_goma = ρ_f · m_goma · b_E / (Σ mᵢ·bᵢ)
```

El procedimiento se repite **3 veces** con pesas y posiciones distintas: son 3 determinaciones
("Medida 1..3", en bloques), no réplicas. Las masas de las ranuras `m_1..m_9` se cargan en cada
medida; la goma, el fluido y los brazos son comunes. Salida: `E` y `rho` por medida, más
`E_medio` y `rho_medio`, que se calculan solos y propagan la U desde las tres medidas con los
datos comunes una sola vez, como pide la técnica.

Las 9 ranuras se cargan siempre: la que no se usó queda en **masa 0** (el formulario ya la trae en
0) y **sin instrumento**: cada medida elige su propio instrumento, así que una ranura vacía no
aporta ni valor ni incertidumbre aunque otra medida use la balanza en esa misma ranura. El
instrumento se guarda junto con las lecturas: una medida que se entrega vacía no lo conserva, y si
después se edita la entrega para cargarla hay que volver a elegirlo.

#### Parte 2 — Tensión superficial por el método de Wilhelmy

Se hace sobre la **misma balanza de Mohr**, así que las distancias son las de sus ranuras
calibradas, no medidas con regla: el marco de base `l` cuelga del brazo fijo `d` (10 cm, como la
goma en la parte 1) y la pesa `mw` va en una de las 9 ranuras, `dw` = 1..9 cm. El torque de la
película se sustituye por el de la pesa:

```
2·γ·l·d = mw·g·dw        ⇒  γ = mw·g·dw / (2·l·d)
```

`mw` y `dw` se cargan en cada una de las 3 medidas: `gamma` por medida más `gamma_medio`. La técnica indica expresamente que esta
parte **no informa incertidumbre**, así que estos mensurandos se muestran sin ±U.

> Unidades: masas en g y brazos/distancias en cm (como se leen). Las fórmulas de `E` y `γ` llevan
> los factores de conversión a kg/m explícitos para dar N y N/m; en `rho_goma` se cancelan.

---

Las definiciones de magnitudes y mensurandos son **editables** por el docente desde la pestaña
**Prácticas** (símbolos, unidades, fórmulas, tipo de análisis y fórmulas de eje para regresión).

## Modelo académico

El sistema guarda las entregas contra entidades reales: **cursos**, **grupos de laboratorio**,
**estudiantes** asignados a grupos y **prácticas habilitadas** por curso. Cada entrega registra
`course_id`, `group_id`, `practice_id`, `submitted_by_user_id` y `entry_mode` (`form` o CSV).

Para desarrollo se siembra automáticamente:

- Curso: `Física Experimental I` (2026)
- Grupo: `Grupo 1` (4 subgrupos)
- Estudiante: `estudiante@quantify.local`, inscripto en el curso y el grupo
- Prácticas habilitadas: las de la tabla anterior

El docente o admin administra todo esto desde las pestañas **Cursos**, **Grupos**, **Estudiantes** y
**Usuarios**: crear usuarios, asignar estudiantes a grupos, asignar subgrupos por práctica y resetear
contraseñas. El login es el email (único en la base, pensado para sumar notificaciones por correo
más adelante). Cada usuario puede cambiar su propia contraseña desde la pestaña **Cuenta**.

Las tablas de **Usuarios**, **Estudiantes**, **Grupos**, **Instrumentos** y el catálogo de
**Prácticas** tienen buscador (sin distinguir mayúsculas ni tildes: «fisica» encuentra «Física»),
orden al tocar el encabezado de una columna y páginas de 25 filas. En **Entregas** el buscador filtra
por alumno, práctica, curso, grupo o subgrupo y se combina con los filtros de grupo y subgrupo.

## Instrumentos

La pestaña **Instrumentos** (docente/admin) administra el catálogo de instrumentos por curso y sus
**escalas**. Cada escala define el modelo de incertidumbre tipo B que aplica (`resolucion`,
`apreciacion` o `fabricante`) y sus parámetros (paso, apreciación, % de lectura, etc.). El catálogo
se puede **exportar e importar** en JSON.

Sobre el modelo base, una escala puede declarar además su **calibración** (`u_cal_pct`, % del valor
leído, y `u_cal_fixed`, término fijo), que se suma **en cuadratura**:

```
u_B = √( base² + (u_cal_pct/100 · |valor|)² + u_cal_fixed² )
```

Con ambos en 0 (el default) el resultado es el del modelo base de siempre. Lo usan los instrumentos
de Hidrostática: balanza digital (truncamiento `R = 0,1 g` ⊕ 3 % de calibración) y densímetro
(apreciación ⊕ `0,001 g/cm³` fijos).

## Notas

En la pestaña **Cargar notas**, quien administra el curso arma su **Esquema de calificación**
(crear, editar y borrar categorías e ítems); las notas las carga cualquier docente del curso en
las tarjetas de cada estudiante o en su ficha (también con el curso archivado).

El esquema son **categorías** (tipo `pregunta`, `informe`, `parcial`, `examen`, `concepto` u
`otro`, con un nombre libre) que agrupan **ítems**. Cada ítem tiene:

- `max_points`: la escala en que se carga la nota (por ejemplo «sobre 10»).
- un **aporte**: los puntos que suma al total del curso.

```text
puntos = nota / max_points * aporte
```

El aporte depende de la categoría:

- **Ítems iguales**: la categoría tiene un total y cada ítem aporta `total / cantidad de ítems`;
  agregar o quitar un ítem cambia el aporte de los demás. Por ejemplo, 3 preguntas con total 30
  valen 10 cada una; con una cuarta, 7,5.
- **Ítems no iguales**: cada ítem tiene su aporte y el total de la categoría es la suma. Al pasar
  una categoría de iguales a no iguales cada ítem conserva el aporte que tenía.

Un ítem sin nota suma 0 pero cuenta en lo posible. Dejar la nota vacía la borra; borrar un ítem o
una categoría borra sus notas, y antes la app pide confirmar diciendo cuántas se pierden. No se puede bajar la escala de un ítem por debajo de una nota ya
cargada.

La pestaña **Notas** muestra al estudiante, por categoría, los puntos sobre lo posible y el
porcentaje, y el total del curso, y su asistencia por práctica («Asistió», «Faltó» o
«Pendiente»), aunque el curso no haya publicado el resultado final.

### Asistencia

La asistencia se calcula al leer, por alumno inscripto y práctica habilitada no borrador del
curso. Asistió si es integrante aceptado de una entrega de esa práctica (en cualquier estado) o
tiene nota en un ítem de una categoría `pregunta` vinculado a la práctica (varios ítems pueden
vincularse a la misma). Si no, falta cuando la práctica ya cerró para él: pasó la fecha de entrega
más tardía entre sus grupos con fecha; sin ningún grupo con fecha queda «Pendiente».

La pestaña **Asistencia** (personal del curso) muestra la grilla alumnos × prácticas con ✓, ✗ o
«Pendiente», filtros por grupo, «Faltó a la práctica», «Faltó a alguna práctica» y «Contar faltas
solo de prácticas cerradas» (prendido; apagado, las pendientes cuentan como falta). Clic en una
celda la corrige y queda marcada «corregida»; volver al valor calculado borra la corrección.

### Escala de notas y estado del curso

En el esquema de calificación, quien administra el curso edita:

- **Escala**: cortes (nota, desde %, aprueba). La nota del alumno es el corte con mayor «Desde %»
  que alcanza su % total. Debe haber un corte en 0 %, sin etiquetas ni % repetidos, y un corte
  que aprueba no puede quedar por debajo de uno que no aprueba. Un curso sin escala guardada usa
  la UdelaR (Excelente 90, Muy bueno 75, Bueno 60, Aceptable 50 aprueban; Insuficiente 30 y Muy
  insuficiente 0 no). Los botones «Plantilla UdelaR» y «Plantilla 0–12» (aprueba desde 3) solo
  rellenan la tabla; se guarda con «Guardar escala».
- **Estados del curso** (p. ej. Exonera 80, Gana el curso 50, Reprueba 0): en orden, con «Desde %»
  estrictamente decreciente y el último en 0 %. Al alumno le toca el primero que alcanza su %
  total con todos los mínimos cumplidos; si ninguno, el último. Sin estados no se muestra estado.
- **Mínimo %** por categoría (opcional). Falta el mínimo si la categoría tiene ítems y el % del
  alumno queda por debajo.

La libreta y la ficha del alumno muestran siempre la **Nota** (aprobatoria o no) y el **Estado**,
con «Falta mínimo en …». Son independientes: un alumno puede tener Excelente y Reprobar por un
mínimo. El estudiante los ve en **Notas** solo cuando el curso tiene marcado **Publicar resultado
final** en los datos del curso; antes, el servidor no le manda ni la escala, ni los estados, ni los
mínimos. Con el resultado publicado se puede seguir editando todo, pero la libreta y el esquema
avisan «Resultado publicado: los alumnos ven los cambios.» y guardar la escala, los estados o un
mínimo pide confirmar. Duplicar un curso copia escala, estados y mínimos, sin publicar.

### Informes calificados desde la revisión

Un ítem de una categoría `informe` se puede vincular a una práctica habilitada del curso (una
práctica, a lo sumo un ítem). Al revisar una entrega de esa práctica, el docente pone los
**puntos** sobre el máximo del ítem; cuando la revisión queda **aprobada**, la nota se copia a la
libreta de cada integrante aceptado y la celda lleva la marca «del informe». En su entrega
el alumno ve «Nota: 7 / 10» con la nota que tiene en la libreta para ese ítem (la que cuenta). Si la práctica no tiene ítem
vinculado, la revisión no pide puntos y avisa que hay que vincularlo; si la entrega tenía puntos
guardados los muestra con un botón «Quitar puntos». Vincular un ítem cuyo máximo es menor que
los puntos de alguna revisión se rechaza nombrando esas revisiones.

- Cambiar a mano una nota que vino del informe la deja manual: reeditar la revisión no la pisa.
  Vaciar la celda vuelve a traer la nota del informe.
- Solo es manual lo que el docente escribe en la libreta. Una nota del informe que pierde su
  respaldo se borra: al desvincular el ítem, cuando la categoría deja de ser de informe, al borrar
  la práctica, si la revisión deja de estar aprobada o pierde los puntos, si el alumno sale del
  informe o se borra la entrega. Volver a vincular el ítem las trae de nuevo.
- Pasar el ítem a otra práctica reemplaza todas sus notas (también las manuales) por las de la
  nueva (la app pide confirmar).

### Exportar

El personal del curso baja dos CSV desde la ficha del curso (sección **Exportar**): la
**libreta** (una fila por alumno con puntos por ítem, totales, nota, estado y asistencia) y las
**entregas** (una fila por entrega con integrantes, estado y puntos, que solo salen si está
aprobada). Las cédulas solo las ve el admin; para el resto del personal esa columna sale vacía. En **Cargar notas**, junto
al selector de curso, «Descargar libreta (CSV)» baja la del curso elegido. Van con `;`, coma
decimal y UTF-8 con BOM para abrirse con doble clic en Excel o LibreOffice en español; el texto
que empieza con `=`, `+`, `-` o `@` lleva `'` delante para que no se ejecute como fórmula.

También hay PDF, que se arma en el navegador y baja de a uno: «Descargar PDF» en la entrega
abierta (alumno y docente, con lo que esa persona ve), «Descargar libreta (PDF)» junto a los CSV
(una hoja A4 apaisada con Alumno, Grupos, puntos por categoría, Total, Nota, Estado (si el curso tiene estados) y Faltas) y
«Descargar PDF» en cada curso de la pestaña **Notas** del alumno (su hoja, tal como la ve).

## Deploy simple en Ubuntu

Con Docker y Docker Compose:

```bash
cp .env.example .env
docker compose up -d --build
```

La app queda disponible en:

```text
http://IP_DE_LA_MAQUINA:8080
```

Los datos persistentes quedan en `./data`. Ver `deploy/ubuntu.md` para más detalle.

## Endpoints principales (`/api`)

- **Salud**: `GET /health`
- **Auth**: `POST /auth/login`, `POST /auth/logout`, `GET /auth/me`, `POST /auth/profile`,
  `POST /auth/password`
- **Usuarios**: `GET/POST /users`, `POST /users/{id}`, `POST /users/{id}/password`
- **Académico**: `GET /academic/context`; CRUD de cursos, grupos, miembros, prácticas
  habilitadas y subgrupos (`/academic/courses…`, `/academic/groups…`)
- **Notas**: `GET /grades`, `POST /grades/categories`, `PUT/DELETE /grades/categories/{id}`,
  `POST /grades/components`, `PUT/DELETE /grades/components/{id}`, `POST /grades/scores`
  (`raw_points: null` borra la nota), `PUT /grades/courses/{id}/items` (crea varios ítems y cambia
  aportes en una sola operación), `PUT /grades/courses/{id}/scale` y
  `PUT /grades/courses/{id}/outcomes` (reemplazan la lista completa)
- **Exportar** (personal del curso): `GET /academic/courses/{id}/export/libreta.csv`,
  `GET /academic/courses/{id}/export/entregas.csv`
- **Prácticas**: `GET /practices`, `GET /practices/{id}/definition`, y edición de
  `analysis-kind`, `regression-formulas`, `quantities` y `results`
- **Instrumentos**: `GET/POST /instruments`, `POST/DELETE /instruments/{id}`, escalas
  `/instruments/{id}/scales[/{scale_id}]`, `GET /instruments/export`, `POST /instruments/import`
- **Entregas**: `GET /submissions`, `POST /submissions` (CSV heredado),
  `POST /submissions/form` (formulario), `GET /submissions/{id}`,
  `POST /submissions/{id}/review`, `POST /submissions/{id}/student-results`

## Contribuir y licencia

Las contribuciones son bienvenidas: el flujo de trabajo, las convenciones y cómo agregar una
práctica a la biblioteca están en [`.github/CONTRIBUTING.md`](.github/CONTRIBUTING.md). Quantify se
distribuye bajo la licencia [MIT](LICENSE).
