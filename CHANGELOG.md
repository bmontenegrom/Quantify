# Changelog

## [2.3.0](https://github.com/bmontenegrom/Quantify/compare/v2.2.0...v2.3.0) (2027-01-02)


### Funcionalidades

* **entregas:** apreciación del operador por determinación ([#259](https://github.com/bmontenegrom/Quantify/issues/259)) ([7d93b3b](https://github.com/bmontenegrom/Quantify/commit/7d93b3b947b461330ccb9f11dad868f2398d7976))


### Correcciones

* **frontend:** avisa si no cargan los instrumentos y conserva el borrador ([#260](https://github.com/bmontenegrom/Quantify/issues/260)) ([c08aff6](https://github.com/bmontenegrom/Quantify/commit/c08aff6bd5b1cf61ab57ce06a798f3cdb04986e7))

## [2.2.0](https://github.com/bmontenegrom/Quantify/compare/v2.1.0...v2.2.0) (2027-01-01)


### Funcionalidades

* **cursos:** inscribir cuentas docentes y bloquear las prácticas que cursan ([#255](https://github.com/bmontenegrom/Quantify/issues/255)) ([3a100e8](https://github.com/bmontenegrom/Quantify/commit/3a100e8f7710cfcc16e9245db1fc67ef95bb8c09))
* **frontend:** menú con los cursos donde enseño y los que curso ([#254](https://github.com/bmontenegrom/Quantify/issues/254)) ([ede632e](https://github.com/bmontenegrom/Quantify/commit/ede632e3a9fb791c3d2f6cf6e7272686b2489b3a))
* **notas:** tabla por práctica para armar el esquema de calificación ([#252](https://github.com/bmontenegrom/Quantify/issues/252)) ([e34a5b6](https://github.com/bmontenegrom/Quantify/commit/e34a5b633b4e6e4de10086fb7df0c9da801fd174))
* **permisos:** el servidor decide el rol de cada persona según el curso ([#253](https://github.com/bmontenegrom/Quantify/issues/253)) ([a48c403](https://github.com/bmontenegrom/Quantify/commit/a48c403e7afe756dad1dd85b8bcf71b7121591ce))

## [2.1.0](https://github.com/bmontenegrom/Quantify/compare/v2.0.0...v2.1.0) (2026-12-30)


### Funcionalidades

* **entregas:** apreciación del operador por magnitud ([#239](https://github.com/bmontenegrom/Quantify/issues/239)) ([19cf17c](https://github.com/bmontenegrom/Quantify/commit/19cf17cd8f95f75133a3034898a9495e1ce73708))


### Correcciones

* **entregas:** comentario del docente oculto mientras la entrega está pendiente ([#235](https://github.com/bmontenegrom/Quantify/issues/235)) ([c5e9121](https://github.com/bmontenegrom/Quantify/commit/c5e9121b00927ef2141a03217fa3b170fac504ef))
* **entregas:** conserva el cronómetro, los campos vacíos y el envío en curso al recargar ([#241](https://github.com/bmontenegrom/Quantify/issues/241)) ([a8a11f4](https://github.com/bmontenegrom/Quantify/commit/a8a11f4d488a3f5977e71ce1ef979770fd84a94f))
* **entregas:** conserva el registro de lecturas descartadas al editar una entrega ([#244](https://github.com/bmontenegrom/Quantify/issues/244)) ([c338732](https://github.com/bmontenegrom/Quantify/commit/c338732b856c3cdd849f03c2ecc8facab0155702))
* **entregas:** conserva la unidad de lo que escribió el alumno si el docente la cambia ([#243](https://github.com/bmontenegrom/Quantify/issues/243)) ([a069865](https://github.com/bmontenegrom/Quantify/commit/a069865914a8ae645945fe964558a8cbea48bdc6))
* **entregas:** conserva lo escrito cuando se recarga el formulario ([#240](https://github.com/bmontenegrom/Quantify/issues/240)) ([b5dd31d](https://github.com/bmontenegrom/Quantify/commit/b5dd31d6e7c2e1ec6e42cf6ac63cc0762aac1a35))
* **entregas:** no deja cancelar sin poder volver a entregar y muestra el valor por defecto corregido ([#242](https://github.com/bmontenegrom/Quantify/issues/242)) ([2d73a59](https://github.com/bmontenegrom/Quantify/commit/2d73a5975d477621d6e1022f8d1af94fe15bb581))
* **entregas:** valida el instrumento y la escala de cada magnitud al guardar ([#236](https://github.com/bmontenegrom/Quantify/issues/236)) ([fd84cfd](https://github.com/bmontenegrom/Quantify/commit/fd84cfd6d92777a3ddff66fb6356704c797e0aae))
* **frontend:** conserva lo escrito en la ficha del estudiante y el clic en «descartar» ([#247](https://github.com/bmontenegrom/Quantify/issues/247)) ([27aba03](https://github.com/bmontenegrom/Quantify/commit/27aba034777c8c3f9dde82ca5764a3eb27e22331))
* **frontend:** el resultado de una acción queda en la ficha donde se hizo ([#248](https://github.com/bmontenegrom/Quantify/issues/248)) ([f28f967](https://github.com/bmontenegrom/Quantify/commit/f28f96701c6cd4fb668381839d6120fb5f3855e1))
* **frontend:** espera los datos del curso antes de mostrar las vistas del docente ([#245](https://github.com/bmontenegrom/Quantify/issues/245)) ([548db21](https://github.com/bmontenegrom/Quantify/commit/548db2130633173a29c1220a094ebb44b1eddbb8))
* **frontend:** limita los intervalos del histograma y conserva lo escrito en «Datos» al cargar ([#246](https://github.com/bmontenegrom/Quantify/issues/246)) ([c9eabf0](https://github.com/bmontenegrom/Quantify/commit/c9eabf0de0763f45509c76377424a1e8ae3f239f))

## [2.0.0](https://github.com/bmontenegrom/Quantify/compare/v1.1.0...v2.0.0) (2026-12-22)


### ⚠ BREAKING CHANGES

* **notas:** esquema de calificación por curso ([#224](https://github.com/bmontenegrom/Quantify/issues/224))

### Funcionalidades

* **cursos:** asistencia a las prácticas ([#229](https://github.com/bmontenegrom/Quantify/issues/229)) ([4f193b4](https://github.com/bmontenegrom/Quantify/commit/4f193b41ebddf4733b9f913940ce882bed6b1147))
* **cursos:** fechas de entrega por grupo ([#228](https://github.com/bmontenegrom/Quantify/issues/228)) ([314452d](https://github.com/bmontenegrom/Quantify/commit/314452d610b19c350ebb9c4b0fcbbfb380ea2767))
* **exportar:** notas y entregas a CSV ([#230](https://github.com/bmontenegrom/Quantify/issues/230)) ([5709385](https://github.com/bmontenegrom/Quantify/commit/5709385c6adfb70ec97d0272c98be19775cd0ed4))
* **exportar:** PDF de entrega y de notas ([#231](https://github.com/bmontenegrom/Quantify/issues/231)) ([5e664ea](https://github.com/bmontenegrom/Quantify/commit/5e664ea0951bc9aa98452e2cd1b092ac10486c69))
* **frontend:** tablas con búsqueda, orden y paginación ([#223](https://github.com/bmontenegrom/Quantify/issues/223)) ([e015d0b](https://github.com/bmontenegrom/Quantify/commit/e015d0b88215a8dcbf21c8274a5cb6657a03f13e))
* **frontend:** vistas densas ([#225](https://github.com/bmontenegrom/Quantify/issues/225)) ([5a5ab3e](https://github.com/bmontenegrom/Quantify/commit/5a5ab3e596064dfb3cbb167542cde540b5a38ff6))
* **notas:** escala de notas y estado del curso ([#227](https://github.com/bmontenegrom/Quantify/issues/227)) ([7e8f611](https://github.com/bmontenegrom/Quantify/commit/7e8f6113b3da402dde3a3ee0d38ef76f7cd68c3d))
* **notas:** esquema de calificación por curso ([#224](https://github.com/bmontenegrom/Quantify/issues/224)) ([01720cb](https://github.com/bmontenegrom/Quantify/commit/01720cbb542a92aa592098b4e9678f8fa597f0a7))
* **notas:** informes calificados desde la revisión ([#226](https://github.com/bmontenegrom/Quantify/issues/226)) ([12fafb8](https://github.com/bmontenegrom/Quantify/commit/12fafb87339d3b2d07ce00f05645457a673c135b))

## [1.1.0](https://github.com/bmontenegrom/Quantify/compare/v1.0.0...v1.1.0) (2026-12-15)


### Funcionalidades

* **archivos:** adjuntos de la entrega ([#218](https://github.com/bmontenegrom/Quantify/issues/218)) ([90fee96](https://github.com/bmontenegrom/Quantify/commit/90fee96af331726a32c114759890c5050b745107))
* **archivos:** archivos de la práctica ([#217](https://github.com/bmontenegrom/Quantify/issues/217)) ([134f458](https://github.com/bmontenegrom/Quantify/commit/134f458272440be271e134e704c64ded493cf08e))

## [1.0.0](https://github.com/bmontenegrom/Quantify/compare/v0.9.1...v1.0.0) (2026-12-12)


### ⚠ BREAKING CHANGES

* **grupos:** de mesas a subgrupos ([#196](https://github.com/bmontenegrom/Quantify/issues/196))

### Funcionalidades

* **comparacion:** pruebas de compatibilidad ([#211](https://github.com/bmontenegrom/Quantify/issues/211)) ([73aa7b1](https://github.com/bmontenegrom/Quantify/commit/73aa7b117055ecdc9b2c61ada44bba885c0e8b90))
* **comparacion:** valor de referencia por subgrupo ([#212](https://github.com/bmontenegrom/Quantify/issues/212)) ([fc86edf](https://github.com/bmontenegrom/Quantify/commit/fc86edf5fddeaa70057b328dfe6764018e3ea0ab))
* **cursos:** archivar y reactivar curso ([#205](https://github.com/bmontenegrom/Quantify/issues/205)) ([032d883](https://github.com/bmontenegrom/Quantify/commit/032d883381a46549da27339c48dfdca226e26f28))
* **cursos:** dar de baja a un alumno del curso ([#204](https://github.com/bmontenegrom/Quantify/issues/204)) ([41bc882](https://github.com/bmontenegrom/Quantify/commit/41bc882bef097c63dde1c240918decbb2b931358))
* **cursos:** duplicar curso ([#206](https://github.com/bmontenegrom/Quantify/issues/206)) ([cf028b7](https://github.com/bmontenegrom/Quantify/commit/cf028b7856b63bbf6c809d95641d813c5ac0ab15))
* **entregas:** mover informes de grupo o subgrupo ([#200](https://github.com/bmontenegrom/Quantify/issues/200)) ([88792c7](https://github.com/bmontenegrom/Quantify/commit/88792c748e5518965693f7fd918498f7708abae5))
* **grupos:** asignación de estudiantes a subgrupos ([#199](https://github.com/bmontenegrom/Quantify/issues/199)) ([4ea9871](https://github.com/bmontenegrom/Quantify/commit/4ea98716d35e7c1df2c7021f8c7b751426128456))
* **grupos:** nombre opcional del subgrupo ([#198](https://github.com/bmontenegrom/Quantify/issues/198)) ([bf8897d](https://github.com/bmontenegrom/Quantify/commit/bf8897d33aef0a34225d155fa0e4820c495f5bef))
* **incertidumbres:** grados de libertad efectivos ([#209](https://github.com/bmontenegrom/Quantify/issues/209)) ([97cb27e](https://github.com/bmontenegrom/Quantify/commit/97cb27e6946f70857b198fa4444e0062f26c334f))
* **incertidumbres:** k configurable por práctica ([#208](https://github.com/bmontenegrom/Quantify/issues/208)) ([c4b5b2f](https://github.com/bmontenegrom/Quantify/commit/c4b5b2f93111b0e6bde9306db06455665eccad51))
* **incertidumbres:** t de Student ([#210](https://github.com/bmontenegrom/Quantify/issues/210)) ([51800ad](https://github.com/bmontenegrom/Quantify/commit/51800ad7f3945495e38a138fb53208cea22d89f6))
* **institutos:** cursos agrupados por instituto o cátedra ([#201](https://github.com/bmontenegrom/Quantify/issues/201)) ([f165994](https://github.com/bmontenegrom/Quantify/commit/f1659948cee7636bd0b109a0f79f087a01084a73))
* **regresion:** regresión ponderada ([#213](https://github.com/bmontenegrom/Quantify/issues/213)) ([81c42fd](https://github.com/bmontenegrom/Quantify/commit/81c42fd0ecd559d833e668ce4de10bba2fbc02c4))
* **resultados:** expresión del resultado por curso ([#207](https://github.com/bmontenegrom/Quantify/issues/207)) ([fefb155](https://github.com/bmontenegrom/Quantify/commit/fefb155692ed16fd47938da020c6953b1d13dea6))
* **usuarios:** importar inscriptos desde el ODS de bedelía ([#202](https://github.com/bmontenegrom/Quantify/issues/202)) ([b4c3a85](https://github.com/bmontenegrom/Quantify/commit/b4c3a855fa3bb6b39f780116924ae29583167428))
* **usuarios:** personal docente por curso con administración por curso ([#195](https://github.com/bmontenegrom/Quantify/issues/195)) ([f1bf219](https://github.com/bmontenegrom/Quantify/commit/f1bf21928d44844acee6526fc63a805a9ee40f7b))


### Correcciones

* **practicas:** el estudiante solo ve prácticas de sus cursos ([#203](https://github.com/bmontenegrom/Quantify/issues/203)) ([70704c3](https://github.com/bmontenegrom/Quantify/commit/70704c31af7d975178c07e9affdf24cf3454f5a0))
* U de la regresión y grupo por defecto ([#194](https://github.com/bmontenegrom/Quantify/issues/194)) ([b34ff2f](https://github.com/bmontenegrom/Quantify/commit/b34ff2f60946e8078b49a4d594335f4dde7cf2b8))


### Refactors

* **grupos:** de mesas a subgrupos ([#196](https://github.com/bmontenegrom/Quantify/issues/196)) ([89b6a90](https://github.com/bmontenegrom/Quantify/commit/89b6a9087f49ab43327b8ab20341279741130b6b))

## [0.9.1](https://github.com/bmontenegrom/Quantify/compare/v0.9.0...v0.9.1) (2026-12-01)


### Correcciones

* **deps:** actualizar dependencias con avisos de RustSec ([#180](https://github.com/bmontenegrom/Quantify/issues/180)) ([1e27c88](https://github.com/bmontenegrom/Quantify/commit/1e27c882cc435e1f795e1b3db521b49355fdcff0))
* **entregas:** invitaciones en la transacción y mesa asignada del estudiante ([#189](https://github.com/bmontenegrom/Quantify/issues/189)) ([231d933](https://github.com/bmontenegrom/Quantify/commit/231d933b674ffa1cd5dc28fb684e3b835584e5d7))
* **frontend:** manejar promesas sin capturar y etiquetas de index.html ([#182](https://github.com/bmontenegrom/Quantify/issues/182)) ([6c69c83](https://github.com/bmontenegrom/Quantify/commit/6c69c83e2b1bf2650c6d075974e262f45faed6c1))
* **motor:** los avisos por determinación no tocan el nombre de los mensurandos ([#187](https://github.com/bmontenegrom/Quantify/issues/187)) ([83893ff](https://github.com/bmontenegrom/Quantify/commit/83893ff1f5b08f572145d319647184beeed0a43e))

## [0.9.0](https://github.com/bmontenegrom/Quantify/compare/v0.8.0...v0.9.0) (2026-11-28)


### Funcionalidades

* **editor:** catálogo de constantes (F10 química, 3/5) ([#161](https://github.com/bmontenegrom/Quantify/issues/161)) ([3f96bbf](https://github.com/bmontenegrom/Quantify/commit/3f96bbf8a3954139983533ab5a7c4de49057760f))
* **editor:** chequeo dimensional de fórmulas (F10 química, 4/5) ([#163](https://github.com/bmontenegrom/Quantify/issues/163)) ([c4f4a53](https://github.com/bmontenegrom/Quantify/commit/c4f4a53e6c0838004fa9ce8f74c66ef61cc1a8fd))
* **editor:** el docente ve si la unidad se reconoce (F10, 4/4) ([#158](https://github.com/bmontenegrom/Quantify/issues/158)) ([a43ebfe](https://github.com/bmontenegrom/Quantify/commit/a43ebfe813a22c6bd3c055c6f8a5f3ea327d790b))
* **formularios:** el alumno carga en la unidad que elija (F10, 3b/4) ([#157](https://github.com/bmontenegrom/Quantify/issues/157)) ([0d5c304](https://github.com/bmontenegrom/Quantify/commit/0d5c30469430169755d143bc41609c4a1260dfcd))
* **incertidumbres:** agregados con el método por réplica (U analítica 4b) ([#169](https://github.com/bmontenegrom/Quantify/issues/169)) ([5ff106e](https://github.com/bmontenegrom/Quantify/commit/5ff106ef2c57550e6260b228d3428a1057531636))
* **incertidumbres:** magnitudes compartidas dentro y fuera del ajuste (U analítica 5/5) ([#171](https://github.com/bmontenegrom/Quantify/issues/171)) ([93cf0b0](https://github.com/bmontenegrom/Quantify/commit/93cf0b0696af384759096bd3f8a0b02bbdb174aa))
* **incertidumbres:** U de las derivadas por punto (U analítica 1/5) ([#165](https://github.com/bmontenegrom/Quantify/issues/165)) ([e4e6b04](https://github.com/bmontenegrom/Quantify/commit/e4e6b04bec5a26a0a44fc0bddc107cb7f06ff7c3))
* **incertidumbres:** U de las intermedias por punto (U analítica 3/5) ([#167](https://github.com/bmontenegrom/Quantify/issues/167)) ([35213e8](https://github.com/bmontenegrom/Quantify/commit/35213e836d1c5835e65c0636bded76ca17b326ee))
* **incertidumbres:** U de los ejes del ajuste y derivadas por punto (U analítica 4/5) ([#168](https://github.com/bmontenegrom/Quantify/issues/168)) ([de2e018](https://github.com/bmontenegrom/Quantify/commit/de2e018634aa748d0f9341bb2fe116da5c1fac77))
* **incertidumbres:** U de los mensurandos agregados (U analítica 2/5) ([#166](https://github.com/bmontenegrom/Quantify/issues/166)) ([2638e2e](https://github.com/bmontenegrom/Quantify/commit/2638e2e8270fa607710c6a89366fa5111efb18c5))
* **magnitudes:** sinónimos de magnitud física (F10 química, 1/5) ([#159](https://github.com/bmontenegrom/Quantify/issues/159)) ([45dd0f8](https://github.com/bmontenegrom/Quantify/commit/45dd0f8b42c05aa7682a9107475a801c92c2abc5))
* **practicas:** dato de cátedra con valor fijo (F10 química, 2/5) ([#160](https://github.com/bmontenegrom/Quantify/issues/160)) ([e97ec9f](https://github.com/bmontenegrom/Quantify/commit/e97ec9f823b2c88405a3fef7f59dc5ce34656627))
* **practicas:** determinaciones en el motor (F9, 1/5) ([#146](https://github.com/bmontenegrom/Quantify/issues/146)) ([06b979a](https://github.com/bmontenegrom/Quantify/commit/06b979acdb12488a241693f8e954af257bb99ce5))
* **practicas:** el alumno carga determinaciones (F9, 2/5) ([#147](https://github.com/bmontenegrom/Quantify/issues/147)) ([e92d2a3](https://github.com/bmontenegrom/Quantify/commit/e92d2a3ca12ade4716db8dad36417fbb9070a5fe))
* **practicas:** el docente configura determinaciones (F9, 3a/5) ([#148](https://github.com/bmontenegrom/Quantify/issues/148)) ([73b8470](https://github.com/bmontenegrom/Quantify/commit/73b84706d5a697835f6b278b27b3fb48ed429864))
* **practicas:** el servidor resuelve partes y determinaciones (F9, 3b/5) ([#149](https://github.com/bmontenegrom/Quantify/issues/149)) ([9ef6def](https://github.com/bmontenegrom/Quantify/commit/9ef6def54833fe78cb610917c92ff8524c03cdb1))
* **practicas:** P1 e Hidrostática con determinaciones (F9, 4/5) ([#150](https://github.com/bmontenegrom/Quantify/issues/150)) ([c1115ba](https://github.com/bmontenegrom/Quantify/commit/c1115ba537a64e7a98f3a510293ae0685f37293e))
* **regresion:** interpolación inversa con la U de la recta (F10 química, 5/5) ([#164](https://github.com/bmontenegrom/Quantify/issues/164)) ([9ba5a41](https://github.com/bmontenegrom/Quantify/commit/9ba5a41490bec9d53cb15cd7f78c39166cbe410f))
* **unidades:** el motor interpreta unidades (F10, 1/4) ([#153](https://github.com/bmontenegrom/Quantify/issues/153)) ([ca23e97](https://github.com/bmontenegrom/Quantify/commit/ca23e97c6b274093cf4534305c3c202dbbc02c6b))


### Correcciones

* **incertidumbres:** el tipo B convierte la escala a la unidad de la magnitud (F10, 2/4) ([#154](https://github.com/bmontenegrom/Quantify/issues/154)) ([6e9f849](https://github.com/bmontenegrom/Quantify/commit/6e9f849f5b46255b0843bc5d1cebf39c6a12a71d))

## [0.8.0](https://github.com/bmontenegrom/Quantify/compare/v0.7.0...v0.8.0) (2026-11-22)


### Funcionalidades

* **practicas:** exportar e importar desde la UI (F8, 2/4) ([#139](https://github.com/bmontenegrom/Quantify/issues/139)) ([fd48c0a](https://github.com/bmontenegrom/Quantify/commit/fd48c0a4815602e66f92203a979d006b3dfb26cb))
* **practicas:** exportar e importar una práctica (F8, 1/4) ([#138](https://github.com/bmontenegrom/Quantify/issues/138)) ([93bed1d](https://github.com/bmontenegrom/Quantify/commit/93bed1dd8922cc5cda2d2dc73ad8c0c62872a7b9))
* **practicas:** plantillas en el repo (F8, 3/4) ([#140](https://github.com/bmontenegrom/Quantify/issues/140)) ([4928007](https://github.com/bmontenegrom/Quantify/commit/4928007d482cacaeb4fb105c4bad3887b453ebca))

## [0.7.0](https://github.com/bmontenegrom/Quantify/compare/v0.6.0...v0.7.0) (2026-11-22)


### Funcionalidades

* **practicas:** ayuda para escribir fórmulas (F7, 3/6) ([#127](https://github.com/bmontenegrom/Quantify/issues/127)) ([45708cb](https://github.com/bmontenegrom/Quantify/commit/45708cb7c9b5ec3ec8b7134178347972877c4492))
* **practicas:** modo guiado para crear prácticas (F7, 6/6) ([#133](https://github.com/bmontenegrom/Quantify/issues/133)) ([22e4954](https://github.com/bmontenegrom/Quantify/commit/22e4954ca184dc63f1c4741d9c3514c9a7ceb32b))
* **practicas:** orden completo y textos de ayuda (F7, 4/6) ([#128](https://github.com/bmontenegrom/Quantify/issues/128)) ([1bbbf94](https://github.com/bmontenegrom/Quantify/commit/1bbbf941687fda7087e3b753d5e4eeaaf3d7c415))
* **practicas:** problemas del borrador siempre a la vista (F7, 1/6) ([#125](https://github.com/bmontenegrom/Quantify/issues/125)) ([8626c10](https://github.com/bmontenegrom/Quantify/commit/8626c10bac8302482ff7eedb059b4456a86711f3))
* **practicas:** rellenar con datos de ejemplo (F7, 5/6) ([#132](https://github.com/bmontenegrom/Quantify/issues/132)) ([dcb72e8](https://github.com/bmontenegrom/Quantify/commit/dcb72e87b163189a68e98a0a551968c941d5d81a))
* **practicas:** rol de cada magnitud (F7, 2/6) ([#126](https://github.com/bmontenegrom/Quantify/issues/126)) ([ada983f](https://github.com/bmontenegrom/Quantify/commit/ada983f69ab7a4e022a0d2e462171b6987eba49d))


### Correcciones

* **formularios:** aviso de instrumento retirado, selector unificado y roles validados en backend ([#131](https://github.com/bmontenegrom/Quantify/issues/131)) ([d1b63e0](https://github.com/bmontenegrom/Quantify/commit/d1b63e0e62cc19443822b8ecc064f13837b8de66))
* **practicas:** las ediciones de una misma práctica se serializan con un lock por práctica ([#130](https://github.com/bmontenegrom/Quantify/issues/130)) ([5dc6b6c](https://github.com/bmontenegrom/Quantify/commit/5dc6b6c1d361a4012164dbbac7bdecb231aa8ae1))

## [0.6.0](https://github.com/bmontenegrom/Quantify/compare/v0.5.0...v0.6.0) (2026-11-12)


### Funcionalidades

* **practicas:** columnas en vivo desde la definición (F6, 4/4) ([#120](https://github.com/bmontenegrom/Quantify/issues/120)) ([b7c1f44](https://github.com/bmontenegrom/Quantify/commit/b7c1f444396c106ec585a1f2aaa9ab8f7d9e66ad))
* **practicas:** comparación medido vs teórico configurable (F6, 3/4) ([#119](https://github.com/bmontenegrom/Quantify/issues/119)) ([221b38d](https://github.com/bmontenegrom/Quantify/commit/221b38ddfb98ceb36f5637474b185b34e5404da1))
* **practicas:** rótulo y entrada de cada magnitud (F6, 2/4) ([#116](https://github.com/bmontenegrom/Quantify/issues/116)) ([6de84ff](https://github.com/bmontenegrom/Quantify/commit/6de84ff0c69e6e4fc4663382cb6ab03cbe3dfc38))
* **practicas:** símbolo a mostrar configurable (F6, 1/4) ([#115](https://github.com/bmontenegrom/Quantify/issues/115)) ([4b3c29d](https://github.com/bmontenegrom/Quantify/commit/4b3c29d55f866b6e0deb3532107487af931f6b0a))


### Correcciones

* **db:** sin datos de prueba en producción ni al reiniciar ([#113](https://github.com/bmontenegrom/Quantify/issues/113)) ([98d4cd7](https://github.com/bmontenegrom/Quantify/commit/98d4cd70886a7783dee4eb3fce7e06d0bfdd648d))
* **formularios:** el cronómetro vuelve con su estado al restaurar un borrador ([#117](https://github.com/bmontenegrom/Quantify/issues/117)) ([6b277aa](https://github.com/bmontenegrom/Quantify/commit/6b277aade15b75827a2e2fae250323de467c220e))
* **formularios:** un instrumento por grupo en las magnitudes por operador ([#118](https://github.com/bmontenegrom/Quantify/issues/118)) ([0e42c83](https://github.com/bmontenegrom/Quantify/commit/0e42c83ff59dfdbd1f8586c497de58ebdb45ecc9))

## [0.5.0](https://github.com/bmontenegrom/Quantify/compare/v0.4.0...v0.5.0) (2026-11-05)


### Funcionalidades

* **practicas:** cambios sin publicar en el admin (F5, 3/3) ([#109](https://github.com/bmontenegrom/Quantify/issues/109)) ([58583b7](https://github.com/bmontenegrom/Quantify/commit/58583b78976f089ea5d5ac19c92aa02a3d6e32d1))
* **practicas:** magnitudes retiradas en vez de borradas (F5, 2/3) ([#107](https://github.com/bmontenegrom/Quantify/issues/107)) ([f5ba825](https://github.com/bmontenegrom/Quantify/commit/f5ba825913d0be29adb09cd5e06b4df27d49f5a0))
* **practicas:** versiones publicadas y entregas atadas a su versión (F5, 1/3) ([#106](https://github.com/bmontenegrom/Quantify/issues/106)) ([ffdc846](https://github.com/bmontenegrom/Quantify/commit/ffdc846f9e750f5322266692348266c9557638d7))


### Correcciones

* **practicas:** las siembras de definiciones corren una sola vez ([#108](https://github.com/bmontenegrom/Quantify/issues/108)) ([dbfe44c](https://github.com/bmontenegrom/Quantify/commit/dbfe44c9f6e54e462b07e1df3fe354d9a6be6f2a))

## [0.4.0](https://github.com/bmontenegrom/Quantify/compare/v0.3.0...v0.4.0) (2026-11-04)


### Funcionalidades

* **analisis:** resultados que usan otros resultados (F4, 1/2) ([#100](https://github.com/bmontenegrom/Quantify/issues/100)) ([da0401f](https://github.com/bmontenegrom/Quantify/commit/da0401f07aa149dcf7d568320352aaa1929b448b))

## [0.3.0](https://github.com/bmontenegrom/Quantify/compare/v0.2.0...v0.3.0) (2026-11-03)


### Funcionalidades

* **analisis:** análisis por parte (F3, 1/3) ([#91](https://github.com/bmontenegrom/Quantify/issues/91)) ([b1b65fd](https://github.com/bmontenegrom/Quantify/commit/b1b65fdf39bb79e8b27ebf1c94db83b4452721f3))
* **practicas:** cada parte elige su análisis desde el admin (F3, 3/3) ([#94](https://github.com/bmontenegrom/Quantify/issues/94)) ([2264b3c](https://github.com/bmontenegrom/Quantify/commit/2264b3c4eb954ccfff427880cf6eaa0b039bae37))
* **practicas:** P3 unificada en dos partes (F3, 2/3) ([#92](https://github.com/bmontenegrom/Quantify/issues/92)) ([ff7ac56](https://github.com/bmontenegrom/Quantify/commit/ff7ac56392bf5998eec1b560663dcc514335af2f))
* **practicas:** partes y secciones del formulario en la base ([#89](https://github.com/bmontenegrom/Quantify/issues/89)) ([867d89c](https://github.com/bmontenegrom/Quantify/commit/867d89cd40c89ea48bc0f5f5f6245d802bbc0689))


### Correcciones

* **e2e:** mas espera para el server y el login, y el login se nombra en los fallos ([#95](https://github.com/bmontenegrom/Quantify/issues/95)) ([f6559b3](https://github.com/bmontenegrom/Quantify/commit/f6559b398e0b580c3afca4b6ca65ecd7ba2a21fb))
* **formularios:** el campo de ranura ocupa la columna del valor y no lo tapa la unidad ([#90](https://github.com/bmontenegrom/Quantify/issues/90)) ([b163b5b](https://github.com/bmontenegrom/Quantify/commit/b163b5b9fd99e25782cc216fbb0d1d3a06e4a540))

## [0.2.0](https://github.com/bmontenegrom/Quantify/compare/v0.1.1...v0.2.0) (2026-11-03)


### Funcionalidades

* **practicas:** crear, duplicar, publicar, archivar y borrar prácticas desde la UI ([#83](https://github.com/bmontenegrom/Quantify/issues/83)) ([f519d9b](https://github.com/bmontenegrom/Quantify/commit/f519d9babeb9b882d453d2af01b886e066bf8dce))

## [0.1.1](https://github.com/bmontenegrom/Quantify/compare/v0.1.0...v0.1.1) (2026-11-02)


### Correcciones

* **release:** release-please apunta a main y los tags quedan vX.Y.Z ([#79](https://github.com/bmontenegrom/Quantify/issues/79)) ([4d5b503](https://github.com/bmontenegrom/Quantify/commit/4d5b503e979b48c0b673ec29867b7302a7d659dd))
