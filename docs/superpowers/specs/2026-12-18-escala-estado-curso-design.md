# Escala de notas y estado del curso (PR 27 del plan 08)

## Para qué

El esquema de calificación (PR 25) y los informes calificados (PR 26) ya dan puntos y % por
categoría y sobre el total de cada alumno. Falta traducir ese % a la nota que usa la cátedra
(escala simbólica o numérica) y al estado del curso (Exonera, Gana el curso, Reprueba), con
mínimos por categoría.

## Objetivos

- **Escala por curso:** lista de cortes `(etiqueta, % mínimo, aprueba)` aplicada al % total del
  alumno. La nota es el corte con mayor `% mínimo` que el % alcanza.
- **Estados por curso:** lista de `(etiqueta, % mínimo)` en orden. Al alumno le toca el primer
  estado cuyo `% mínimo` alcanza su % total **y** con todos los mínimos por categoría cumplidos;
  si ninguno, el último.
- **Mínimo por categoría:** `min_pct` opcional en cada categoría del esquema.
- **Qué mínimo falta:** las categorías con `min_pct` cuyo % del alumno queda por debajo.
- **Docente:** libreta y ficha del alumno muestran siempre nota de la escala, estado y mínimos
  faltantes, aunque falten notas (es una referencia mientras carga).
- **Alumno:** sigue viendo puntos y % como hoy. Nota de la escala, estado y mínimos faltantes
  llegan **solo si el curso tiene el resultado publicado**. Antes, el servidor no los manda.
- **Publicar:** interruptor «Publicar resultado final» en los datos del curso
  (`courses.results_published`), solo quien administra el curso; se puede despublicar.

## No objetivos

- Mínimos distintos por estado (solo si aparece el caso).
- Mínimo de asistencia en el estado (PR 28).
- Proyecciones o % sobre lo ya cargado: el % es el de hoy (ítem sin nota cuenta 0).
- Redondeo especial de la nota (se compara el % tal cual).

## Antiobjetivos

- Que un alumno vea un juicio provisorio (nota de escala o estado) antes de publicar, por la API
  o por la pantalla.
- Que guardar una escala o una lista de estados deje el curso con un conjunto inválido.

## Decisiones del usuario

- El alumno no ve el juicio hasta que el curso se publica; el docente lo ve siempre.
- «Terminado» = interruptor propio «Publicar resultado final», no archivar.
- Escala configurable por curso; por defecto, la plantilla UdelaR:

  | Nota | Desde | Aprueba |
  |---|---|---|
  | Excelente | 90 % | sí |
  | Muy bueno | 75 % | sí |
  | Bueno | 60 % | sí |
  | Aceptable | 50 % | sí |
  | Insuficiente | 30 % | no |
  | Muy insuficiente | 0 % | no |

  Plantilla alternativa: numérica 0–12 (aprueba desde 3).
- Enfoque B (abajo).
- Con el resultado publicado se puede seguir modificando todo (notas, escala, estados, mínimos),
  para corregir errores, **pero la pantalla avisa** que el alumno ve el cambio.

## Enfoques

- **A. Tablas, CRUD fila por fila** (como categorías e ítems): 6 rutas, un formulario por fila,
  validar el conjunto es incómodo.
- **B. Tablas, lista completa (elegido):** `grade_scale` y `course_outcomes`; un `PUT` por lista
  reemplaza todas las filas en una transacción y valida el conjunto. La pantalla edita la lista
  entera; «Usar plantilla» solo rellena el formulario.
- **C. JSON en `courses`:** menos código, pero sale del patrón de tablas y el SQL no chequea nada.

## Diseño

### Datos

- `grade_scale(id, course_id → courses ON DELETE CASCADE, label, min_pct, passing)`; el orden sale de `min_pct` descendente.
- `course_outcomes(id, course_id → courses ON DELETE CASCADE, label, min_pct, position)`.
- `grade_categories.min_pct REAL NULL` (0–100).
- `courses.results_published INTEGER NOT NULL DEFAULT 0`.
- La escala UdelaR por defecto vive en memoria (`default_scale()`): no se insertan filas ni al
  migrar ni al crear un curso (el arranque no modifica datos). Un curso sin filas en
  `grade_scale` usa la UdelaR; al guardar una escala, sus filas la reemplazan. Estados: sin filas
  por defecto; sin estados, no se muestra estado.
- Duplicar curso copia escala, estados y `min_pct`; `results_published` vuelve a 0.

### Validación (al guardar la lista completa)

- Escala: al menos un corte; etiquetas no vacías y únicas; `min_pct` en [0, 100] y sin repetir;
  debe haber un corte en 0 % (todo % tiene nota). Lista vacía no se permite.
- Estados: lista vacía permitida (sin estados). Si hay: etiquetas no vacías y únicas; `min_pct`
  en [0, 100] y **estrictamente decreciente** en el orden dado; el último en 0 %.
- `min_pct` de categoría: vacío o en [0, 100].
- Errores en español, claros.

### Cálculo

En `StudentGradeSummary` (cálculo puro, testeado):
- `scale_label: Option<String>`, `passing: Option<bool>` — corte con mayor `min_pct` ≤ `total_pct`;
  sin `total_pct` (nada evaluable), `None`.
- `outcome: Option<String>` — primer estado con `total_pct ≥ min_pct` y sin mínimos faltantes;
  si ninguno, el último; sin estados o sin `total_pct`, `None`.
- `missing_minimums: Vec<{category_id, name, min_pct, pct}>`. Una categoría sin ítems
  (`pct` = `None`) **no** cuenta como mínimo faltante (decisión del constructor: no se exige lo que
  nunca se evaluó); con ítems sin nota sí cuenta, porque esas notas valen 0.
- `GradeCategoryTotal.min_pct`.

### API

- `PUT /grades/courses/{course_id}/scale` y `PUT /grades/courses/{course_id}/outcomes`: cuerpo
  `{ items: [...] }`, solo quien administra el curso (mismo permiso que el esquema).
- La libreta (`CourseGradebook`) incluye `scale` y `outcomes` del curso.
- `UpdateCourse.results_published: Option<bool>` (solo quien administra el curso).
- Para el alumno, si `results_published` es falso, no se manda nada que permita deducir el juicio:
  `scale_label`, `passing`, `outcome` en `null`, `missing_minimums` vacío, y tampoco `scale`,
  `outcomes` ni el `min_pct` de las categorías (lista vacía / `null`). Tests de ruta lo cubren.
  Con resultado publicado, los recibe todos. El docente siempre recibe todo.
- La libreta incluye `results_published` para que la pantalla avise.

### Pantalla

- **Esquema de calificación:** campo «Mínimo %» en cada categoría; sección «Escala» y sección
  «Estados del curso», cada una como tabla editable (agregar, quitar) con «Guardar». La escala no
  tiene subir/bajar: se ordena por `min_pct`; trae los botones «Plantilla UdelaR» y
  «Plantilla 0–12». Los estados sí tienen subir/bajar: se guardan en el orden de la tabla.
- **Libreta y ficha:** columnas/filas Nota (aprobatoria o no), Estado y «Falta mínimo en …». Sin
  estados configurados no se muestra Estado (ni la columna); los mínimos faltantes van junto a la
  Nota. Los % junto al juicio (subtotales, total, mínimos) se truncan a dos decimales para no
  mostrar como alcanzado un mínimo o un corte que no se alcanzó.
- **Datos del curso:** interruptor «Publicar resultado final».
- **Con resultado publicado:** aviso fijo en la libreta y en el esquema («Resultado publicado: los
  alumnos ven los cambios»). Guardar escala, estados o un mínimo de categoría pide confirmación;
  guardar una celda de la libreta no (el aviso fijo alcanza, una confirmación por celda estorba).
- **Vista Notas del alumno:** con resultado publicado, Nota, Estado y mínimos faltantes.

## Queda para quien construye

- Nombres exactos de rutas y structs, dentro del estilo existente.
- Disposición visual dentro de las vistas existentes.
- Si la plantilla 0–12 usa cortes lineales (p. ej. 12 desde 95 %, …, 0 desde 0 %) — decisión
  del constructor, editable después.
