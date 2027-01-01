# 08 — Generalización: roles, subgrupos, calificación, incertidumbres y front

Escrito el 2026-12-01, con `development` en `231d933` (después de #189).

## Índice

1. [Contexto](#contexto)
2. [Relevamiento](#relevamiento-2026-12-01-development-en-231d933)
3. [Decisiones](#decisiones)
4. [PRs](#prs)
5. [Verificación](#verificación-cada-pr)

## Contexto

Quantify nació para el laboratorio de Física 103 y arrastra decisiones de ese caso: "mesas" numeradas
que elige el alumno, `admin` y `docente` con los mismos permisos (`require_teacher` acepta los dos,
`src/routes/mod.rs:399`; un docente puede crear admins y ve todos los cursos), `k = 2` fijo
(`EXPANSION_K`, `src/uncertainty.rs:3`), resultados mostrados con 5 cifras significativas fijas
(`format`, `static/lib.js:86`) y listas sin búsqueda ni paginación. Este plan lo vuelve genérico y
suma lo que falta para un curso real: tres niveles de usuario, subgrupos con nombre asignables por el
docente, adjuntos, t de Student y pruebas de compatibilidad, valor de referencia, expresión del
resultado configurable, calificación por curso con escala y asistencia, importar inscriptos de
bedelía, exportar en PDF, y un front más legible.

Cada ítem es una PR squash a `development`, título Conventional Commits,
cuerpo con la plantilla, README "Funcionalidades" actualizado en cada `feat`.

## Relevamiento (2026-12-01, `development` en `231d933`)

- **Roles:** `users.role CHECK IN ('estudiante','docente','admin')`; sin roles por curso;
  `course_members` solo tiene estudiantes. ~100 chequeos `require_teacher` / `matches!(role, "docente"|"admin")`.
- **Mesas:** solo un número 1..`lab_groups.table_count`. Por práctica en `practice_table_assignments`,
  por defecto en `user_default_tables`; siempre las elige el alumno
  (`POST /academic/groups/{id}/practice-table` escribe el `user.id` de quien llama). El docente no puede
  asignar. `practice_subgroups` / `practice_subgroup_members` están a medio hacer (nada escribe miembros).
  Un informe por mesa y práctica (índice único `submissions(practice_id, group_id, table_number)`).
- **Esquema:** `db::migrate` idempotente (`CREATE IF NOT EXISTS`, `add_column_if_missing`); sin versiones.
  Para el CHECK de roles hay que reconstruir `users`; los renombres van con `ALTER TABLE … RENAME COLUMN`.
  No hay producción: no se endurecen las migraciones.
- **Motor:** tipo A `s/√n`, tipo B por escala, combinada, `U = 2·u_c` en todos lados; sin ν ni t. La
  regresión muestra `u` y no `U` (`static/analysis-plots.js:33`). Autocomparación: veredicto solo por
  `tolerance` % del valor (`lib.js:481`), ΔU se muestra sin veredicto. Medido vs teórico sin veredicto.
- **Formato:** Rust devuelve f64 crudos; JS `format()` 5 cifras; `exactNumber` (`lib.js:71`) ya alinea
  decimales con U pero solo se usa en datos de cátedra.
- **Archivos:** axum con `multipart`; `UPLOAD_DIR` (`data/uploads`); límite por defecto 2 MB.
- **Front:** sin paginación ni búsqueda; tablas con `innerHTML`; paleta de un acento (teal) con 39
  tokens y ~10 colores escritos a mano.
- **Devolución:** `submissions.teacher_comment` ya existe y el alumno lo ve (`teacherCommentMarkup`
  en `static/submissions.js`) cuando la entrega deja de estar pendiente. No se replanifica.
- **ODS de bedelía:** una hoja, encabezado `Materia: 308 FÍSICA 103`, columnas
  `Horario | Dias dictado | Documento | Nombre` (apellidos primero, mayúsculas); horarios G1, G2, G3 y GX
  (`---`). Sin email.

## Decisiones

| Tema | Decisión |
|---|---|
| Roles | Globales **admin**, **docente** y **estudiante**. El personal de cada curso va en `course_staff(course_id, user_id, manager)`: quien tiene `manager` administra ese curso (estructura, instrumentos, inscripciones, componentes de nota, y puede editar las prácticas, que son globales) y los demás son docentes comunes (revisar, notas, grupos). Una persona puede administrar un curso y ser docente común en otro. **El rol en un curso lo decide el servidor**: una cuenta `docente` inscripta en `course_members` es alumna de ese curso (ver «Una cuenta docente en un curso y alumna en otro»). Solo el admin crea cursos, edita cuentas, habilita una cuenta como `docente`, resetea claves y decide quién administra. |
| Subgrupos | Reemplazan a las mesas. **Fijo dentro del grupo** con **excepción por práctica**. Número + **nombre opcional** que ponen los alumnos (o el docente). Los asigna el docente; el alumno puede elegir solo si no tiene uno. |
| Incertidumbre expandida | Modo por práctica: **k fijo** (1, 2, 3) o **t de Student** con `ν_eff` (Welch–Satterthwaite) y nivel de confianza (68,27 / 90 / 95 / 95,45 / 99 %). Default: k = 2 (golden sin cambios). |
| Compatibilidad | Prueba t de **una o dos colas** con nivel de significación, en medido vs teórico y contra el valor de referencia. Autocomparación: veredicto también para la U. |
| Valor de referencia | Lo carga el docente **por subgrupo** (default por curso), oculto al alumno hasta que se habilite; muestra apartamiento % y prueba. |
| Formato del resultado | **Por curso**: cifras significativas de U (1, 2, o "2 si empieza con 1 o 2"), notación (automática / decimal / científica); el valor con los mismos decimales que U. Lógica en JS, también para el PDF, con fixture. |
| Importación | **ODS de bedelía** (no CSV). Usuario = cédula normalizada; **clave inicial = cédula**, cambio obligatorio y email en el primer ingreso; login por email o cédula. Cada Horario es un grupo (GX también); vista previa antes de confirmar. |
| PDF | **Generado en el navegador** con pdfmake 0.3.16 vendorizado (`static/vendor/pdfmake/`), de a uno. Typst en el servidor, descartado. |
| Calificación | **Por curso.** Categorías (preguntas, informes, parciales, exámenes, concepto, otras) con puntaje total, cantidad de ítems y valor igual o individual por ítem; generación por práctica habilitada (N preguntas por práctica, un informe por práctica). Siempre se muestran puntos y % por categoría y sobre el total. **Escala** simbólica (UdelaR: Excelente, Muy bueno, Bueno, Aceptable / Insuficiente, Muy insuficiente) o numérica, con cortes en %. **Estados** (p. ej. Exonera, Gana el curso, Reprueba) con umbrales y **mínimos por categoría**. **Informe:** se califica al revisarlo, la nota se copia a los integrantes aceptados y se puede ajustar por alumno. |
| Archivos | En disco bajo `UPLOAD_DIR/files/{uuid}`, metadatos en una tabla. Extensiones: pdf, png, jpg, jpeg, gif, doc, docx, odt, xls, xlsx, ods, csv, txt. 10 MB por archivo. Descarga como `attachment` con `nosniff`. |

## PRs

Orden pensado por dependencias; se puede reordenar dentro de cada fase.

### Fase 0 — Plan y arreglos chicos

1. **`docs(plan): plan 08`**: este archivo e índice en `docs/plan/README.md`.
2. **`fix: U de la regresión y grupo por defecto`**: la pendiente y la ordenada se muestran hoy
   `± u` sin decirlo, mientras todo lo demás va `± U` (k = 2). La GUM admite informar `u_c` o `U`,
   pero exige decir cuál y con qué k: se muestran con `U = k·u` como el resto.
   **Regla general (desde este PR):** toda incertidumbre que se muestra dice cuál es. Los
   encabezados y etiquetas indican `U (k = 2)`, y la tabla de magnitudes separa `u_A`, `u_B` y `u_c`
   de `U`. Con k configurable (PR 10) se usa el k de la práctica; en modo t (PR 12) dice
   `U (t, 95 %, ν = …)`, y la regresión usa `t(n−2, p)`, porque con pocos puntos `k = 2` subestima
   (6 puntos al 95 %: t = 2,78). Lo mismo vale en el PDF (PR 23). `set_user_default_group` (`src/users.rs:224`) valida la membresía.

### Fase 1 — Roles

3. **`feat(usuarios): personal por curso con administración por curso`** (#195).
   - `course_staff(course_id, user_id, manager)`. Al crearla, cada docente que ya existe queda como
     administrador de todos los cursos actuales, para que no pierda lo que hace hoy. El rol global
     no cambia (`admin`, `docente`, `estudiante`), así que no se reconstruye `users`.
   - `require_teacher` se reemplaza por `require_admin`, `require_staff`, `require_manager`
     (administra algún curso: prácticas, alta de estudiantes) y `require_course_staff` /
     `require_course_manager` (por curso). Los listados se filtran por los cursos del docente.
   - Del review de #194: `is_last_admin` y `update_user` en la misma transacción.
   - Front: "Nuevo curso" (admin), panel "Personal docente" (agregar, quitar y marcar quién
     administra) y controles ocultos por rol y por curso (`manager-only` con `data-course-scope`,
     `admin-only`).
4. ~~**`feat(usuarios): pantallas por rol`**~~: se hizo dentro de la PR 3 (#195).

### Fase 2 — Subgrupos

5. **`refactor(grupos)!: de mesas a subgrupos`** (#196): sin cambiar comportamiento.
   - `table_count` → `subgroup_count`, `table_number` → `subgroup_number`
     (`submissions`, `practice_table_assignments` → `practice_subgroup_assignments`);
     `user_default_tables` pasa a `group_members.subgroup_number`. Se borran `practice_subgroups` y
     `practice_subgroup_members` (y `src/courses/subgroup.rs` se reescribe sobre lo nuevo).
   - API, JS, textos, E2E y golden con "subgrupo".
   - Del review de #194: sacar a un alumno de un grupo (`remove_group_member`,
     `src/courses/group.rs`) también borra ese grupo como su grupo por defecto (y su subgrupo), y
     elegir "— sin grupo —" en "Mi cuenta" lo borra (hoy `/auth/profile` ignora el valor vacío y
     el grupo anterior queda). Lo mismo con "— sin mesa —": hoy queda la fila vieja de
     `user_default_tables` y el formulario sigue exigiendo esa mesa.
   - **Cambios de comportamiento que sí trajo (#196):** el subgrupo pertenece a cada grupo del
     alumno, no al grupo por defecto: cambiar o vaciar el grupo por defecto no borra subgrupos, y
     `/auth/me` devuelve `subgroups` (grupo → subgrupo) para precargarlo en "Mi cuenta" y en el
     formulario. En `/auth/profile`, `default_group_id: ""` borra el grupo por defecto, y mandar un
     grupo sin `default_subgroup_number` deja ese subgrupo vacío. El formulario de entrega pide
     elegir subgrupo si el alumno no tiene uno (antes preseleccionaba el 1). Bajar la cantidad de
     subgrupos de un grupo se rechaza mientras haya informes en los que quedarían afuera; los
     alumnos y las asignaciones en esos subgrupos quedan sin subgrupo. Mover un informe valida que
     el grupo destino sea del curso de la entrega y que el subgrupo exista en él.
6. **`feat(grupos): nombre opcional del subgrupo`** (#198): `subgroup_names(group_id, number, name)`; lo
   editan los integrantes y el docente; se muestra como "2 · Los Ohmios" en entregas, invitaciones y
   filtros.
7. **`feat(grupos): asignación de estudiantes a grupos y subgrupos`**. Dividida en 7a (tablero de asignación, #199) y 7b (mover informes, el último punto de abajo).
   - En la página del grupo: columnas por subgrupo + "Sin asignar"; mover con clic (elegir alumnos,
     elegir destino) y arrastrar (HTML5 DnD nativo); "Repartir" automático (parejo, alfabético);
     agregar al grupo estudiantes del curso desde ahí (selección múltiple).
   - Excepción por práctica en la misma vista (selector de práctica).
   - Endpoint en lote `PUT /academic/groups/{id}/subgroups` (mapa usuario → subgrupo), solo personal
     del curso. El mensaje "pedile al docente" pasa a ser cierto.
   - Del review de #196: mover un informe a otro grupo o subgrupo (`update_report_meta`) solo
     cambia `group_id` y `subgroup_number`. Hay que invitar al subgrupo de destino, decidir qué pasa
     con las invitaciones pendientes del subgrupo de origen y actualizar `submissions.group_name`
     (copia del nombre que muestran listas e invitaciones). Mover informes desde la interfaz también
     va acá: hoy bajar la cantidad de subgrupos se rechaza si hay informes en los que quedarían
     afuera, y ninguna pantalla permite moverlos.
     **7b (hecho):** el informe se mueve desde la entrega. Los integrantes aceptados se mueven con
     él (excepción para esa práctica), las invitaciones pendientes se rehacen en el subgrupo de
     destino y se actualiza `group_name`; a otro grupo solo si todos los aceptados son de ese grupo.
     En el tablero, las prácticas ya entregadas quedan en el subgrupo del informe: cambiar el
     habitual les fija una excepción y cambiar la excepción de una práctica entregada se rechaza
     ("mové el informe desde la entrega").
   - Desde #198 el alumno elige su subgrupo en un grupo una sola vez (`set_user_default_subgroup`
     rechaza cambiarlo o borrarlo: "pedile al docente"). Hasta esta PR, el docente solo puede
     corregirlo sacando al alumno del grupo y volviéndolo a agregar; acá pasa a cambiarlo directo.

### Fase 3 — Importar inscriptos

8. **`feat(usuarios): importar inscriptos desde el ODS de bedelía`**.
   - `calamine` lee el `.ods`; se busca la fila de encabezado por nombres de columna.
   - Vista previa: grupos a crear, alumnos nuevos / ya existentes (por cédula), filas con error;
     confirmar crea usuarios, inscribe al curso y al grupo en una transacción. Reimportar no duplica.
   - `users.must_change_password`; login acepta email o usuario (cédula); primer ingreso pide clave
     nueva y email. Nombre: se guarda tal cual (mayúsculas) y se muestra en formato título.
   - **Alumnos que ya tienen cuenta:** se buscan por cédula y, si no la tienen cargada, por email.
     Si la cuenta existe (por ejemplo, porque cursó otra materia o ya estaba en otro curso), no se
     crea otra ni se le cambia la clave, el nombre ni el email: solo se la inscribe al curso y al
     grupo que faltan. Una cuenta encontrada por email sin cédula se completa con la cédula del
     ODS. Casos que van a la vista previa como aviso, sin tocar nada:
     - la cédula ya es de un usuario que no es estudiante;
     - el email coincide con una cuenta, pero la cédula es otra;
     - la misma cédula aparece dos veces en el archivo con otro nombre u horario (si las filas
       coinciden, se importa la primera y las demás quedan como aviso de fila repetida);
     - el alumno ya está en otro grupo de ese curso. Se informa y el docente decide si lo mueve.
   - Tests con un ODS sintético que cubra alumnos nuevos, existentes en otro curso, ya inscriptos
     (reimportar) y los conflictos de arriba.
   - **Hecho:** `users.document` (cédula normalizada, única) y `users.must_change_password`. El
     email es opcional (NULL hasta el primer ingreso; la migración vieja que copiaba el usuario al
     email quedó solo para las tres cuentas sembradas). Login por email, usuario o cédula (con o
     sin puntos y guion). Los nombres se guardan en formato título. La vista previa corre la misma
     importación en una transacción que se descarta; confirmar reenvía el archivo. No se busca por
     email (el ODS no lo trae), y los inscriptos que no están en el archivo solo se informan. El
     fixture `tests/fixtures/inscriptos.ods` sale de `tests/fixtures/inscriptos_ods.py`.
     Las cuentas importadas no guardan hash: hasta el primer ingreso la clave se valida contra
     `document` (1000 alumnos se importan en ~0,2 s; con argon2 eran ~18 s con la base trabada).
     Mientras no completen el primer ingreso, la sesión solo puede usar `/auth/me`,
     `/auth/first-login` y `/auth/logout`. El límite de intentos de login cuenta por la cédula
     normalizada. Para no duplicar cuentas viejas sin cédula, el admin puede cargarla en la ficha
     del alumno y la importación avisa (no crea) cuando una cuenta sin cédula tiene un nombre
     compatible (todas sus palabras están en el del ODS).
     El `username` de una cuenta importada es su id interno (no la cédula), para que la cédula no
     aparezca en las listas de miembros que ven otros alumnos. El admin puede editar un alumno sin
     email (queda NULL) solo mientras no completó el primer ingreso.
     **Grupo General (decidido en el review de #202, para toda la app):** un alumno inscripto está
     en General solo si no tiene otro grupo en el curso. Sumarlo a un grupo (a mano o importando)
     lo saca de General; quitarlo del último lo devuelve; reinscribirlo no lo vuelve a meter. Una
     migración idempotente limpia las membresías redundantes que ya existían. Un estudiante recibe
     en el contexto solo los grupos donde es integrante (el formulario de entrega elegía el primer
     grupo del curso aunque no fuera suyo).
     **Barrido de cédulas (decidido en el review de #202):** además del límite por usuario, 30
     intentos fallidos desde una IP la bloquean 15 minutos (`APP_TRUST_PROXY` para tomarla de
     `X-Forwarded-For`), y la clave inicial vence a los 30 días de importada
     (`users.initial_password_until`); después el admin resetea la clave. El nombre "General" queda
     reservado (no se crea otro ni se renombra).
     Antes de leer el ODS se descomprime `content.xml` hasta 20 MB y se rechaza si pasa (el límite
     de 2 MB del cuerpo es sobre el archivo comprimido). Las filas sin cédula ni nombre, como un
     total al pie, se saltean.

### Fase 4 — Expresión del resultado

9. **`feat(resultados): expresión del resultado por curso`**.
   - `courses.u_sig_figs` (`1`, `2`, `auto`) y `courses.notation`; editable en el curso.
   - JS: `measureText` usa la regla (extiende `exactNumber`), también en el PDF.
     Fixture `tests/fixtures/formato.json` probado por `node --test`.
   - Aplica a resultados, agregados, regresión y tabla de magnitudes (mean/u/U).
   **Hecho:** `courses.u_sig_figs` (`auto` | `1` | `2`) y `courses.notation` (`auto` | `decimal` |
   `cientifica`), ambos `auto` por defecto; se editan en "Datos del curso", archivar no los pisa y
   duplicar los copia. En `lib.js`, `measureParts`/`measureText` aplican la regla vigente, que fija
   `setResultFormat` con el curso de la entrega (o el elegido en el formulario; `auto`/`auto` en
   las vistas previas del editor). Aplica a resultados, agregados, regresión, comparaciones y, en
   la tabla de magnitudes, a la media y U; s, u_A, u_B y u_c siguen con 5 cifras. Lo que carga el
   estudiante se muestra tal cual (`plainMeasureText`) y la app no usa separador de miles. Fixture
   `tests/fixtures/formato.json` probado por `node --test`. `format_measure` en Rust no hizo falta:
   el PDF (PR 23) se arma en el navegador con el mismo formato.

### Fase 5 — Incertidumbres y comparación

10. **`feat(incertidumbres): k configurable por práctica`**: `PracticeConfig.expansion`
    (`{mode: "k", k}`), `EXPANSION_K` pasa a parámetro del motor; editor y versionado. El U dado de
    cátedra sigue con k = 2 salvo que se indique. `EXPANSION_K` y `U_LABEL` de `static/lib.js`
    (#194) dejan de ser constantes: el k y su etiqueta vienen en el análisis que manda el servidor,
    así el front no puede quedar desfasado del motor.
    **Hecho:** `expansion = {mode: "k", k}` (`mode` por defecto `"k"`) en el `config_json` de la práctica y de cada parte
    (1 ≤ k ≤ 4; fuera de rango, no finito u otro `mode`: 400); una parte sin `expansion` hereda la
    de la práctica y una práctica sin `expansion` usa k = 2, así que las existentes no se migran.
    El motor recibe k como parámetro y lo aplica a medidas, derivados, agregados, regresión y
    resultados por corrida; cambiar k es un cambio de definición y versiona como el resto. Cada
    magnitud dada tiene su `given_k` (default 2) para pasar su U a u; la especificación del
    fabricante sigue dividiendo por 2. El análisis trae `k` (y cada `parts[].analysis.k`); en el
    front `uLabel(k)` arma `U (k = 1,96)` con coma decimal y cae a 2 si el análisis no lo trae
    (guardados antes del cambio); el formulario del alumno usa `given_k` para la U dada y el k de
    la parte para el resultado final. Smoke `tests/e2e/smoke-k-configurable.mjs`.
11. **`feat(incertidumbres): grados de libertad efectivos`**: ν por fuente (tipo A `n−1`, tipo B y
    datos de cátedra ∞, regresión `n−2`), Welch–Satterthwaite sobre las contribuciones de
    `propagated_u`; se muestra ν_eff, sin cambiar U. Tests de mutantes del motor como en M5/M6.
    **Hecho:** el análisis trae `nu` en magnitudes (`result.nu`), derivados (también por
    determinación), agregados, intermedias y resultados por corrida (un `nu` por punto), y
    `nu_slope`, `nu_intercept` y sus `_total` en la regresión. Las fuentes compartidas llevan el ν de
    su fuente. En el JSON un número es ν finito, `null` es ∞ y la clave ausente (o `"NaN"` en los
    arrays por punto) es ν indefinido; los análisis guardados antes no traen `nu` y no muestran
    nada. Con 2 puntos la u del ajuste no se puede estimar, así que la pendiente, la ordenada, sus
    totales y los resultados que dependen de ellas quedan con ν indefinido. U sigue siendo `k·u_c`.
    Solo el docente ve la columna ν en la tabla de magnitudes y `ν_eff = …` junto a cada U mayor
    que 0 (entero hacia abajo, ∞ si es `null` o mayor que 10⁶, 10⁵ desde el PR 12; `nuText` en `static/lib.js`).
    Tests unitarios de Welch–Satterthwaite y de ν por fuente; en los golden no cambia ningún
    número: solo se agregaron las claves de ν. Smoke `tests/e2e/smoke-grados-de-libertad.mjs`. Los
    mutantes quedan para la medición periódica (PR 29).
12. **`feat(incertidumbres): t de Student`**: modo `{mode: "t", confidence}`; `U = t(ν_eff, p)·u_c`
    con `statrs` (cuantil t). Golden nuevos para P1 en modo t.
    **Hecho:** `expansion` acepta `{mode: "t", confidence}` con 68,27, 90, 95, 95,45 o 99 % (otro
    valor: 400), por práctica y por parte, con la misma herencia que k. Cada U (magnitudes,
    derivados, determinaciones, intermedias, por corrida, agregados y regresión, ajuste y total) es
    `t(ν_eff, p)·u_c` con `statrs` 0.19.1 y ν_eff truncado al entero inferior, como la GUM (el ν
    serializado sigue fraccionario); con ν > 10⁵ se usa el cuantil normal y con ν indefinido
    U = 2·u_c. Un solo aviso por análisis, «Sin grados de libertad para t (A, B, pendiente total):
    U con k = 2.», lista los resultados cuyo ν queda indefinido por el ajuste (por ejemplo, una
    regresión con 2 puntos); si falta un dato no sale, porque ese caso ya tiene su propio aviso.
    El análisis trae
    `confidence` en modo t, y la regresión `u_slope_expanded`, `u_intercept_expanded` y sus
    `_total_expanded`; las barras de error usan `± z·u` (z, cuantil normal) ya escaladas por el motor. Si la
    cobertura de una parte difiere de la compartida, la parte trae las magnitudes y resultados
    compartidos re-expandidos: el front los usa para "medido vs teórico" de la parte sin repetirlos
    en pantalla ni volver a compararlos con el alumno. En el front `uLabel` recibe la expansión
    (`U (t, 95 %)` o `U (k = …)`), `definitionExpansion` reemplaza a `definitionK` y en modo t
    todos ven `ν = …` junto a cada U y la columna ν; en modo k sigue igual (ν_eff solo el docente).
    `nuText` usa ∞ por encima de 10⁵, igual que el motor. Golden `p1-estadistica-t` y `p2-cc-t`;
    smoke `tests/e2e/smoke-t-student.mjs`.
13. **`feat(comparacion): pruebas de compatibilidad`**: por resultado, colas (`dos`, `mayor`,
    `menor`) y significación de la práctica; veredicto en "medido vs teórico". Autocomparación:
    `tolerance_u` % y veredicto para la U del alumno contra la de la app.
    **Hecho:** la práctica guarda `compatibility: {alpha}` (1, 5 o 10 %, 5 por defecto;
    `POST /practices/{id}/compatibility`) y cada resultado `tails` (`dos`, `mayor`, `menor`) y
    `tolerance_u` (`POST /results/{rid}/tolerance` acepta `tolerance` y/o `tolerance_u`); α y colas
    son cambios estructurales, `tolerance_u` es cosmética. El motor agrega a cada sección (el
    `FormAnalysis` de arriba y el de cada parte) el mapa `compatibility` con las filas que esa sección
    muestra en "medido vs teórico" (símbolo teórico, o `símbolo#k` por determinación → `{statistic,
    critical, nu?, tails, alpha, compatible}`) con `t = Δ/√(u₁² + u₂²)` sobre u_c, ν de Welch–Satterthwaite
    truncado y el cuantil normal si ν es indefinido (`nu` ausente) o mayor que 10⁵; sin veredicto con
    regresión, unidades que no se convierten, u = 0 o valores no finitos. El servidor quita
    `compatibility` de todas las secciones para quien no es staff y la entrega trae `result_tolerances_u`. En el front,
    «Medido vs teórico» suma «t / crítico» y «Veredicto» con una nota de α, colas y ν indefinido solo
    para `canReview`; la autocomparación suma «Veredicto U» (|ΔU %| ≤ `tolerance_u`). El editor
    tiene «Significación», «Prueba» (si hay `compare_with`) y «Tolerancia de U (%)». Smoke
    `tests/e2e/smoke-compatibilidad.mjs`.
14. **`feat(comparacion): valor de referencia por subgrupo`**: `reference_values(course_id,
    practice_id, result_id, group_id?, subgroup_number?, value, u)`; carga en la revisión/curso;
    apartamiento % y prueba; visible al alumno solo si el docente lo habilita.
    **Hecho:** tabla `reference_values(course_id, practice_id, result_id, group_id?,
    subgroup_number?, value, u_expanded?, k)` identificada por el `result_id` (sigue al resultado
    renombrado; la que queda sin resultado se lista como huérfana) y `course_practices.show_reference`
    (apagado por defecto). Rutas `GET|POST /academic/courses/{id}/practices/{pid}/references`,
    `DELETE …/references/{rid}` y `POST …/show-reference` (lee el personal del curso, escribe quien
    lo administra). La entrega trae `references`: por símbolo, la referencia más específica
    (subgrupo, grupo, curso) con u = U/k y ν = ∞, y las filas `app` y `student` con
    `deviation_pct` y la `compatibility` de la PR 13 (α de la práctica, colas del resultado; la u del
    alumno usa el k que la app aplicó a ese resultado); sin veredicto con u total 0 o no finita, sin
    filas para una determinación sin promedio. El alumno la recibe solo con `show_reference` y
    resultados habilitados. Duplicar curso copia `show_reference` y las referencias, salvo las huérfanas.
    Deshabilitar la práctica en el curso conserva sus referencias, que vuelven al rehabilitarla. En el front,
    la vista del curso tiene «Valores de referencia» por práctica (interruptor «Mostrar al alumno»,
    una tabla por resultado con curso, grupos y subgrupos, el heredado como placeholder) y la
    entrega la tabla «Valor de referencia» con App y Alumno y la nota de α y colas. Smoke
    `tests/e2e/smoke-valor-referencia.mjs`.
15. **`feat(regresion): regresión ponderada`**: opción por parte; pesos `1/u_y²`; mismas salidas.
    **Hecho:** `regression: {weighted}` en el `config_json` de la práctica y de cada parte (la
    parte hereda la de la práctica salvo que tenga la suya; cambio estructural, versiona), con
    `POST /practices/{id}/regression` y `POST /practices/{id}/parts/{pid}/regression` (cuerpo
    `{"regression": {"weighted": bool} | null}`; fuera de `regresion_lineal` responde 400 solo al
    elegir ponderado en la práctica o un valor no nulo en la parte, mientras que `null` y
    `weighted: false` solo borran la clave). La opción de cada nivel solo se borra con un cambio
    explícito de su propio tipo fuera de regresión lineal (`set_analysis_kind` en la práctica sin
    partes, el tipo de la parte en la parte); cualquier otra edición (reordenar, mover secciones,
    cambiar o borrar otra parte, el tipo espejado de la práctica con partes) la conserva, y el
    motor y el resumen del borrador la ignoran mientras ese nivel no sea regresión lineal. Con partes, el editor avisa en la práctica cuando la parte de la serie
    tiene su propio ajuste. El motor (ISO/TS 28037 §6) pesa cada punto con
    `wᵢ = 1/u(yᵢ)²`, con la u propia del eje y (x exacta; una magnitud medida en los dos ejes entra
    entera en u(y)); `u(b) = 1/√Σw(x−x̄_w)²` y `u(a)` salen solo de los pesos, ν por
    Welch–Satterthwaite sobre las contribuciones de cada u(yᵢ) (∞ si todas son tipo B, también con 2
    puntos) y `χ² = Σw·r²` con `n − 2` grados de libertad (si n > 2); si supera el cuantil `1 − α`
    (α de la práctica) se avisa en español y U no cambia. Las magnitudes compartidas y los datos de
    cátedra por punto (constantes compartidas) no entran en los pesos ni en χ², para no contarlas
    dos veces: van por la U total con la sensibilidad ponderada; las barras de error (`u_points`)
    sí las incluyen. Si algún punto no tiene u(y) utilizable (falta, 0 o no finita) se cae al ajuste
    común con un aviso. Salidas nuevas `weighted` (solo si el ajuste fue ponderado),
    `chi_squared` y `chi_squared_dof` (juntas); sin la opción no cambia ningún número ni clave
    (golden intactos). Referencia de test: ISO/TS 28037 §6.3 ej. 2. En el front, el editor tiene
    «Ajuste: Común / Ponderado (1/u_y²)» (en la parte, también «Hereda de la práctica») y el panel
    del ajuste rotula «Ajuste ponderado (1/u_y²)» con `χ² = … (ν = …)` y la nota de las barras.
    Smoke `tests/e2e/smoke-regresion-ponderada.mjs`.

**Apreciación del operador (fuera de la lista):** con una escala de modelo `apreciacion`, quien mide
puede ingresar la suya, por magnitud (#239) o en cada determinación; vacía o igual a la de la escala
no se guarda. Queda afuera la apreciación por punto en curvas y regresiones.

### Fase 6 — Archivos

16. **`feat(archivos): archivos de la práctica`**: tabla `files(id, owner_kind, owner_id,
    original_name, ext, size, uploaded_by, created_at)`, guardado en disco, validación de extensión
    y tamaño (`DefaultBodyLimit` solo en esa ruta), descarga con permisos. El docente adjunta guías;
    el alumno las ve en el formulario.
    **Hecho:** tabla `files` genérica (`owner_kind = 'practice'`), archivo en `UPLOAD_DIR/files/{id}`
    sin extensión ni nombre del cliente. `GET /practices/{id}/files` (el personal que ve la práctica
    y los alumnos de los cursos donde está habilitada, con la regla de #203), `POST
    /practices/{id}/files` multipart, campo `file` (quien edita la práctica; pdf, png, jpg, jpeg,
    gif, doc, docx, odt, xls, xlsx, ods, csv o txt sin distinguir mayúsculas → 400, más de 10 MB →
    413), `GET /files/{id}` (`application/octet-stream`, `attachment` con nombre ASCII y
    `filename*` UTF-8, `nosniff`, `no-store`; sin permiso, la misma respuesta que la práctica) y
    `DELETE /practices/{id}/files/{fid}` (borra fila y archivo). Las guías no versionan ni viajan
    en plantillas ni al duplicar un curso; duplicar la práctica las copia y borrarla las borra. En
    el front, el editor tiene el panel «Guías» (lista con tamaño, descarga y borrar con
    confirmación, subida con `accept`; los rechazos del servidor salen en el toast) y el formulario
    del alumno muestra arriba «Guías de la práctica» con un enlace por guía (nada si no hay).
    Smoke `tests/e2e/smoke-archivos-practica.mjs`.
17. **`feat(archivos): adjuntos de la entrega`**: los integrantes adjuntan hasta que se revisa; el
    docente los ve en la revisión.
    **Hecho:** misma tabla `files` con `owner_kind = 'submission'`. `GET /submissions/{id}/files`
    (integrantes y personal que ve la entrega), `POST /submissions/{id}/files` multipart, campo
    `file`, y `DELETE /submissions/{id}/files/{fid}` (solo integrantes aceptados, cualquiera borra
    cualquier adjunto). Se sube y se borra con la misma regla que editar la entrega (`edit_refusal`:
    formulario, pendiente, sin resultados publicados, dentro del plazo y con el curso activo;
    `can_attach` en el detalle); la regla y el tope de 10 adjuntos se chequean antes de leer la
    subida y otra vez dentro de la transacción de escritura, con 400 en español. Cancelar manda la
    cantidad de adjuntos que mostró el aviso y responde 409 si cambió. `GET /files/{id}` sirve los adjuntos con el permiso de ver la entrega; cancelar o
    borrar la entrega borra sus adjuntos del disco. En el front, el detalle de la entrega muestra
    el panel «Adjuntos» (lista con tamaño y descarga; para el alumno con `can_attach`, «n de 10»,
    subida con `accept` y borrar con confirmación; los rechazos salen en el toast) y la revisión
    del docente solo lista y descarga (nada si no hay). Smoke `tests/e2e/smoke-adjuntos-entrega.mjs`.

### Fase 7 — Front

18. **`style(frontend): paleta y acentos`**: tokens nuevos (info, acento secundario, superficies de
    estado), fuera los colores escritos a mano, contraste AA en claro y oscuro.
    **Hecho:** tokens nuevos en `:root` y `:root[data-theme="dark"]` de `static/app.css`:

    | Token | Claro | Oscuro | Uso |
    |---|---|---|---|
    | `--info` | `#1d4ed8` | `#4f9cf9` | tinta informativa |
    | `--info-soft` | `#e4edfd` | `#172a46` | superficie informativa (`.status-chip`, toast info) |
    | `--accent-2` | `#4f46e5` | `#818cf8` | acento secundario (índigo) |
    | `--accent-2-strong` | `#3730a3` | `#c7d2fe` | tinta del acento secundario (`.chip.accent`) |
    | `--accent-2-soft` | `#eaeafd` | `#262a52` | superficie del acento secundario (`.chip.accent`) |
    | `--success-soft` | `#edf8f0` | `#14301f` | `.status.aprobada`, toast de éxito, `.verdict-pass` |
    | `--warn-soft` | `#fbf1dc` | `#362a0e` | `.status.pendiente`, `.warnings`, avisos de la práctica (`.practice-warnings`), aviso de importación |
    | `--danger-soft` | `#fdeceb` | `#3b1d20` | `.status.observada`, toast de error, `.verdict-fail`, error de carga, problemas que bloquean la publicación, error de importación |
    | `--accent-glow` | `rgba(15, 118, 110, 0.10)` | `rgba(45, 212, 191, 0.12)` | brillo del fondo |

    Cada tinta de estado contrasta con su superficie sin tinta `--on-*` aparte. `--line-strong`
    pasa a `#7a899c` / `#71839a` (3:1 sobre `--panel` y `--bg-soft`): oscurece a propósito el borde de botones,
    pestañas y toasts, que ya la usaban, porque los componentes de UI piden 3:1; la usan también
    los bordes de `input`, `select` y `textarea`. `--muted` claro pasa a `#5f6b7e` para llegar a
    4,5:1 sobre la fila resaltada de las tablas (`--accent-soft`), y por lo mismo `--success` y `--warn`
    claros pasan a `#147a3a` y `#985c06` y `--danger` oscuro a `#f98080`; el borde de `.btn-danger` es
    `--danger`. El placeholder ya no baja la opacidad, `.chip` es neutro (`--bg-soft`, `--ink`, borde `--line`), `.chip.accent` lleva
    borde `--accent-2` y la sombra del menú lateral angosto solo aparece con el menú abierto. Fuera los fallbacks fijos de `var()`, `--border` → `--line`,
    `--text-muted` → `--muted`, y la sombra del menú lateral usa `--shadow-md`. `--replicas` es
    un custom property de layout y queda. `tests/palette.test.js` parsea los dos temas (el oscuro
    hereda del claro y debe redefinir todo token salvo `--primary`, `--radius` y `--radius-sm`),
    exige 4,5:1 para texto sobre `--bg`, `--panel`, `--panel-raised`, las filas de tabla (par y
    resaltada) y cada superficie `*-soft`, 3:1 para bordes y acentos gráficos, y que no haya literales de color
    fuera de los tokens ni `var()` sin definir.
19. **`feat(frontend): tablas con búsqueda, orden y paginación`**: un helper en `lib.js` que
    reciben usuarios, estudiantes, entregas, grupos, instrumentos y prácticas.
    **Hecho:** `tableView` (función pura: búsqueda sin mayúsculas ni tildes con todas las palabras,
    orden con `localeCompare("es")` y vacíos al final, páginas de 25) y `mountTable` en
    `static/lib.js`, con el estado por tabla en `state.tables` (sobrevive a los redibujos, no se
    persiste). Lo usan usuarios, estudiantes, grupos, instrumentos y el catálogo de prácticas:
    buscador con total («n de m»), encabezados ordenables con `aria-sort`, paginador solo si hay más
    de una página, y la fila de detalle abierta sigue pegada a su fila y conserva lo escrito. Entregas
    suma un buscador fijo por alumno o práctica que respeta la agrupación curso/grupo/subgrupo y los
    filtros. Los selectores de archivo visibles (guías, inscriptos ODS, adjuntos) usan
    `::file-selector-button` con el aspecto de los botones secundarios. Smoke:
    `tests/e2e/smoke-tablas.mjs`.
20. **`feat(frontend): vistas densas`**: libreta de notas como grilla, miembros como conteo con
    desplegable, secciones colapsables en curso/práctica, menos texto pegado.
    **Hecho:** helper único de plegables en `static/lib.js` (`foldHtml`, `wireFolds`, `revealFold`)
    sobre `<details data-fold="<pantalla>:<id>:…">`, con el estado en memoria en `state.folds`. Regla
    única: lo que el usuario abre o cierra se guarda y gana; la app guarda abierta una sección cuando
    la abre sola (paso del modo guiado, problema nuevo que bloquea publicar, error de una acción,
    volver de una entrega); el valor por defecto de la pantalla vale solo si no hay nada guardado.
    Editor de práctica: cada sección es un plegable con conteo (abiertas las que tienen contenido o
    problemas, «Guías» cerrada por defecto y sin abrirse al llegar la lista), ayudas largas en
    «¿Cómo funciona?», unidades alternativas en un «+N» junto a la unidad; clic en un problema abre
    su sección antes del scroll. Magnitudes de entrada: por decisión del usuario no se agrupan; van
    en el orden real con un chip de color por tipo y subir/bajar como antes. Ficha del curso:
    «Duplicar», «Personal docente», «Importar inscriptos» y «Nuevo grupo» plegables cerrados (se
    abren si fallan); «Referencias» es un botón por práctica habilitada con un panel debajo (uno a la
    vez, conserva lo tipeado). Entregas: filas compactas; las del docente dentro de plegables
    por curso (por id, con su periodo), grupo y subgrupo, abiertos por defecto y forzados abiertos
    mientras se busca; las del alumno en una lista simple con el mismo formato de fila. Catálogo de prácticas: descripción recortada a 2 renglones con el
    texto en `title`. Instrumentos: `groupByBaseName` agrupa solo los nombres con sufijo entre
    paréntesis (un instrumento con el nombre base exacto se suma a sus variantes); la fila-grupo dice
    «N magnitudes» o «N variantes» si alguna magnitud se repite; se agrupa antes de `mountTable`
    (opción `members`), así un grupo no se parte entre páginas, el contador cuenta instrumentos
    individuales y una coincidencia parcial muestra el grupo entero con las sub-filas que coinciden
    marcadas. Grupos: «N integrantes» desplegable («Sin estudiantes» con 0); buscar por integrante
    agrega una línea «coincide: …» en vez de abrir la lista. Libreta: grilla alumnos × ítems con
    encabezado de dos niveles, subtotal por categoría y total general, columna del alumno fija y
    scroll horizontal dentro de la tabla; «sobre X · aporta Y» en el `title` del encabezado y lo que
    lleva en el `title` de cada celda; guardar sigue actualizando los totales en el lugar (#224).
    Queda abierto: `wireFolds` envuelve el setter de `HTMLDetailsElement.prototype.open` para
    distinguir los cambios hechos por código de los del usuario; si molesta, reemplazarlo por un
    aviso explícito desde cada llamador. Smoke: `tests/e2e/smoke-vistas-densas.mjs` (la libreta la
    cubre `smoke-notas.mjs`).

### Fase 8 — Extras

21. **`feat(cursos): fechas de apertura y cierre`** por práctica y grupo; `user_can_submit` las
    respeta; el docente ve el estado.
    **Hecho (fechas de entrega por grupo):** cada grupo tiene día (`lab_groups.weekday`, 1 = lunes)
    y horario (`start_time`/`end_time`); cada práctica habilitada, su semana
    (`course_practices.week_start`, el lunes de la semana elegida, desde «Semana» en la ficha del
    curso). Clase = semana + día del grupo; entrega hasta = clase + 7 días. En la vista del grupo,
    «Fechas de las prácticas» permite mover la clase (la entrega se corre) o la fecha de entrega,
    guardadas como overrides en `group_practice_dates`, con «Restablecer». Un alumno no puede crear
    ni editar entregas, archivos o resultados pasado el día de entrega (hora de Uruguay, UTC−3; vale
    todo ese día): «El plazo de entrega de esta práctica venció el DD/MM/AAAA.». En el selector de
    práctica ve «Entrega hasta: martes 10/03» o «Plazo vencido». Sin semana o sin día, no hay
    plazo. Los docentes no tienen límite. Fecha de apertura: fuera. Cubre
    `smoke-fechas-entrega.mjs`.
22. **`feat(exportar): notas y entregas a CSV`**.
    **Hecho (backend):** `src/courses/export.rs` arma los CSV con `;`, CRLF, UTF-8 con BOM (sin
    `sep=;`), coma decimal con las mismas cifras que la app (hasta 5 significativas, `csv_number`; los % truncados a 2 decimales como `gradePct`, `csv_pct`), fechas `DD/MM/AAAA HH:MM` en UTC−3
    (`uy_datetime`) y `'` delante del texto que empieza con `=`, `+`, `-`, `@`, tab, CR, LF o sus
    variantes de ancho completo (`csv_text`; los números nunca). `GET
    /academic/courses/{id}/export/libreta.csv` (una fila por alumno: cédula, nombre, email, grupos
    sin General, por nombre, puntos por ítem, puntos y % por categoría (las categorías sin ítems no salen, como en la grilla), total, nota, estado aunque no esté
    publicado, asistencia «Asistió»/«Faltó»/«Pendiente» por práctica y «Faltas») sale de la misma
    libreta que `/grades` arma para el personal (`course_gradebook`). `GET
    /academic/courses/{id}/export/entregas.csv` (una fila por entrega con integrantes aceptados,
    cédulas en el mismo orden, quién la envió, estado, fecha, puntos solo si está aprobada, máximo del
    ítem de informe y modo; si quien la envió fue sacado del informe y no queda nadie aceptado,
    Integrantes y Cédulas van con «—»), ordenada por práctica, grupo (por nombre, como en la vista de grupos), subgrupo y fecha.
    Solo personal del curso (`require_course_staff`); el curso se lee al chequear el permiso y una vez más para armar el archivo (si desaparece en el medio, 404); archivo
    `libreta-<curso>-<periodo>.csv` / `entregas-<curso>-<periodo>.csv` con `content_disposition`.
    Las cédulas solo le llegan al admin («—» si el alumno no tiene); para el resto del personal la
    columna Cédula/Cédulas queda, pero con las celdas vacías.
    **Hecho (front):** sección «Exportar» en la ficha del curso (personal) con «Descargar libreta
    (CSV)» y «Descargar entregas (CSV)», y «Descargar libreta (CSV)» junto al selector de «Cargar
    notas». Bajan con `downloadFile` (fetch + Blob; un error va al toast) y el nombre sale del
    `Content-Disposition` (`dispositionFilename`). El botón de «Cargar notas» espera a que terminen
    de guardarse las notas recién tipeadas (`gradeSavesSettled`) antes de bajar. Cubre `smoke-exportar.mjs`.
23. **`feat(exportar): PDF de entrega y de notas`**: informe de entrega (datos,
    resultados con el formato del curso, comparaciones, gráfico de la regresión como SVG), libreta
    del curso y hoja de notas del alumno. Se arma en el navegador con pdfmake y se descarga de a uno;
    Typst en el servidor se descartó porque obligaba a rehacer en Rust el informe que ya arma
    `static/analysis*.js`, y servía para lotes, que quedan fuera.
    **Hecho (base):** `static/pdf.js` carga pdfmake al primer pedido, arma la hoja A4 con encabezado
    y pie, y convierte lo que está en pantalla (`domToPdf`), así el PDF no muestra nada que la
    persona no vea.
    **Hecho (entrega):** «Descargar PDF» en la entrega abierta (alumno y docente) convierte lo que se
    ve, sin los controles de edición; cubre `smoke-pdf.mjs`.
    **Hecho (notas):** «Descargar libreta (PDF)» junto a los CSV (ficha del curso y «Cargar notas»)
    arma la libreta A4 apaisada desde el gradebook (`static/pdf-gradebook.js`: Alumno, Grupos,
    puntos por categoría, Total, Nota, Estado (si el curso tiene estados) y Faltas), después de `gradeSavesSettled`. En «Notas»
    el alumno baja su hoja de cada curso con «Descargar PDF» (lo que ve en pantalla). Cubre
    `smoke-pdf.mjs`. **PR 23 hecha.**
24. **`feat(cursos): archivar y duplicar curso`**: `courses.active` ya existe; duplicar copia
    grupos, prácticas habilitadas, instrumentos y personal, sin estudiantes.
    **Archivar (hecho):** quien administra el curso lo archiva o reactiva desde "Datos del curso"
    (`active` en `UpdateCourse`). Archivado, se congelan grupos, integrantes, subgrupos,
    inscripción, baja, importación, prácticas habilitadas e instrumentos, además de las entregas
    (#203). Las entregas y los cambios de grupos, integrantes, subgrupos, inscripción, importación
    y prácticas vuelven a mirar el curso dentro de su transacción (`ensure_course_open`,
    `ensure_group_course_open`, `ensure_submission_course_open`), así que archivar en el mismo
    instante no los deja pasar. El nombre de un subgrupo y el alta, edición y baja de instrumentos
    y escalas solo se chequean en la ruta, antes de escribir: un cambio que coincida con el
    archivado no toca datos de alumnos y se revierte reactivando. Siguen permitidos el personal, las
    notas, la revisión y editar los datos del curso. El docente ve los archivados con la marca
    "Archivado" y el filtro "Mostrar archivados"; salen de los selectores (entrega, grupos,
    instrumentos, inscripción) y siguen en la libreta.
    **Duplicar (hecho):** el admin y quien administra el instituto del curso lo duplican desde
    "Datos del curso" (`POST /academic/courses/{id}/duplicate`); el permiso se revalida dentro de la
    transacción. Se piden nombre y periodo. Se puede duplicar un curso archivado y el nuevo nace
    activo, con las mismas horas de edición y ventana de aceptación. Se copian los grupos (nombre,
    cantidad de subgrupos y tipo; General se copia como cualquier otro y nunca queda repetido), las
    prácticas publicadas del curso con su estado habilitada o deshabilitada (las archivadas o en
    borrador no), los instrumentos con todas sus escalas y el personal con su marca de
    administrador. No se copian alumnos, integrantes,
    nombres de subgrupo, asignaciones, entregas ni notas (los componentes de nota quedan para la
    PR 25).

#### Pendientes (anotados en el review de #202, sin número de PR todavía)

- **Una cuenta docente en un curso y alumna en otro.** Para una persona y un curso, el rol sale de
  esta regla, en este orden; nadie lo elige:
  1. cuenta `admin`: personal, siempre. Nunca es alumna: si le quedaron filas de inscripción, de
     grupo o de informes, se ignoran y no se borran;
  2. inscripta en `course_members`: alumna, aunque también figure en `course_staff` o administre el
     instituto del curso (ante la duda, menos permisos);
  3. cuenta `docente` en `course_staff`, o que administra el instituto del curso: personal;
  4. el resto no tiene rol en el curso. Una cuenta `estudiante` sigue abriendo las entregas que
     integra, con la vista de alumno. Una cuenta `docente` que dejó el personal y no está inscripta
     no ve ni modifica ninguna, aunque la haya entregado, ni ve por ella la práctica.

  El admin es el único que habilita una cuenta como `docente`. Una cuenta `docente` se inscribe como
  cualquier estudiante, con las reglas del punto 3. Son tres PRs:
  1. **Permisos del servidor (hecho, #253).** La regla está escrita una vez (`course_staff_sql!`) y la
     usan los permisos de curso, las entregas, los archivos, la fecha de entrega y las prácticas.
     Los inscriptos, la libreta, la asistencia, las invitaciones y los cambios de integrantes
     cuentan a toda persona inscripta que no sea `admin`. Los listados de docente dejan afuera los
     cursos que la persona cursa. La importación del ODS toma como inscripta a una cuenta
     `docente` que ya está en el curso, y a una cuenta `admin` nunca.
  2. **Menú, pantallas y listados (hecho).** Quien tiene los dos roles ve en el menú «Donde enseño»
     (las pantallas de docente) y «Donde curso» (prácticas, Mis entregas y Notas); con uno solo, el
     menú no cambia. La sección que se toca fija el lado (`state.side`: `teach` o `take`): cada lado
     guarda sus propias listas y toda la pantalla es de docente o de estudiante, nunca una mezcla.
     `/auth/me` dice qué lados tiene la persona (`teaches`, `takes`). El front manda el
     encabezado `x-list-as: student` en todo pedido de `GET /academic/context`, `/submissions` y
     `/grades` del lado `take`. A una cuenta `docente` le devuelve lo que vería como estudiante en
     los cursos que cursa; a las demás no les cambia nada. Solo elige cuál de sus listas viene, no
     da permisos. Va siempre, sin mirar el rol, para que una cuenta que pasa a `docente` con la
     página abierta siga viendo sus cursos. Las invitaciones se ven en los dos lados y «Datos» usa
     los grupos donde cursa.
     «Estudiantes» incluye a las cuentas `docente` inscriptas y «Editar» abre su ficha.
     «Agregar docente» no ofrece a quien está inscripto en el curso.
  3. **Inscribir cuentas `docente` (hecho),** a mano y desde el ODS de bedelía. Inscribe quien
     administra el curso, con el curso activo. Los rechazos se deciden dentro de la transacción que
     inscribe:
     - una cuenta `admin`, nunca;
     - quien está en `course_staff` de ese curso: primero hay que quitarlo del personal;
     - quien administra el instituto del curso, si lo pide alguien que solo administra el curso: lo
       inscribe un admin u otra persona que administre ese instituto (o se inscribe por su cuenta);
     - una cuenta `docente` con entregas propias en ese curso.

     A mano se hace desde «Estudiantes», que para quien administra algún curso lista también todas
     las cuentas `docente`; quien enseña sin administrar ve solo a las inscriptas en sus cursos. La
     ficha no ofrece los cursos donde la persona es del personal ni aquellos donde quien mira no
     puede inscribirla. Inscribir una cuenta `docente` (también la propia) pide confirmación siempre:
     mientras curse no edita las prácticas del curso y, si administra el instituto, deja de
     administrarlo. No se intenta adivinar en el navegador si hoy las edita, porque quien inscribe no
     siempre ve sus otros cursos. El pedido lleva lo aceptado (`accepted`, igual que el ODS); si la
     cuenta pasó a ser `docente` o a administrar el instituto después de cargar la página, responde
     409, no escribe nada y la pantalla recarga los datos para preguntar lo que corresponde.

     El ODS usa las mismas reglas: la fila dice que es una cuenta docente, o avisa por qué no se
     inscribe, y no crea otra cuenta si el nombre coincide con una cuenta `docente` sin cédula. Al
     confirmar hace una sola pregunta por todas las cuentas `docente` que se inscriben. El pedido
     lleva los ids aceptados en la vista previa y si cada persona deja de administrar el curso
     (`accepted`); si al recalcular aparece una cuenta `docente` que no se aceptó, o que ahora además
     deja de administrarlo, responde 409 y no escribe nada. La clave inicial (la cédula) sigue
     valiendo solo para cuentas `estudiante`.

     Nadie edita una práctica habilitada en un curso activo que cursa, aunque administre el
     instituto u otro curso: `require_practice_editor` rechaza todas las rutas de edición, también
     duplicar, publicar, archivar, borrar y las guías. La edita otra persona que administre el
     instituto o un admin. En el catálogo la práctica queda a la vista con «La cursás», sin «Editar»
     ni «Duplicar» (`taken` en `/academic/context` y `/practices`); si ya estaba abierta en el editor,
     este lo dice, queda de solo lectura y conserva lo escrito. Se vuelve a poder editar si el
     curso se archiva, la práctica se deshabilita ahí o la persona se da de baja.

  Límites conocidos:
  - las prácticas se comparten entre cursos, así que quien es docente del instituto sigue **viendo**
    la definición y las fórmulas de una práctica que también cursa; no puede editarla ni duplicarla
    mientras el curso está activo;
  - quien cursa una práctica igual puede exportarla e importar la copia; la original no cambia;
  - una cuenta `docente` con entregas propias en un curso no se puede inscribir ahí mientras existan,
    y pasado el plazo de edición nadie puede borrarlas.
- **`feat(cursos): dar de baja a un alumno del curso`.** Nunca hubo baja del curso: quitar de un
  grupo no borra `course_members`. Con la regla de General, quien queda sin grupo vuelve a
  General y General no se puede vaciar a mano, así que un ODS importado en el curso equivocado no
  se puede limpiar. La baja borra la inscripción, las membresías de grupo y sus asignaciones sin
  informe, igual que `leave_group`.
  **Hecho:** `POST /academic/courses/{id}/members/remove` (solo quien administra el curso, como
  inscribir) llama a `unenroll_course_member`: borra la inscripción, sale de todos los grupos del
  curso (General incluido) y pierde sus invitaciones pendientes. Se rechaza si el alumno tiene
  entregas o notas en el curso. Botón "Dar de baja" en la ficha del alumno y en los inscriptos
  que no estaban en el ODS importado.

### Fase 9 — Calificación

Numeradas al final para no renumerar, pero **van después de la Fase 2** (los informes usan los
subgrupos) **y antes de las PRs 20, 22 y 23** (libreta en grilla, CSV y PDF de notas).

Hoy: `grade_components(course_id, kind ∈ pregunta|informe|parcial, max_points, weight_points)` y
`grade_scores` cargados a mano; la nota de la revisión (`submissions.score`, 0–100) no llega a la
libreta (`src/submissions/gradebook.rs`, `static/gradebook.js`).

25. **`feat(notas)!: esquema de calificación por curso`**.
    - `grade_categories(id, course_id, kind, name, total_points, equal_items, min_pct?, position)`
      con `kind` ∈ pregunta, informe, parcial, examen, concepto, otro. `grade_components` pasa a
      colgar de una categoría (`category_id`, `practice_id?`); con `equal_items` el máximo de cada
      ítem es `total / cantidad` y se recalcula al agregar o quitar. Los componentes actuales se
      migran a una categoría por `kind` (`weight_points` desaparece: el total es el de la categoría).
    - Asistente en el curso: "N preguntas por práctica habilitada", "un informe por práctica",
      "K parciales", "examen", "concepto"; editable después ítem por ítem.
    - Totales en `StudentGradeSummary`: puntos y % por categoría y sobre el total del curso.
      Tests de los cálculos (iguales, individuales, ítems sin nota).
    - Borrar una nota en la libreta (dejar la celda vacía borra la fila de `grade_scores`). Del
      review de #204: hoy una nota cargada por error no se puede quitar, y la baja de un alumno
      se rechaza mientras tenga notas en el curso.
    **Hecho:** `grade_categories` por curso (ítems iguales con total repartido al leer, o aporte
    propio por ítem y total = suma); cada ítem guarda su escala (`max_points`). La migración pasa
    los componentes viejos a una categoría por `kind`. `/grades/categories` y `/grades/components`
    con alta, edición y borrado en cascada (el front confirma cuántas notas se pierden);
    `raw_points: null` borra la nota. Panel «Esquema de calificación» en Cargar notas (quien
    administra el curso), libreta y ficha agrupadas por categoría con totales y %, y vista
    «Notas» del alumno. Duplicar curso copia el esquema sin notas. El asistente pasa a una PR
    aparte; `min_pct` va en la PR 27 y `practice_id` con el asistente o la PR 26.
    **Asistente hecho:** tabla «Armar por práctica» en el mismo panel (`static/grade-table.js`):
    fila general para todas las prácticas, valores propios por práctica, parciales, examen y
    concepto, con subtotales y total a la vista. Guarda todo junto con
    `PUT /grades/courses/{id}/items`; no borra ni renombra ítems. Smoke
    `smoke-esquema-por-practica.mjs`.
26. **`feat(notas): informes calificados desde la revisión`**.
    - La revisión de una entrega pide puntos sobre el máximo del componente de informe de esa
      práctica (reemplaza el 0–100). Al guardar, se copia a los integrantes aceptados
      (`grade_scores.source = 'informe'`); un ajuste en la libreta queda `manual` y no se pisa.
    - Agregar o quitar integrantes actualiza sus notas de informe.
    **Hecho:** `grade_components.practice_id` (solo ítems de categorías `informe`, práctica
    publicada y habilitada, una por curso) y `grade_scores.source` (`manual` | `informe`).
    `sync_report_grade` recalcula la nota de (práctica, alumno) desde la entrega aprobada más
    reciente con puntos y se llama al revisar, al cambiar integrantes, al borrar la entrega, al
    vincular el ítem y al vaciar la celda; una nota `manual` no se pisa. `submissions.score`
    guarda los puntos sobre el máximo del ítem (400 si se pasan o si no hay ítem). Front: selector
    «Práctica» en el esquema (confirma antes de reemplazar notas), «Puntos … de N» con aviso de
    que pasa a la libreta al aprobar o el aviso de ítem faltante, marca «del informe» en la
    libreta y «Nota: X / N» para el alumno. Smoke `smoke-informes-calificados.mjs`.
27. **`feat(notas): escala de notas y estado del curso`**.
    - `grade_scale(course_id, label, min_pct, passing)` con plantillas: UdelaR simbólica
      (cortes editables, a confirmar con la cátedra) y numérica; o a mano.
    - `course_outcomes(course_id, label, min_pct, position)` (Exonera, Gana el curso, …). El estado
      es el primero cuyo umbral se cumple **y** con todos los mínimos por categoría cumplidos; si no,
      el último (Reprueba). Mínimos por estado distintos: solo si aparece el caso.
    - Libreta y vista del alumno con nota simbólica, estado y qué mínimo falta.

    **Hecho:** `grade_scale(course_id, label, min_pct, passing)` ordenada por `min_pct`
    descendente (sin `position`); sin filas, el curso usa la UdelaR en memoria (el arranque no
    siembra nada). `course_outcomes(course_id, label, min_pct, position)`,
    `grade_categories.min_pct` y `courses.results_published`. `PUT
    /grades/courses/{id}/scale` y `/outcomes` reemplazan la lista entera en una transacción y
    validan el conjunto. `StudentGradeSummary` suma `scale_label`, `passing` (solo la nota),
    `outcome` (estado, también mira mínimos) y `missing_minimums`; al alumno sin publicar no le
    llega nada de eso, ni la escala, los estados o los `min_pct`. Duplicar copia todo y nace sin
    publicar. Front: «Mínimo %» por categoría, tablas editables «Escala» (plantillas UdelaR y
    0–12) y «Estados del curso», columnas Nota y Estado en la libreta y la ficha, casilla
    «Publicar resultado final» en los datos del curso, aviso fijo con confirmación al guardar
    escala, estados o mínimos con el resultado publicado. Smoke `smoke-escala-estado.mjs`.
28. **`feat(cursos): asistencia a las prácticas`** (después de la 26).
    - Asistió a una práctica si es integrante aceptado de una entrega de esa práctica en el curso,
      o si tiene nota en una pregunta de esa práctica (`grade_components.practice_id`). Se calcula
      al leer; solo se guardan las correcciones del docente:
      `attendance_overrides(course_id, practice_id, user_id, present, updated_by, updated_at)`.
    - Vista "Asistencia" del curso: grilla alumnos × prácticas habilitadas (✓ / ✗, con marca si la
      corrigió el docente), clic para corregir, filtros "faltó a alguna práctica" y "faltó a la
      práctica X", y por grupo. Entra en el CSV y el PDF de notas.
    - La vista se puede filtrar por fecha de cierre (PR 21): solo cuentan como faltas las prácticas
      ya cerradas para su grupo. Ausencia justificada o un mínimo de asistencia en el estado del
      curso: solo si aparece el caso.

    **Hecho:** `attendance_overrides(course_id, practice_id, user_id, present, updated_by,
    updated_at)` (PK de los tres, FKs `ON DELETE CASCADE`; nace vacía). Los ítems de categorías
    `pregunta` también se vinculan a una práctica (varios por práctica); la unicidad, el chequeo de
    puntos de revisión y la sincronización de notas (`report_item`, `sync_practice_grades`) quedan
    solo para `informe`; cambiar una categoría de `pregunta` a otro tipo suelta sus vínculos.
    `src/courses/attendance.rs` calcula al leer: asistió si es integrante aceptado de una entrega
    de la práctica en el curso (cualquier estado) o tiene nota en una pregunta vinculada; cerrada
    si pasó (hoy en UTC−3) la fecha de entrega más tardía entre sus grupos con fecha, sin ninguna
    nunca cierra; estado = corrección, si no asistió, si no falta si cerrada, si no pendiente.
    `GET /grades` suma `attendance_practices` (no borrador —publicadas o archivadas— y habilitadas) al curso y `attendance`
    (`practice_id`, `present`, `computed`, `corrected`, `closed`) a cada alumno; el alumno ve la
    suya aunque el resultado no esté publicado. `POST /academic/courses/{id}/attendance` con
    `{practice_id, user_id, present: bool | null}` (personal del curso, también archivado; `null`
    borra) devuelve la celda. Dar de baja borra las correcciones del alumno en el curso; duplicar
    no las copia; una práctica deshabilitada sale de las columnas y su corrección vuelve al
    rehabilitarla. Pestaña «Asistencia» del personal (✓ / ✗ / «Pendiente», marca «corregida»,
    filtros por grupo, «Faltó a alguna», «Faltó a la práctica» y «Contar faltas solo de prácticas
    cerradas»); el selector «Práctica» aparece también en ítems de pregunta. En «Notas» el alumno
    ve por práctica «Asistió», «Faltó» o «Pendiente». Smoke `smoke-asistencia.mjs`.

### Fase 9b — Institutos o cátedras

30. **`feat(institutos): cursos agrupados por instituto o cátedra`** (después de la PR 3 #195;
    conviene antes de la importación, la PR 8, porque decide quién crea los cursos).
    - Tabla `institutes(id, name)`, y `courses.institute_id`. La migración crea un instituto por
      defecto con todos los cursos que ya existen.
    - Personal por instituto: `institute_staff(institute_id, user_id, manager)`. El admin asigna uno
      o más administradores por instituto. Quien administra un instituto crea cursos dentro de él,
      asigna docentes (comunes o administradores) a esos cursos y ve todos los cursos del instituto.
      El personal de cada curso sigue en `course_staff(course_id, user_id, manager)`.
    - Una persona puede tener roles distintos en distintos institutos y cursos: administrar un
      instituto, administrar un curso de otro y ser docente común en un tercero. Los permisos se
      resuelven por recurso:
      - es admin global;
      - administra el instituto del curso;
      - administra el curso;
      - es personal del curso.
    - Los docentes y los administradores quedan compartimentados: cada uno ve el personal, los
      cursos y las prácticas de sus institutos. Los estudiantes no: quien administra algo sigue
      viendo a todos (decisión del 2026-12-01, porque un alumno cursa en varios institutos).
    - El catálogo de prácticas podría pasar a ser por instituto, con plantillas compartidas. Se
      decide al planificar la PR.
    - UI: pestaña o selector de instituto; "Nuevo curso" pasa a quien administra el instituto;
      panel "Personal del instituto".
    - **Hecho:** `institutes` e `institute_staff` (con `manager = 0` son los docentes del instituto;
      solo ellos entran al personal de sus cursos). La migración crea "Instituto" con todos los
      cursos y prácticas y suma a cada docente como común; no nombra administradores. El catálogo
      de prácticas es por instituto (`practices.institute_id`): las edita quien administra el
      instituto o alguno de sus cursos, las ve su personal, y solo se habilitan en cursos del mismo
      instituto. No hay prácticas compartidas entre institutos: para eso están la biblioteca y
      exportar/importar. El nombre del instituto es único sin distinguir mayúsculas (`name_key`, en minúsculas Unicode). Las cuentas de docente las sigue creando solo el admin. Mover un curso o
      una práctica de instituto y borrar institutos quedan para cuando aparezca el caso.
    - **Bug (del review de #201; existía antes de los institutos), arreglado en una PR aparte:** un
      estudiante recibe en `/academic/context` y `GET /practices` todas las prácticas publicadas
      de todos los institutos, y `GET /practices/{id}/definition` le devuelve la definición de
      cualquier práctica publicada o archivada (`ensure_student_can_see` solo mira el estado).
      En pantalla no se ve (el menú usa las prácticas de sus cursos) y no puede entregar, pero
      lee prácticas de cursos y de institutos ajenos. Arreglo: la práctica está habilitada en
      uno de sus cursos **o** es integrante de una entrega de esa práctica (para que siga viendo
      entregas viejas de prácticas que se deshabilitaron), con tests de los dos casos. Hecho:
      `db::student_practice_ids` (habilitada en un curso activo del alumno, o integrante aceptado
      de una entrega de esa práctica; un invitado pendiente no abre la entrega, así que no cuenta) filtra `practices_for_user`;
      `db::student_sees_practice` (la misma consulta, para una práctica) filtra
      `ensure_student_can_see` (definición, `analyze-preview` y `live-values`). Cuando
      `analyze-preview` o `live-values` traen `submission_id`, el permiso lo da el acceso a la
      entrega y no el estado de la práctica: así se recalcula una entrega cuya práctica se archivó.
      En la misma PR (#203), **archivar un curso lo congela**: nadie entrega en él (tampoco el
      docente); el alumno ya no edita, cancela ni carga resultados, y sus invitaciones
      desaparecen; el docente ya no agrega, quita ni mueve integrantes. Corregir y cargar el resultado
      del alumno siguen permitidos al docente.
      El chequeo de curso activo dentro de la transacción de escritura llegó con la PR 24
      (archivar); el plazo de edición y el estado de corrección todavía se miran antes.

### Fase 10 — Cierre

29. **`refactor: revisión de código y calidad del plan 08`** (al final; si el diff crece, se parte
    en varias PRs `refactor` por área).
    - Medición nueva con el método v1 del plan 07 (`scripts/calidad/medir.sh`, mutantes y
      complejidad incluidos) y su informe en `docs/calidad/`, comparando contra la línea base.
    - Separar los módulos que hayan crecido de más. Candidatos de hoy: `src/routes/practice_admin.rs`
      (6.238 líneas), `src/computation/engines.rs` (3.094), `static/practices-admin.js` (2.031),
      `src/submissions/mod.rs`, `src/db/mod.rs` y `static/app.css`; más lo que sumen las fases
      anteriores (permisos, calificación, archivos, PDF). Criterio: un archivo por responsabilidad,
      sin funciones sobre los umbrales del plan 07.
    - Del review de #201: `is_course_staff` e `is_course_manager` buscan en cada llamada el
      instituto del curso y los institutos que administra el usuario, y `academic_context` las
      llama una vez por curso (y `institute_summaries` hace una consulta de personal por
      instituto). Cargar `managed_institutes` una vez por pedido o resolverlo en SQL.
    - Revisión de duplicación y código muerto (Sonar, knip, `cargo-machete`) y de la política de
      comentarios y doctests.
    - Mismas reglas que los refactors del plan 07: sin cambios de comportamiento, tests, E2E y
      golden sin cambios.

## Verificación (cada PR)

- `cargo test` (incluye golden y tests de rutas), `npm test`, `npm run test:e2e`, `cargo clippy`.
- Rutas nuevas con tests en `src/routes/tests.rs` (un caso permitido y uno prohibido por rol).
- Cambios de esquema: la app arranca sobre una copia de `data/quantify.db` actual.
- Motor: golden sin cambios con los valores por defecto (k = 2); casos nuevos con resultados
  verificados a mano (t de tabla para ν entero).
- Front: smoke E2E de la vista tocada y captura en claro y oscuro.
- Importación: test con un ODS sintético (sin datos reales) en `tests/fixtures/`.
