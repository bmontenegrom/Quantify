import { test } from "node:test";
import assert from "node:assert/strict";

import {
  nuText,
  nuEffHtml,
  uLabel,
  definitionExpansion,
  analysisSections,
  determinationsFor,
  symbolPart,
  expandDeterminationResults,
  exampleMeasurements,
  practiceGuideSteps,
  guideStepOrNext,
  escapeHtml,
  subgroupLabel,
  inheritedReference,
  mergeDefinitions,
  referenceNumber,
  distribute,
  symbolHtml,
  setDisplaySymbols,
  inlineMathHtml,
  unitHtml,
  unitText,
  cssEscape,
  format,
  exactNumber,
  formatDate,
  groupBy,
  renderGroupType,
  scalePayload,
  canReview,
  studentCourses,
  studentGroups,
  studentGradebooks,
  studentTotals,
  availableCoursesForStudent,
  managesInstituteOf,
  importQuestion,
  importedText,
  availableCourseTeachers,
  availableGroupsForStudent,
  allStudents,
  studentAccounts,
  allGroups,
  analysisKindLabel,
  compatibleInstruments,
  measureText,
  regressionPlot,
  scatterPlot,
  compareResults,
  compareMeasuredVsTheoretical,
  hasCompatibilityTest,
  comparisonPairs,
  compareOptionGroups,
  draftMeasurementsByQuantity,
  prefillByQuantity,
  submissionMeasurements,
  draftInUnits,
  toDeclared,
  unitNow,
  withPreviousUnits,
  sameValue,
  unitChangeNote,
  draftedKeys,
  seriesStats,
  histogram,
  normalCurve,
  validateMeasurements,
  QUANTITY_ROLES,
  quantityRole,
  roleFlags,
  formatSymbolHtml,
  formulaScope,
  formulaHelpHtml,
  fileSizeText,
  practiceFilesHtml,
  submissionFilesHtml,
  courseExportUrl,
  dispositionFilename,
  whileDisabled,
} from "../static/lib.js";

function academicFixture() {
  return {
    courses: [
      {
        id: "c1",
        name: "Fisica",
        term: "2026",
        groups: [
          { id: "g1", name: "Grupo 1", members: [{ id: "s1" }] },
          { id: "g2", name: "Grupo 2", members: [{ id: "s2" }] },
        ],
        members: [{ id: "s1" }, { id: "s2" }],
      },
      {
        id: "c2",
        name: "Quimica",
        term: "2026",
        groups: [{ id: "g3", name: "Grupo 3", members: [] }],
        members: [{ id: "s2" }],
      },
    ],
    users: [
      { id: "s1", role: "estudiante" },
      { id: "d1", role: "docente" },
    ],
  };
}

function gradebooksFixture() {
  return [
    {
      course: { id: "c1" },
      students: [
        { student: { id: "s1" }, total_points: 8, total_possible: 10 },
        { student: { id: "s2" }, total_points: 5, total_possible: 10 },
      ],
    },
    {
      course: { id: "c2" },
      students: [{ student: { id: "s1" }, total_points: 3, total_possible: 5 }],
    },
  ];
}

test("distribute reparte a los sin subgrupo, en orden alfabético, al subgrupo con menos integrantes", () => {
  const members = ["Zoe", "Ana", "Beto", "Carla", "Dani"].map((name) => ({ id: name, display_name: name }));
  const current = { Zoe: 1, Ana: null, Beto: null, Carla: null, Dani: 2 };
  const moves = distribute(members, 3, (id) => current[id]);
  assert.deepEqual([...moves], [
    ["Ana", 3],
    ["Beto", 1],
    ["Carla", 2],
  ]);
  assert.equal(distribute(members, 0, (id) => current[id]).size, 0);
  assert.equal(distribute(members, 3, () => 1).size, 0);
});

test("subgroupLabel muestra el nombre si lo hay, escapado", () => {
  assert.equal(subgroupLabel(2, null), "Subgrupo 2");
  assert.equal(subgroupLabel(2, ""), "Subgrupo 2");
  assert.equal(subgroupLabel(2, "Los Ohmios"), "2 · Los Ohmios");
  assert.equal(subgroupLabel(3, "<b>A&B</b>"), "3 · &lt;b&gt;A&amp;B&lt;/b&gt;");
});

test("escapeHtml escapa todos los caracteres especiales", () => {
  assert.equal(escapeHtml("&"), "&amp;");
  assert.equal(escapeHtml("<"), "&lt;");
  assert.equal(escapeHtml(">"), "&gt;");
  assert.equal(escapeHtml('"'), "&quot;");
  assert.equal(escapeHtml("'"), "&#039;");
  assert.equal(
    escapeHtml(`<img src=x onerror="alert('x')">`),
    "&lt;img src=x onerror=&quot;alert(&#039;x&#039;)&quot;&gt;",
  );
  assert.equal(escapeHtml("sin especiales"), "sin especiales");
});

test("symbolHtml escapa HTML y convierte dígitos pegados a letras en subíndices", () => {
  assert.equal(symbolHtml("R1"), "R<sub>1</sub>");
  assert.equal(symbolHtml("C12"), "C<sub>12</sub>");
  assert.equal(symbolHtml("T_oc"), "T<sub>OC</sub>");
  assert.equal(symbolHtml("R_cap"), "R<sub>cap</sub>");
  assert.equal(symbolHtml("E_medio"), "E<sub>medio</sub>");
  assert.equal(symbolHtml("<R1>"), "&lt;R<sub>1</sub>&gt;");
});

test("symbolHtml muestra los nombres de letras griegas como la letra", () => {
  assert.equal(symbolHtml("rho_medio"), "ρ<sub>medio</sub>");
  assert.equal(symbolHtml("rho_f"), "ρ<sub>F</sub>");
  assert.equal(symbolHtml("gamma1"), "γ<sub>1</sub>");
  assert.equal(symbolHtml("mu_agua"), "μ<sub>agua</sub>");
  assert.equal(symbolHtml("tau_exp"), "τ<sub>exp</sub>");
  assert.equal(symbolHtml("mult"), "mult");
  assert.equal(symbolHtml("taux"), "taux");
  assert.equal(symbolHtml("rhoA_b"), "rhoA<sub>B</sub>");
});

test("symbolHtml no anida subíndices y inlineMathHtml usa la misma regla", () => {
  assert.equal(symbolHtml("R_load2"), "R<sub>load2</sub>");
  assert.equal(symbolHtml("crud_test_qty"), "crud<sub>test,qty</sub>");
  assert.equal(symbolHtml("f_res_exp"), "f<sub>res,exp</sub>");
  assert.equal(symbolHtml("m1_2"), "m<sub>1,2</sub>");
  assert.equal(symbolHtml("R1_load"), "R<sub>1,load</sub>");
  assert.equal(symbolHtml("v_máx"), "v<sub>máx</sub>");
  assert.equal(inlineMathHtml("T_ñu"), "T<sub>ÑU</sub>");
  assert.equal(inlineMathHtml("ver tabla_índice"), "ver tabla_índice");
  assert.equal(inlineMathHtml("ver tabla_resumen"), "ver tabla_resumen");
  assert.equal(inlineMathHtml("Tiempo T_oc"), "Tiempo T<sub>OC</sub>");
});

test("symbolHtml usa el símbolo a mostrar de la definición cargada", () => {
  setDisplaySymbols({
    tmedio: "t_1/2",
    Vg_s: "V_G",
    VR1_s_t: "VR1",
    I_p: "I",
    VRpp: "V_R_PP",
    VR_teo: "V_R_teo",
    phiR_teo: "phi_R_teo",
    trampa: "<b>",
  });
  try {
    assert.equal(symbolHtml("tmedio"), "t<sub>1/2</sub>");
    assert.equal(symbolHtml("Vg_s"), "V<sub>G</sub>");
    assert.equal(symbolHtml("VR1_s_t"), "VR<sub>1</sub>");
    assert.equal(symbolHtml("I_p"), "I");
    assert.equal(symbolHtml("VRpp"), "V<sub>R,PP</sub>");
    assert.equal(symbolHtml("VR_teo"), "V<sub>R,teo</sub>");
    assert.equal(symbolHtml("phiR_teo"), "φ<sub>R,teo</sub>");
    assert.equal(symbolHtml("trampa"), "&lt;b&gt;");
    assert.equal(symbolHtml("f_res_exp"), "f<sub>res,exp</sub>");
  } finally {
    setDisplaySymbols(null);
  }
  assert.equal(symbolHtml("tmedio"), "tmedio");
  assert.equal(symbolHtml("Vg_s"), "Vg<sub>S</sub>");
});

test("inlineMathHtml y unitHtml formatean subíndices y superíndices visibles", () => {
  assert.equal(inlineMathHtml("Resistencia R3"), "Resistencia R<sub>3</sub>");
  assert.equal(inlineMathHtml("Tiempo t1/2 y T_oc"), "Tiempo t<sub>1/2</sub> y T<sub>OC</sub>");
  assert.equal(unitHtml("m3"), "m<sup>3</sup>");
  assert.equal(unitHtml("kg/m3"), "kg/m<sup>3</sup>");
  assert.equal(unitHtml("m/s2"), "m/s<sup>2</sup>");
  assert.equal(unitHtml("R^2"), "R<sup>2</sup>");
  assert.equal(unitText("cm3"), "cm³");
  assert.equal(unitText("kg/m3"), "kg/m³");
  assert.equal(unitText("m.s-2"), "m.s⁻²");
  assert.equal(unitText("mol/L"), "mol/L");
});

test("cssEscape cae al escape de comillas sin window (Node)", () => {
  assert.equal(cssEscape('a"b'), 'a\\"b');
  assert.equal(cssEscape("simple"), "simple");
});

test("format usa locale es-UY con 5 cifras significativas y sin separador de miles", () => {
  assert.equal(format(1234.5678), "1234,6");
  assert.equal(format(0), "0");
  assert.equal(format(0.000123456), "0,00012346");
});

test("formatDate formatea fecha y hora cortas en es-UY", () => {
  const result = formatDate("2026-05-29T15:30:00Z");
  assert.match(result, /\d{1,2}\/\d{1,2}\/\d{2}/);
  assert.match(result, /\d{1,2}:\d{2}/);
});

test("groupBy agrupa por clave y manda las nulas a '-'", () => {
  const items = [
    { course: "Fis", name: "a" },
    { course: "Fis", name: "b" },
    { course: "Qui", name: "c" },
    { course: null, name: "d" },
  ];
  const grouped = groupBy(items, (item) => item.course);
  assert.deepEqual(Object.keys(grouped).sort(), ["-", "Fis", "Qui"]);
  assert.equal(grouped.Fis.length, 2);
  assert.equal(grouped["-"][0].name, "d");
  assert.deepEqual(groupBy([], (x) => x), {});
});

test("renderGroupType traduce el tipo de grupo", () => {
  assert.equal(renderGroupType("recuperacion"), "Recuperacion");
  assert.equal(renderGroupType("regular"), "Regular");
  assert.equal(renderGroupType(undefined), "Regular");
});

test("scalePayload convierte vacíos a null y step a número", () => {
  const raw = {
    label: "200 uA",
    unit: "A",
    b_model: "fabricante",
    step: "0.0000001",
    full_scale: "0.0002",
    appreciation: "",
    spec_pct_reading: "1",
    spec_step_coeff: "5",
    spec_fixed: "",
    internal_res: "1002",
    internal_res_u: "",
    u_cal_pct: "3",
    u_cal_fixed: "",
  };
  const payload = scalePayload(raw);
  assert.equal(payload.label, "200 uA");
  assert.equal(payload.b_model, "fabricante");
  assert.equal(payload.step, 1e-7);
  assert.equal(payload.full_scale, 0.0002);
  assert.equal(payload.appreciation, null);
  assert.equal(payload.spec_pct_reading, 1);
  assert.equal(payload.spec_step_coeff, 5);
  assert.equal(payload.spec_fixed, null);
  assert.equal(payload.internal_res, 1002);
  assert.equal(payload.internal_res_u, null);
  assert.equal(payload.u_cal_pct, 3);
  assert.equal(payload.u_cal_fixed, null);
});

test("canReview es true solo para docente/admin", () => {
  assert.equal(canReview({ role: "docente" }), true);
  assert.equal(canReview({ role: "admin" }), true);
  assert.equal(canReview({ role: "estudiante" }), false);
  assert.equal(canReview(null), false);
  assert.equal(canReview(undefined), false);
});

test("studentCourses devuelve los cursos donde el estudiante es miembro", () => {
  const academic = academicFixture();
  assert.deepEqual(
    studentCourses(academic, "s1").map((c) => c.id),
    ["c1"],
  );
  assert.deepEqual(
    studentCourses(academic, "s2").map((c) => c.id).sort(),
    ["c1", "c2"],
  );
  assert.deepEqual(studentCourses(academic, "nadie"), []);
});

test("studentGroups devuelve los grupos del estudiante con datos del curso", () => {
  const academic = academicFixture();
  const groups = studentGroups(academic, "s1");
  assert.equal(groups.length, 1);
  assert.equal(groups[0].id, "g1");
  assert.equal(groups[0].courseName, "Fisica");
  assert.equal(groups[0].courseTerm, "2026");
});

test("availableCoursesForStudent ofrece los cursos que administro y no tiene", () => {
  const academic = academicFixture();
  academic.courses.forEach((course) => (course.can_manage = true));
  assert.deepEqual(
    availableCoursesForStudent(academic, "s1").map((c) => c.id),
    ["c2"],
  );
  assert.deepEqual(availableCoursesForStudent(academic, "s2"), []);
  academic.courses.find((course) => course.id === "c2").can_manage = false;
  assert.deepEqual(availableCoursesForStudent(academic, "s1"), []);
});

test("availableGroupsForStudent ofrece grupos no asignados dentro de sus cursos", () => {
  const academic = academicFixture();
  assert.deepEqual(
    availableGroupsForStudent(academic, "s1").map((g) => g.id),
    ["g2"],
  );
  academic.courses[0].active = false;
  assert.deepEqual(availableGroupsForStudent(academic, "s1"), []);
});

test("studentGradebooks proyecta solo las libretas con resumen del estudiante", () => {
  const gradebooks = gradebooksFixture();
  const books = studentGradebooks(gradebooks, "s1");
  assert.deepEqual(books.map((b) => b.course.id), ["c1", "c2"]);
  assert.deepEqual(studentGradebooks(gradebooks, "s2").map((b) => b.course.id), ["c1"]);
});

test("studentTotals suma sobre todas las libretas, o null sin notas", () => {
  const gradebooks = gradebooksFixture();
  assert.deepEqual(studentTotals(gradebooks, "s1"), { points: 11, possible: 15 });
  assert.deepEqual(studentTotals(gradebooks, "s2"), { points: 5, possible: 10 });
  assert.equal(studentTotals(gradebooks, "sin-notas"), null);
});

test("allStudents usa academic.students si viene, si no filtra users por rol", () => {
  assert.deepEqual(allStudents(academicFixture()).map((u) => u.id), ["s1"]);
  const withStudents = { students: [{ id: "x" }, { id: "y" }], users: [] };
  assert.deepEqual(allStudents(withStudents).map((u) => u.id), ["x", "y"]);
});

test("studentAccounts deja afuera a las cuentas docentes del directorio", () => {
  const students = [{ id: "x", role: "estudiante" }, { id: "y", role: "docente" }];
  assert.deepEqual(studentAccounts({ students }).map((u) => u.id), ["x"]);
  assert.deepEqual(studentAccounts(undefined), []);
});

test("allGroups aplana todos los grupos anotando el curso", () => {
  const groups = allGroups(academicFixture());
  assert.deepEqual(groups.map((g) => g.id).sort(), ["g1", "g2", "g3"]);
  const g3 = groups.find((g) => g.id === "g3");
  assert.equal(g3.courseId, "c2");
  assert.equal(g3.courseName, "Quimica");
});

test("analysisKindLabel devuelve etiqueta legible o 'Sin definir'", () => {
  assert.equal(analysisKindLabel("estadistico"), "Estadístico");
  assert.equal(analysisKindLabel("regresion_lineal"), "Regresión lineal");
  assert.equal(analysisKindLabel("curva"), "Curva (sin ajuste)");
  assert.equal(analysisKindLabel("relajacion_exponencial"), "Sin definir");
  assert.equal(analysisKindLabel(null), "Sin definir");
  assert.equal(analysisKindLabel(undefined), "Sin definir");
  assert.equal(analysisKindLabel("desconocido"), "Sin definir");
});

test("compatibleInstruments filtra estrictamente por magnitud (sin fallback)", () => {
  const instruments = [
    { id: "i1", quantity: "longitud" },
    { id: "i2", quantity: "longitud" },
    { id: "i3", quantity: "masa" },
  ];
  assert.deepEqual(
    compatibleInstruments(instruments, "longitud").map((i) => i.id),
    ["i1", "i2"],
  );
  assert.equal(compatibleInstruments(instruments, "tiempo").length, 0);
  assert.equal(compatibleInstruments(instruments, null).length, 3);
  assert.deepEqual(compatibleInstruments(undefined, "longitud"), []);
});

test("measureText formatea 'valor ± U' y omite U inválida", () => {
  assert.equal(measureText(50, 5), "50 ± 5");
  assert.equal(measureText(1234.5, 0), "1234,5");
  assert.equal(measureText(10, null), "10");
  assert.equal(measureText(10, NaN), "10");
  assert.equal(measureText(10, -1), "10");
});

test("regressionPlot escala puntos y recta al lienzo (recta conocida)", () => {
  const plot = regressionPlot([[0, 1], [1, 3], [2, 5]], 2, 1);
  assert.deepEqual(plot.bounds, { minX: 0, maxX: 2, minY: 1, maxY: 5 });
  assert.deepEqual(plot.scatter, [
    { cx: 32, cy: 188 },
    { cx: 160, cy: 110 },
    { cx: 288, cy: 32 },
  ]);
  assert.deepEqual(plot.line, { x1: 32, y1: 188, x2: 288, y2: 32 });
});

test("regressionPlot extiende el rango Y para incluir la recta", () => {
  const plot = regressionPlot([[0, 0], [1, 0]], 5, 0);
  assert.equal(plot.bounds.minY, 0);
  assert.equal(plot.bounds.maxY, 5);
  assert.deepEqual(plot.line, { x1: 32, y1: 188, x2: 288, y2: 32 });
});

test("regressionPlot amplía el rango para las barras, hasta la mitad del rango de los datos", () => {
  const plot = regressionPlot([[0, 1], [1, 3], [2, 5]], 2, 1, { uPoints: [[0.5, 0], [0, 1], [null, 100]] });
  assert.deepEqual(plot.bounds, { minX: -0.5, maxX: 2, minY: -1, maxY: 7 });
  const [first, mid, last] = plot.scatter;
  assert.deepEqual(first.ex, { ends: [32, first.cx + (first.cx - 32)], clipped: [false, false] });
  assert.equal(first.ey, undefined);
  assert.equal(mid.ex, undefined);
  assert.ok(mid.ey.ends[0] > mid.cy && mid.ey.ends[1] < mid.cy);
  assert.deepEqual(mid.ey.clipped, [false, false]);
  assert.deepEqual(last.ey, { ends: [188, 32], clipped: [true, true] });
  assert.equal(last.noU, true);
  assert.equal(first.noU, undefined);
  assert.equal(plot.line.x1, first.cx);
});

test("regressionPlot devuelve null con <2 puntos o rango nulo", () => {
  assert.equal(regressionPlot([], 1, 0), null);
  assert.equal(regressionPlot([[1, 2]], 1, 0), null);
  assert.equal(regressionPlot([[1, 2], [1, 4]], 0, 1), null);
  assert.equal(regressionPlot([[0, 3], [2, 3]], 0, 3), null);
});

test("scatterPlot proyecta puntos sin recta (no expone línea)", () => {
  const plot = scatterPlot([[0, 1], [1, 3], [2, 5]]);
  assert.equal(plot.scatter.length, 3);
  assert.equal(plot.line, undefined);
  assert.equal(plot.xLog, false);
  assert.ok(plot.scatter[0].cx < plot.scatter[2].cx);
  assert.ok(plot.scatter[0].cy > plot.scatter[2].cy);
});

test("scatterPlot con xLog escala el eje x logarítmicamente", () => {
  const plot = scatterPlot([[1, 5], [10, 6], [100, 7]], { xLog: true });
  assert.equal(plot.xLog, true);
  const d1 = plot.scatter[1].cx - plot.scatter[0].cx;
  const d2 = plot.scatter[2].cx - plot.scatter[1].cx;
  assert.ok(Math.abs(d1 - d2) < 1e-9);
});

test("scatterPlot devuelve null con <2 puntos, rango nulo o x≤0 en log", () => {
  assert.equal(scatterPlot([]), null);
  assert.equal(scatterPlot([[1, 2]]), null);
  assert.equal(scatterPlot([[1, 2], [1, 4]]), null);
  assert.equal(scatterPlot([[0, 2], [10, 4]], { xLog: true }), null);
});

test("compareResults empareja por símbolo y calcula Δ abs y %", () => {
  const auto = [{ symbol: "Q", name: "Area", unit: "mm2", value: 70, u_expanded: 2 }];
  const student = [{ symbol: "Q", value: 73.5, u_expanded: 2.2 }];
  const [row] = compareResults(auto, student);
  assert.deepEqual(row.auto, { value: 70, u: 2 });
  assert.deepEqual(row.student, { value: 73.5, u: 2.2 });
  assert.ok(Math.abs(row.dValue - 3.5) < 1e-9);
  assert.ok(Math.abs(row.dValuePct - 5) < 1e-9);
  assert.ok(Math.abs(row.dU - 0.2) < 1e-9);
  assert.ok(Math.abs(row.dUPct - 10) < 1e-9);
});

test("compareResults marca null cuando el alumno no cargó el mensurando", () => {
  const auto = [{ symbol: "Q", name: "Area", unit: "mm2", value: 70, u_expanded: 2 }];
  const [row] = compareResults(auto, []);
  assert.equal(row.student, null);
  assert.equal(row.dValue, null);
  assert.equal(row.dValuePct, null);
  assert.equal(row.dU, null);
  assert.equal(row.dUPct, null);
});

test("compareResults: % null si el automático es 0; Δ U null si falta una U", () => {
  const auto = [
    { symbol: "Z", name: "Cero", unit: "u", value: 0, u_expanded: 0 },
    { symbol: "W", name: "SinU", unit: "u", value: 10, u_expanded: 1 },
  ];
  const student = [
    { symbol: "Z", value: 5, u_expanded: 1 },
    { symbol: "W", value: 12, u_expanded: null },
  ];
  const rows = compareResults(auto, student);
  assert.ok(Math.abs(rows[0].dValue - 5) < 1e-9);
  assert.equal(rows[0].dValuePct, null);
  assert.equal(rows[0].dUPct, null);
  assert.ok(Math.abs(rows[1].dValue - 2) < 1e-9);
  assert.equal(rows[1].dU, null);
  assert.equal(rows[1].dUPct, null);
});

test("compareResults: verdict pass/fail según tolerancia", () => {
  const auto = [{ symbol: "Q", name: "Area", unit: "mm2", value: 100, u_expanded: 2 }];
  const student = [{ symbol: "Q", value: 104, u_expanded: 2 }];
  const [noTol] = compareResults(auto, student);
  assert.equal(noTol.verdict, null);
  const [pass] = compareResults(auto, student, { Q: 5 });
  assert.equal(pass.verdict, "pass");
  const [fail] = compareResults(auto, student, { Q: 3 });
  assert.equal(fail.verdict, "fail");
});

test("compareResults: verdictU pasa, falla o queda sin tolerancia de U", () => {
  const auto = [{ symbol: "Q", name: "Area", unit: "mm2", value: 100, u_expanded: 2 }];
  const student = [{ symbol: "Q", value: 104, u_expanded: 2.15 }];
  assert.equal(compareResults(auto, student).at(0).verdictU, null);
  assert.equal(compareResults(auto, student, {}, { Q: 10 }).at(0).verdictU, "pass");
  assert.equal(compareResults(auto, student, {}, { Q: 5 }).at(0).verdictU, "fail");
  assert.equal(compareResults(auto, [{ symbol: "Q", value: 104 }], {}, { Q: 5 }).at(0).verdictU, null);
  assert.equal(compareResults([{ ...auto[0], has_uncertainty: false }], student, {}, { Q: 10 }).at(0).verdictU, null);
});

test("compareMeasuredVsTheoretical toma la prueba por símbolo teórico y sufijo", () => {
  const quantities = [{ symbol: "X", name: "X", unit: "u", result: { mean: 2, u_expanded: 0.1 } }];
  const derived = [{ symbol: "X_t", name: "X", unit: "u", value: 2.1, u_expanded: 0.1 }];
  const pairs = new Map([["X_t", { with: "X", factor: 1 }]]);
  const c = { statistic: 1, critical: 2, tails: "dos", alpha: 5, compatible: true, with: "X" };
  assert.equal(compareMeasuredVsTheoretical(quantities, derived, pairs).at(0).compatibility, null);
  assert.equal(compareMeasuredVsTheoretical(quantities, derived, pairs, { X_t: c }).at(0).compatibility, c);
  assert.equal(compareMeasuredVsTheoretical(quantities, derived, pairs, { "X_t#2": c }, "#2").at(0).compatibility, c);
  assert.equal(compareMeasuredVsTheoretical(quantities, derived, pairs, { X_t: c }, "#2").at(0).compatibility, null);
  assert.equal(compareMeasuredVsTheoretical(quantities, derived, pairs, { X_t: { ...c, with: "Y" } }).at(0).compatibility, null);
  assert.equal(compareMeasuredVsTheoretical(quantities, derived, pairs, { X_t: { ...c, with: undefined } }).at(0).compatibility, null);
});

const M = [{ label: "m", factor: 1, offset: 0 }, { label: "cm", factor: 0.01, offset: 0 }];
const CM = [{ label: "cm", factor: 1, offset: 0 }, { label: "m", factor: 100, offset: 0 }];
const CELSIUS = [{ label: "°C", factor: 1, offset: 0 }, { label: "K", factor: 1, offset: -273.15 }];
const KELVIN = [{ label: "K", factor: 1, offset: 0 }, { label: "°C", factor: 1, offset: 273.15 }];

test("unitNow: la unidad anterior dentro de la lista actual, con su conversión", () => {
  assert.deepEqual(unitNow(M, CM), { label: "m", factor: 100, offset: 0, index: 1 });
  assert.equal(unitNow(M, CM, "cm").index, 0);
  assert.equal(unitNow(CELSIUS, KELVIN).offset, 273.15);
  assert.equal(unitNow(CELSIUS, KELVIN, "K").index, 0);
});

test("unitNow: la misma unidad con otro nombre no cambia nada", () => {
  assert.equal(unitNow([{ label: "m^2", factor: 1, offset: 0 }], [{ label: "m²", factor: 1, offset: 0 }]).index, 0);
  const dm3 = [{ label: "dm³", factor: 1, offset: 0 }, { label: "mL", factor: 0.001, offset: 0 }];
  const liter = [{ label: "L", factor: 1, offset: 0 }, { label: "mL", factor: 0.001 * (1 + 1e-12), offset: 0 }];
  assert.equal(unitNow(dm3, liter).index, 0);
  const ml = [{ label: "mL", factor: 1, offset: 0 }, { label: "L", factor: 1000, offset: 0 }];
  assert.equal(unitNow(dm3, ml).index, 1);
});

test("unitNow: la misma unidad con otro separador no cambia nada", () => {
  const list = (...labels) => labels.map((label, i) => ({ label, factor: i ? 0.001 : 1, offset: 0 }));
  for (const other of ["Pa·s", "Pa*s", "Pa s", "Pa . s", "Pa⋅s", "Pa∙s", "Pa•s", "Pa×s"]) {
    assert.equal(unitNow(list("Pa.s"), list(other))?.index, 0, other);
    assert.equal(unitNow(list(other), list("Pa.s"))?.index, 0, other);
  }
  assert.equal(unitNow(list("kg.m/s2"), list("kg·m / s²"))?.index, 0);
  assert.equal(unitNow(list("Pa.s", "mPa.s"), list("Pa·s", "mPa·s"), "mPa.s")?.index, 1);
  assert.equal(unitNow(list("Pa.s"), list("Pa/s")), null);
  assert.equal(unitNow(list("m.s"), list("ms")), null);
  const now = list("Pa·s", "mPa·s");
  assert.deepEqual(withPreviousUnits({ inputUnits: { a: list("Pa.s", "mPa.s") }, units: { "a|v|0": "mPa.s" } }, "a", now), now);
});

test("unitNow: la misma unidad con caracteres parecidos no cambia nada", () => {
  const list = (label) => [{ label, factor: 1, offset: 0 }];
  const same = [
    ["\u00baC", "\u00b0C"], ["\u00b0 C", "\u00b0C"], ["\u00ba  C", "\u00b0C"],
    ["\u03bcPa.s", "\u00b5Pa.s"], ["\u2126", "\u03a9"], ["%m/v", "% m/v"],
    ["m\u22122", "m-2"], ["m\u207b2", "m^-2"], ["m\u207b\u00b2", "m\u22122"], ["Pa\u00a0s", "Pa.s"],
  ];
  for (const [a, b] of same) {
    assert.equal(unitNow(list(a), list(b))?.index, 0, `${a} → ${b}`);
    assert.equal(unitNow(list(b), list(a))?.index, 0, `${b} → ${a}`);
  }
  for (const [a, b] of [["% m/v", "% m/m"], ["\u00b0", "\u00b0C"], ["m2", "m-2"], ["\u00b5m", "mm"]]) {
    assert.equal(unitNow(list(a), list(b)), null, `${a} → ${b}`);
  }
});

test("unitNow: null si la unidad anterior no se ofrece", () => {
  assert.equal(unitNow(M, [{ label: "kg", factor: 1, offset: 0 }, { label: "g", factor: 0.001, offset: 0 }]), null);
  assert.equal(unitNow(M, CM, "kg"), null);
  assert.equal(unitNow(undefined, CM), null);
  assert.equal(unitNow(M, undefined), null);
});

test("toDeclared: el desplazamiento va en el valor y no en la incertidumbre", () => {
  assert.equal(toDeclared(0.07, { factor: 100, offset: 0 }), 7);
  assert.equal(toDeclared(20, { factor: 1, offset: 273.15 }), 293.15);
  assert.equal(toDeclared(0.5, { factor: 1, offset: 273.15 }, { uncertainty: true }), 0.5);
});

test("draftInUnits: pasa lo escrito y el valor por defecto a la unidad declarada actual", () => {
  const draft = {
    inputUnits: { a: M, t: CELSIUS, w: M, y: M },
    measurements: [
      { quantity_id: "a", values: [0.12, null], point_replicas: [[0.1, null]], operator_replicas: [[0.2], []], given_u: 0.01, default_value: 5 },
      { quantity_id: "t", values: [20], given_u: 0.5, default_value: null },
      { quantity_id: "w", values: [3], given_u: null, default_value: 3 },
    ],
    finalResults: [{ symbol: "y", value: null, u_expanded: 0.01 }],
  };
  const kg = [{ label: "kg", factor: 1, offset: 0 }];
  const { measurements: [a, t, w], finalResults } = draftInUnits(draft, { a: CM, t: KELVIN, w: kg, y: CM });
  assert.deepEqual([a.values, a.point_replicas, a.operator_replicas, a.given_u, a.default_value], [[12, null], [[10, null]], [[20], []], 1, 500]);
  assert.deepEqual(a.before, { default_value: 5, units: M });
  assert.deepEqual([a.lost, t.lost, w.lost], [undefined, undefined, M]);
  assert.deepEqual([t.values, t.given_u, t.default_value], [[293.15], 0.5, null]);
  assert.deepEqual([w.values, w.default_value], [[3], 3]);
  assert.deepEqual(finalResults, [{ symbol: "y", value: null, u_expanded: 1 }]);
  const old = { measurements: [], units: { "a|v|0": 1 } };
  assert.equal(draftInUnits(old, { a: CM }), old);
  assert.equal(draftInUnits(null, {}), null);
});

test("draftInUnits: marca los resultados cuya unidad anterior no tiene conversión, también por punto", () => {
  const inputUnits = { G: [M[0]], t: [CELSIUS[0]], "y#1": M };
  const finalResults = ["G#0", "t", "y#1"].map((symbol) => ({ symbol, value: 2, u_expanded: null }));
  const now = { G: [CM[0]], t: [KELVIN[0]], "y#1": CM };
  const lost = draftInUnits({ inputUnits, measurements: [], finalResults }, now).finalResults;
  assert.deepEqual(lost.map((r) => [r.value, r.lost]), [[2, inputUnits.G], [2, inputUnits.t], [200, undefined]]);
  const same = draftInUnits({ inputUnits, measurements: [], finalResults }, inputUnits).finalResults;
  assert.ok(same.every((r) => !r.lost && r.value === 2));
});

test("withPreviousUnits: suma la unidad anterior que se puede convertir y no se ofrece", () => {
  const DM = [{ label: "dm", factor: 1, offset: 0 }, { label: "m", factor: 10, offset: 0 }, { label: "µm", factor: 1e-5, offset: 0 }];
  const withDm = withPreviousUnits({ inputUnits: { a: DM } }, "a", CM);
  assert.deepEqual(withDm, [...CM, { label: "dm", factor: 10, offset: 0 }]);
  assert.deepEqual(withPreviousUnits({ inputUnits: { a: withDm }, units: { "a|v|0": "dm", "ab|v|0": "µm" } }, "a", CM), withDm);
  assert.deepEqual(withPreviousUnits({ inputUnits: { a: withDm } }, "a", CM), CM);
  const picked = withPreviousUnits({ inputUnits: { a: DM }, units: { "a|v|0": "µm" } }, "a", CM);
  assert.deepEqual(picked.map((u) => u.label), ["cm", "m", "dm", "µm"]);
  const kg = [{ label: "kg", factor: 1, offset: 0 }];
  assert.deepEqual(withPreviousUnits({ inputUnits: { a: DM } }, "a", kg), kg);
  assert.equal(withPreviousUnits(null, "a", CM), CM);
});

test("sameValue compara por valor físico", () => {
  assert.equal(sameValue(5, M, 500, CM), true);
  assert.equal(sameValue(5, M, 5, CM), false);
  assert.equal(sameValue(5, M, 5, [{ label: "kg", factor: 1, offset: 0 }]), false);
  assert.equal(sameValue(20, CELSIUS, 293.15, KELVIN), true);
  assert.equal(sameValue(null, M, null, CM), true);
  assert.equal(sameValue(5, M, null, CM), false);
});

test("unitChangeNote dice qué cambió y lo que había escrito el alumno", () => {
  const note = { from: "m", unit: "m", values: [0.7], u: null };
  assert.equal(unitChangeNote(note, "kg"), "Tu docente cambió la unidad de m a kg. Habías escrito 0,7 m.");
  assert.equal(unitChangeNote({ ...note, from: "", unit: "" }, "kg"), "Tu docente cambió la unidad: antes no tenía y ahora es kg. Habías escrito 0,7.");
  assert.equal(unitChangeNote(note, ""), "Tu docente quitó la unidad. Habías escrito 0,7 m.");
  assert.equal(unitChangeNote({ ...note, values: [0.7, 0.8, 0.9] }, ""), "Tu docente quitó la unidad. Habías escrito 0,7; 0,8 y 0,9 m.");
  assert.equal(unitChangeNote({ ...note, u: 0.1 }, ""), "Tu docente quitó la unidad. Habías escrito 0,7 ± 0,1 m.");
  assert.equal(unitChangeNote({ ...note, values: [], u: 0.1 }, ""), "Tu docente quitó la unidad. Habías escrito ± 0,1 m.");
  assert.equal(unitChangeNote({ ...note, from: "m^2", unit: "cm2" }, "kg", "Largo"), "Largo: tu docente cambió la unidad de m² a kg. Habías escrito 0,7 cm².");
  assert.equal(unitChangeNote(note, "m"), "Habías escrito 0,7 m.");
  assert.equal(unitChangeNote({ ...note, from: "Pa.s", unit: "Pa.s" }, "Pa·s"), "Habías escrito 0,7 Pa.s.");
});

test("draftMeasurementsByQuantity: columna de un valor por punto", () => {
  const map = draftMeasurementsByQuantity([
    { quantity_id: "q1", instrument_id: null, scale_id: null, values: [1, 2, 3], given_u: null },
  ]);
  assert.deepEqual(map.get("q1"), {
    pointGroups: [[1], [2], [3]],
    operatorGroups: [],
    operatorInstruments: [],
    values: [1, 2, 3],
    value_u: null,
    instrument_id: null,
    scale_id: null,
    appreciation: null,
    appreciation_unit: null,
  });
});

test("draftMeasurementsByQuantity conserva la apreciación con su unidad", () => {
  const draft = { quantity_id: "q1", scale_id: "A", values: [1], appreciation: 0.5, appreciation_unit: "mm" };
  const e = draftMeasurementsByQuantity([draft]).get("q1");
  assert.deepEqual([e.appreciation, e.appreciation_unit], [0.5, "mm"]);
});

test("draftMeasurementsByQuantity conserva el instrumento retirado para el aviso", () => {
  const retired = { instrument_id: "viejo", scale_id: null };
  assert.deepEqual(draftMeasurementsByQuantity([{ quantity_id: "q1", values: [1], retired }]).get("q1").retired, retired);
});

test("draftMeasurementsByQuantity conserva la apreciación perdida para el aviso, por magnitud y por determinación", () => {
  const lost_appreciation = { appreciation: 0.5, appreciation_unit: "mm" };
  const e = draftMeasurementsByQuantity([
    { quantity_id: "q1", values: [1], lost_appreciation },
    { quantity_id: "q2", operator_replicas: [[1], [2]], operator_instruments: [{}, { lost_appreciation }] },
  ]);
  assert.deepEqual(e.get("q1").lost_appreciation, lost_appreciation);
  assert.deepEqual(e.get("q2").operatorInstruments.map((o) => o.lost_appreciation), [undefined, lost_appreciation]);
  assert.ok(!("lost_appreciation" in e.get("q2")));
});

test("draftMeasurementsByQuantity: columna con réplicas por punto", () => {
  const map = draftMeasurementsByQuantity([
    {
      quantity_id: "q1",
      instrument_id: null,
      scale_id: null,
      values: [],
      given_u: null,
      point_replicas: [[1, 1.1], [2, 2.1, 2.2]],
    },
  ]);
  assert.deepEqual(map.get("q1").pointGroups, [[1, 1.1], [2, 2.1, 2.2]]);
});

test("draftMeasurementsByQuantity: magnitud por operador (Motor D)", () => {
  const map = draftMeasurementsByQuantity([
    {
      quantity_id: "q1",
      instrument_id: null,
      scale_id: null,
      values: [],
      given_u: null,
      operator_replicas: [[1, 1.1], [2, 2.1, 2.2]],
    },
  ]);
  assert.deepEqual(map.get("q1").operatorGroups, [[1, 1.1], [2, 2.1, 2.2]]);
});

const savedReading = (operator_index, appreciation, more = {}) => ({
  quantity_id: "q1",
  instrument_id: "regla",
  scale_id: "A",
  operator_index,
  point_index: 0,
  value: operator_index + 1,
  value_u: null,
  appreciation,
  appreciation_unit: appreciation == null ? null : "mm",
  ...more,
});

test("una entrega que vuelve como borrador conserva la apreciación de cada determinación", () => {
  const saved = [savedReading(0, null), savedReading(1, 0.2), savedReading(1, 0.2)];
  const e = draftMeasurementsByQuantity(submissionMeasurements(saved)).get("q1");
  const own = (source) => source.operatorInstruments.map((o) => [o.scale_id, o.appreciation, o.appreciation_unit]);
  assert.deepEqual(own(e), [["A", null, null], ["A", 0.2, "mm"]]);
  assert.deepEqual(own(prefillByQuantity(saved).get("q1")), own(e));
  assert.deepEqual(e.operatorInstruments[1].retired, { instrument_id: "regla", scale_id: "A" });
  assert.deepEqual(e.operatorGroups, [[1], [2, 2]]);
});

test("prefillByQuantity repone la apreciación de la magnitud solo si la comparten todas las lecturas", () => {
  const common = (...saved) => {
    const e = prefillByQuantity(saved).get("q1");
    const [draft] = submissionMeasurements(saved);
    assert.deepEqual([draft.appreciation, draft.appreciation_unit], [e.appreciation, e.appreciation_unit]);
    return [e.appreciation, e.appreciation_unit];
  };
  assert.deepEqual(common(savedReading(0, 0.2), savedReading(1, 0.2)), [0.2, "mm"]);
  assert.deepEqual(common(savedReading(0, 0.2), savedReading(1, null)), [null, null]);
  assert.deepEqual(common(savedReading(0, null), savedReading(1, 0.2)), [null, null]);
  assert.deepEqual(common(savedReading(0, 0.2), savedReading(1, 0.3)), [null, null]);
  assert.deepEqual(common(savedReading(0, 0.2), savedReading(1, 0.2, { scale_id: "B" })), [null, null]);
  assert.deepEqual(common(savedReading(0, 0.2), savedReading(1, 0.2, { appreciation_unit: "cm" })), [null, null]);
});

test("draftMeasurementsByQuantity: instrumento por determinación", () => {
  const balanza = { instrument_id: "bal", scale_id: "0.1g" };
  const none = { instrument_id: null, scale_id: null };
  const map = draftMeasurementsByQuantity([
    {
      quantity_id: "m_8",
      instrument_id: null,
      scale_id: null,
      values: [],
      given_u: null,
      operator_replicas: [[0], [2], [0]],
      operator_instruments: [none, balanza, none],
    },
  ]);
  assert.deepEqual(map.get("m_8").operatorInstruments, [none, balanza, none]);
});

test("draftMeasurementsByQuantity: fila suelta dada (valor ± U)", () => {
  const map = draftMeasurementsByQuantity([
    { quantity_id: "q1", instrument_id: null, scale_id: null, values: [0.5], given_u: 0.01 },
  ]);
  const e = map.get("q1");
  assert.equal(e.values[0], 0.5);
  assert.equal(e.value_u, 0.01);
});

test("draftMeasurementsByQuantity: fila suelta medida con réplicas e instrumento/escala", () => {
  const map = draftMeasurementsByQuantity([
    { quantity_id: "q1", instrument_id: "inst-1", scale_id: "sc-1", values: [10.1, 10.2, 9.9], given_u: null },
  ]);
  const e = map.get("q1");
  assert.deepEqual(e.values, [10.1, 10.2, 9.9]);
  assert.equal(e.instrument_id, "inst-1");
  assert.equal(e.scale_id, "sc-1");
  assert.equal(e.value_u, null);
});

test("draftedKeys: solo las magnitudes y determinaciones con lecturas", () => {
  const ids = draftedKeys([
    { quantity_id: "con", values: [1] },
    { quantity_id: "vacia", values: [] },
    { quantity_id: "sin" },
    { quantity_id: "operadores", values: [], operator_replicas: [[1.2], []] },
    { quantity_id: "operadores_vacios", values: [], operator_replicas: [[], []] },
  ]);
  assert.deepEqual([...ids], ["con", "operadores", "operadores#0"]);
  assert.equal(draftedKeys(undefined).size, 0);
});

test("draftMeasurementsByQuantity: lista vacía o ausente da un Map vacío", () => {
  assert.equal(draftMeasurementsByQuantity([]).size, 0);
  assert.equal(draftMeasurementsByQuantity(undefined).size, 0);
});

test("compareMeasuredVsTheoretical empareja cada resultado con su compare_with y calcula deltas", () => {
  const quantities = [
    { symbol: "VR1_s", name: "Voltaje en R1", unit: "V", result: { mean: 1.5, u_expanded: 0.1 } },
    { symbol: "Vg_s", name: "Fuente", unit: "V", result: { mean: 8, u_expanded: 0.2 } },
  ];
  const derived = [
    { symbol: "VR1_s_t", name: "Teorica R1", unit: "V", value: 1.6, u_expanded: 0.08 },
    { symbol: "I_s", name: "Corriente", unit: "A", value: 0.015, u_expanded: 0.001 },
  ];
  const rows = compareMeasuredVsTheoretical(quantities, derived, new Map([["VR1_s_t", { with: "VR1_s", factor: 1 }]]));
  assert.equal(rows.length, 1);
  const [row] = rows;
  assert.equal(row.symbol, "VR1_s");
  assert.equal(row.theoreticalSymbol, "VR1_s_t");
  assert.deepEqual(row.exp, { value: 1.5, u: 0.1 });
  assert.deepEqual(row.teo, { value: 1.6, u: 0.08 });
  assert.ok(Math.abs(row.dValue - -0.1) < 1e-9);
  assert.ok(Math.abs(row.dValuePct - -6.25) < 1e-9);
  assert.ok(Math.abs(row.dU - 0.02) < 1e-9);
  assert.ok(Math.abs(row.dUPct - 25) < 1e-9);
});

test("compareMeasuredVsTheoretical: deltas null con teórico 0 o U faltante", () => {
  const quantities = [
    { symbol: "X", name: "X", unit: "u", result: { mean: 2, u_expanded: null } },
  ];
  const derived = [{ symbol: "X_t", name: "X teorica", unit: "u", value: 0, u_expanded: 0.1 }];
  const [row] = compareMeasuredVsTheoretical(quantities, derived, new Map([["X_t", { with: "X", factor: 1 }]]));
  assert.ok(Math.abs(row.dValue - 2) < 1e-9);
  assert.equal(row.dValuePct, null);
  assert.equal(row.dU, null);
  assert.equal(row.dUPct, null);
});

test("compareMeasuredVsTheoretical ya no empareja por el sufijo _t sino por los pares", () => {
  const quantities = [
    { symbol: "X", name: "X", unit: "u", result: { mean: 2, u_expanded: 0.1 } },
    { symbol: "Y", name: "Y", unit: "u", result: { mean: 3, u_expanded: 0.1 } },
  ];
  const derived = [
    { symbol: "X_t", name: "X teórica", unit: "u", value: 2.1, u_expanded: 0.1 },
    { symbol: "Y_calc", name: "Y calculada", unit: "u", value: 3.2, u_expanded: 0.1 },
  ];
  assert.deepEqual(compareMeasuredVsTheoretical(quantities, derived).map((r) => r.symbol), []);
  const rows = compareMeasuredVsTheoretical(quantities, derived, new Map([["Y_calc", { with: "Y", factor: 1 }]]));
  assert.deepEqual(rows.map((r) => [r.symbol, r.theoreticalSymbol]), [["Y", "Y_calc"]]);
});

test("comparisonPairs toma los pares que resuelve el servidor", () => {
  const pair = { with: "VR1_s", factor: 1000 };
  const definition = { results: [{ symbol: "VR1_s_t", compare_with: "VR1_s" }], resolved: { comparisons: { VR1_s_t: pair } } };
  assert.deepEqual([...comparisonPairs(definition)], [["VR1_s_t", pair]]);
  assert.equal(comparisonPairs(null).size, 0);
});

test("compareMeasuredVsTheoretical pasa lo medido a la unidad del mensurando", () => {
  const quantities = [{ symbol: "V", name: "V", unit: "V", result: { mean: 1.5, u_expanded: 0.1 } }];
  const derived = [{ symbol: "V_t", name: "V teórica", unit: "mV", value: 1600, u_expanded: 80 }];
  const [v] = compareMeasuredVsTheoretical(quantities, derived, new Map([["V_t", { with: "V", factor: 1000 }]]));
  assert.deepEqual([v.unit, v.exp.value, v.exp.u, v.dValue], ["mV", 1500, 100, -100]);
});

test("seriesStats: n=0 devuelve NaN; n=1 std=0; n>1 calcula bien", () => {
  const empty = seriesStats([]);
  assert.equal(empty.n, 0);
  assert.ok(Number.isNaN(empty.mean));
  assert.ok(Number.isNaN(empty.std));

  const one = seriesStats([7]);
  assert.equal(one.n, 1);
  assert.equal(one.mean, 7);
  assert.equal(one.std, 0);
  assert.equal(one.stdMean, 0);

  const two = seriesStats([2, 4]);
  assert.equal(two.n, 2);
  assert.equal(two.mean, 3);
  assert.ok(Math.abs(two.std - Math.SQRT2) < 1e-12);
  assert.ok(Math.abs(two.stdMean - Math.SQRT2 / Math.sqrt(2)) < 1e-12);
});

test("seriesStats ignora valores no finitos", () => {
  const s = seriesStats([1, NaN, Infinity, 3]);
  assert.equal(s.n, 2);
  assert.equal(s.mean, 2);
});

test("histogram: null con vacío o bins<1; un valor -> bins=1; distribución uniforme", () => {
  assert.equal(histogram([], 5), null);
  assert.equal(histogram([1, 2], 0), null);

  const one = histogram([5], 3);
  assert.equal(one.bins, 1);
  assert.equal(one.counts[0], 1);
  assert.equal(one.width, 0);

  const h = histogram([0, 1, 2, 3], 2);
  assert.equal(h.bins, 2);
  assert.deepEqual(h.counts, [2, 2]);
  assert.equal(h.edges.length, 3);
});

test("normalCurve: vacía con std<=0 o rango nulo; steps+1 puntos si válida", () => {
  assert.deepEqual(normalCurve(0, 0, -1, 1), []);
  assert.deepEqual(normalCurve(0, 1, 5, 5), []);
  assert.deepEqual(normalCurve(0, -1, -1, 1), []);

  const pts = normalCurve(0, 1, -3, 3, 10);
  assert.equal(pts.length, 11);
  const ys = pts.map((p) => p[1]);
  const maxY = Math.max(...ys);
  const midPt = pts[5];
  assert.ok(Math.abs(midPt[1] - maxY) < 1e-12);
});

test("validateMeasurements: regresion_lineal necesita ≥2 puntos completos", () => {
  const empty = validateMeasurements([], "regresion_lineal");
  assert.ok(typeof empty === "string");
  const onePoint = validateMeasurements([{ quantity_id: "x", values: [1], given_u: null }], "regresion_lineal");
  assert.ok(typeof onePoint === "string");
  const valid = validateMeasurements(
    [{ quantity_id: "x", values: [1, 2, 3], given_u: null }, { quantity_id: "y", values: [4, 5, 6], given_u: null }],
    "regresion_lineal",
  );
  assert.equal(valid, null);
});

test("validateMeasurements: curva necesita ≥2 puntos y avisa con texto de curva", () => {
  const onePoint = validateMeasurements([{ quantity_id: "x", values: [1], given_u: null }], "curva");
  assert.ok(typeof onePoint === "string");
  assert.ok(onePoint.includes("curva"));
  const valid = validateMeasurements(
    [{ quantity_id: "x", values: [1, 2], given_u: null }, { quantity_id: "y", values: [4, 5], given_u: null }],
    "curva",
  );
  assert.equal(valid, null);
});

test("validateMeasurements: cuenta puntos desde point_replicas (réplicas por punto)", () => {
  const ok = validateMeasurements(
    [
      { quantity_id: "x", values: [1, 2], given_u: null },
      { quantity_id: "y", values: [], given_u: null, point_replicas: [[4, 5], [6, 7]] },
    ],
    "regresion_lineal",
  );
  assert.equal(ok, null);
  const few = validateMeasurements(
    [{ quantity_id: "y", values: [], given_u: null, point_replicas: [[4, 5]] }],
    "regresion_lineal",
  );
  assert.ok(typeof few === "string");
});

test("validateMeasurements: las réplicas de una compartida no cuentan como puntos", () => {
  const meta = { x: { perPoint: true }, g: { perPoint: false } };
  const err = validateMeasurements(
    [
      { quantity_id: "x", values: [], given_u: null },
      { quantity_id: "g", values: [9.8, 9.81], given_u: null },
    ],
    "regresion_lineal",
    meta,
  );
  assert.ok(typeof err === "string");
});

test("validateMeasurements: regresión exige escalares compartidos completos (Motor E)", () => {
  const meta = {
    x: { name: "x", perPoint: true },
    R: { name: "Radio", perPoint: false, isGiven: false },
    g: { name: "g", perPoint: false, isGiven: true },
  };
  const measurements = [
    { quantity_id: "x", values: [1, 2], given_u: null },
    { quantity_id: "R", values: [], given_u: null },
    { quantity_id: "g", values: [9.8], given_u: 0.1 },
  ];
  const err = validateMeasurements(measurements, "regresion_lineal", meta);
  assert.ok(typeof err === "string" && err.includes("Radio"));
  measurements[1].values = [0.001];
  assert.equal(validateMeasurements(measurements, "regresion_lineal", meta), null);
  measurements[2].given_u = null;
  const errG = validateMeasurements(measurements, "regresion_lineal", meta);
  assert.ok(typeof errG === "string" && errG.includes("g"));
});

test("validateMeasurements: estadistico reporta mensurando sin lecturas", () => {
  const meta = { q1: { name: "Longitud", isGiven: false, isChrono: false } };
  const err = validateMeasurements([{ quantity_id: "q1", values: [], given_u: null }], "estadistico", meta);
  assert.ok(typeof err === "string");
  assert.ok(err.includes("Longitud"));
  const ok = validateMeasurements([{ quantity_id: "q1", values: [5], given_u: null }], "estadistico", meta);
  assert.equal(ok, null);
});

test("validateMeasurements: cada determinación exige su serie", () => {
  const meta = { T: { name: "Periodo", isGiven: false, isChrono: false, groupLabel: "Operador" } };
  const err = validateMeasurements(
    [{ quantity_id: "T", values: [], given_u: null, operator_replicas: [[1, 1.1], []] }],
    "estadistico",
    meta,
  );
  assert.ok(typeof err === "string");
  assert.ok(err.includes("falta cargar Operador 2"));
  const ok = validateMeasurements(
    [{ quantity_id: "T", values: [], given_u: null, operator_replicas: [[1, 1.1], [2, 2.1]] }],
    "estadistico",
    meta,
  );
  assert.equal(ok, null);
});

test("validateMeasurements: isGiven exige valor e incertidumbre", () => {
  const meta = { g1: { name: "Dato", isGiven: true, isChrono: false } };
  assert.ok(typeof validateMeasurements([{ quantity_id: "g1", values: [], given_u: 0.1 }], "estadistico", meta) === "string");
  assert.ok(typeof validateMeasurements([{ quantity_id: "g1", values: [3], given_u: null }], "estadistico", meta) === "string");
  assert.equal(validateMeasurements([{ quantity_id: "g1", values: [3], given_u: 0.1 }], "estadistico", meta), null);
});

test("validateMeasurements: isGiven con hasUncertainty:false no exige U (p. ej. t_med)", () => {
  const meta = { t_med: { name: "t_med", isGiven: true, hasUncertainty: false } };
  const err = validateMeasurements([{ quantity_id: "t_med", values: [], given_u: null }], "estadistico", meta);
  assert.ok(typeof err === "string" && err.includes("t_med"));
  assert.equal(
    validateMeasurements([{ quantity_id: "t_med", values: [12.5], given_u: null }], "estadistico", meta),
    null,
  );
});

test("validateMeasurements: magnitud optional puede quedar sin lecturas", () => {
  const meta = {
    T2: { name: "Periodo Operador 2", isGiven: false, isChrono: true, optional: true },
  };
  assert.equal(
    validateMeasurements([{ quantity_id: "T2", values: [] }], "estadistico", meta),
    null,
  );
  const metaRequerida = { T2: { ...meta.T2, optional: false } };
  const err = validateMeasurements([{ quantity_id: "T2", values: [] }], "estadistico", metaRequerida);
  assert.ok(typeof err === "string");
});

test("analysisSections separa lo compartido de cada parte, o devuelve el análisis solo", () => {
  const plain = { quantities: [], derived: [] };
  assert.deepEqual(analysisSections(plain), [{ title: null, analysis: plain }]);
  const serie = { derived: [{ symbol: "I_s" }] };
  const withParts = { quantities: [{ symbol: "R1" }], parts: [{ part_id: "s", title: "Serie", analysis: serie }] };
  const sections = analysisSections(withParts);
  assert.equal(sections.length, 2);
  assert.equal(sections[0].analysis, withParts);
  assert.deepEqual(sections[1], { title: "Serie", analysis: serie });
});

test("symbolHtml dibuja los subíndices genéricos sin símbolo a mostrar", () => {
  setDisplaySymbols({});
  assert.equal(symbolHtml("h_max"), "h<sub>max</sub>");
  assert.equal(symbolHtml("f_res"), "f<sub>res</sub>");
  assert.equal(symbolHtml("I_teo"), "I<sub>teo</sub>");
  assert.equal(symbolHtml("a_R"), "a<sub>R</sub>");
  assert.equal(symbolHtml("b_R"), "b<sub>R</sub>");
});

test("compareOptionGroups usa las opciones del servidor y no pierde la comparación guardada", () => {
  const definition = {
    parts: [{ id: "serie", title: "Serie" }, { id: "paralelo", title: "Paralelo" }],
    quantities: [{ symbol: "R1" }, { symbol: "VR1_s" }, { symbol: "VR1_p" }],
    compare_options: {
      results: { VR1_s_t: ["R1", "VR1_s"] },
      parts: { serie: ["R1", "VR1_s"], paralelo: ["R1", "VR1_p"] },
      shared: ["R1"],
    },
  };
  assert.deepEqual(compareOptionGroups(definition, { result: "VR1_s_t" }, "VR1_s"), [[null, ["R1", "VR1_s"]]]);
  assert.deepEqual(compareOptionGroups(definition, { section: { part_id: "paralelo" } }), [[null, ["R1", "VR1_p"]]]);
  assert.deepEqual(compareOptionGroups(definition, { section: { part_id: null } }), [[null, ["R1"]]]);
  assert.deepEqual(compareOptionGroups(definition), [[null, ["R1"]], ["Serie", ["VR1_s"]], ["Paralelo", ["VR1_p"]]]);
  assert.deepEqual(compareOptionGroups(definition, { result: "VR1_s_t" }, "VR1_p"), [
    ["Guardada (fuera de alcance)", ["VR1_p"]],
    [null, ["R1", "VR1_s"]],
  ]);
  assert.deepEqual(compareOptionGroups({ quantities: [{ symbol: "x" }] }), [[null, ["x"]]]);
  assert.deepEqual(
    compareOptionGroups(definition, { section: { part_id: "paralelo" } }, "VR1_s"),
    [[null, ["R1", "VR1_p"]]],
    "en un mensurando nuevo una elección fuera de alcance no se presenta como guardada",
  );
});

test("quantityRole y roleFlags: cada rol vuelve a sí mismo", () => {
  for (const pointBased of [true, false]) {
    for (const { id, series } of QUANTITY_ROLES) {
      if (series && !pointBased) continue;
      const quantity = { ...roleFlags(id, pointBased), replicas_per_point: id === "serie_replicas" ? 2 : null };
      assert.equal(quantityRole(quantity, pointBased), id, `${id} (serie: ${pointBased})`);
    }
  }
});

test("quantityRole: en una práctica estadística per_point no cuenta", () => {
  const q = { is_given: false, per_point: true, repeated: true, has_uncertainty: true, replicas_per_point: 3 };
  assert.equal(quantityRole(q, false), "replicas");
  assert.equal(quantityRole(q, true), "serie_replicas");
  assert.equal(quantityRole({ is_given: true, has_uncertainty: false }, true), "constante");
  assert.equal(quantityRole({ ...q, replicas_per_point: null }, true), "serie", "réplicas sin cantidad: un valor por punto");
});

test("roleFlags: conserva lo que el rol no decide", () => {
  assert.equal(roleFlags("unica", false, { per_point: true }).per_point, true);
  assert.equal(roleFlags("unica", false, { per_point: false }).per_point, false);
  assert.equal(roleFlags("unica", true, { per_point: true }).per_point, false);
  assert.equal(roleFlags("catedra", true, { repeated: true }).repeated, true);
  assert.equal(roleFlags("serie", true, { per_point: true, repeated: true }).repeated, true, "una serie de P3 conserva su repeated");
  assert.equal(roleFlags("serie", true, { per_point: false, repeated: true }).repeated, false, "de réplicas a serie");
  const conReplicas = { per_point: true, repeated: true, replicas_per_point: 3 };
  assert.equal(roleFlags("serie", true, conReplicas).repeated, false, "de serie con réplicas a serie");
  assert.deepEqual(roleFlags("serie_replicas", true), {
    is_given: false,
    has_uncertainty: true,
    repeated: true,
    per_point: true,
  });
});

test("formulaScope: alcance por tipo, por parte y por posición", () => {
  const definition = {
    quantities: [{ symbol: "L" }],
    formula_scopes: {
      results: ["L"],
      part_results: { p2: ["L", "slope"] },
      existing_results: { g: ["L"] },
      intermediates: { "": ["L", "A", "B"], A: ["L"], B: ["L", "A"] },
      aggregates: { "": ["L"] },
      point_results: ["L", "A", "slope"],
      axes: ["L", "A", "B"],
    },
  };
  assert.deepEqual(formulaScope(definition, "result", { section: { part_id: "p2" } }), ["L", "slope"]);
  assert.deepEqual(formulaScope(definition, "result", { section: { part_id: null } }), ["L"]);
  assert.deepEqual(formulaScope(definition, "result"), ["L", "slope"], "sin sección: cualquier parte");
  assert.deepEqual(formulaScope(definition, "result", { symbol: "g" }), ["L"], "uno existente: su alcance del servidor");
  assert.deepEqual(formulaScope(definition, "intermediate", { id: "B" }), ["L", "A"]);
  assert.deepEqual(formulaScope(definition, "intermediate"), ["L", "A", "B"]);
  assert.deepEqual(formulaScope(definition, "aggregate"), ["L"]);
  assert.deepEqual(formulaScope(definition, "intermediate", { id: "falta" }), [], "sin alcance propio no ofrece el de uno nuevo");
  assert.deepEqual(formulaScope(definition, "axis"), ["L", "A", "B"]);
  assert.deepEqual(formulaScope({ quantities: [{ symbol: "T" }] }, "axis"), ["T"], "sin formula_scopes: las magnitudes");
});

test("formulaHelpHtml: botones que insertan símbolos, constantes y funciones", () => {
  const html = formulaHelpHtml(["V_R", "V_R"], [["math::sqrt", "raíz cuadrada"]]);
  assert.equal(html.match(/data-insert="V_R"/g).length, 1, "sin repetidos");
  assert.ok(html.includes('data-insert="pi"') && html.includes('data-insert="e"'));
  assert.ok(html.includes('data-insert="math::sqrt()"'));
  assert.ok(html.includes("V<sub>R</sub>"));
  assert.ok(html.startsWith("<details"), "plegada por defecto");
  assert.ok(!html.includes("<details open"));
});

test("formulaHelpHtml: los nombres derivados van aparte y se muestran como se escriben", () => {
  const html = formulaHelpHtml(["V", "V_first", "I_at_f_max"], [], new Set(["V"]));
  const rows = html.match(/<div class="formula-chips">.*?<\/div>/g);
  assert.equal(rows.length, 2, "una fila de símbolos y otra de derivados (sin funciones)");
  assert.ok(rows[0].includes('data-insert="V"') && rows[0].includes('data-insert="pi"'));
  assert.ok(rows[1].includes("<code>I_at_f_max</code>"), "sin subíndices engañosos");
  assert.ok(!html.includes("<sub>AT"));
});

test("formatSymbolHtml no busca en los símbolos a mostrar", () => {
  setDisplaySymbols({ VR: "V_R_PP" });
  assert.equal(formatSymbolHtml("VR"), "VR");
  assert.equal(formatSymbolHtml("V_R_PP"), "V<sub>R,PP</sub>");
  assert.equal(formatSymbolHtml("rho_1"), "ρ<sub>1</sub>");
  setDisplaySymbols({});
});

test("exampleMeasurements: estadística con datos dados, repetidas, únicas y determinaciones", () => {
  const definition = {
    analysis_kind: "estadistico",
    quantities: [
      { id: "g", is_given: true, default_value: 9.8 },
      { id: "c", is_given: true, has_uncertainty: false },
      { id: "s", is_given: true, slot_count: 4 },
      { id: "t", symbol: "t", repeated: true, per_determination: true },
      { id: "L", repeated: false },
    ],
    resolved: { determinations: { t: { count: 2, label: "Operador" } } },
  };
  const [g, c, s, t, L] = exampleMeasurements(definition);
  assert.deepEqual(g.values, [9.8]);
  assert.equal(g.given_u, 0.098);
  assert.equal(c.given_u, null);
  assert.deepEqual(s.values, [1]);
  assert.equal(t.operator_replicas.length, 2);
  assert.equal(t.operator_replicas[0].length, 3);
  assert.ok(new Set(t.operator_replicas[0]).size === 3, "las réplicas difieren");
  assert.deepEqual(L.values, [1]);
});

test("exampleMeasurements: sin determinaciones una repetida da réplicas parecidas", () => {
  const [t] = exampleMeasurements({ quantities: [{ id: "t", repeated: true }] }, { replicas: 4 });
  assert.equal(t.values.length, 4);
  assert.ok(Math.max(...t.values) / Math.min(...t.values) < 1.05);
});

test("exampleMeasurements: regresión con serie simple y con réplicas por punto", () => {
  const definition = {
    analysis_kind: "regresion_lineal",
    quantities: [
      { id: "x", per_point: true },
      { id: "y", per_point: true, repeated: true, replicas_per_point: 2 },
      { id: "D", per_point: false },
    ],
  };
  const [x, y, D] = exampleMeasurements(definition, { points: 4 });
  assert.equal(x.values.length, 4);
  assert.ok(x.values.every((v, k) => k === 0 || v > x.values[k - 1]), "la serie crece");
  assert.equal(y.point_replicas.length, 4);
  assert.ok(y.point_replicas.every((reps) => reps.length === 2 && reps[0] !== reps[1]));
  assert.deepEqual(D.values, [1]);
  assert.equal(x.operator_replicas, undefined);
});

test("exampleMeasurements: una magnitud posterior queda por debajo de la anterior (asin(b/a))", () => {
  const def = { analysis_kind: "curva", quantities: [{ id: "a", per_point: true }, { id: "b", per_point: true }] };
  const [a, b] = exampleMeasurements(def);
  assert.ok(a.values.every((v, k) => b.values[k] / v < 1));
  const [sa, sb] = exampleMeasurements({ quantities: [{ id: "a" }, { id: "b" }] });
  assert.ok(sb.values[0] / sa.values[0] < 1);
});

test("exampleMeasurements: un 0 por defecto en una medida no se usa (divisor de hidrostática)", () => {
  const [m, b] = exampleMeasurements({ quantities: [{ id: "m", default_value: 0 }, { id: "b", is_given: true, default_value: 0 }] });
  assert.ok(m.values[0] > 0);
  assert.deepEqual(b.values, [0]);
});

test("exampleMeasurements: una ranura usa su valor por defecto", () => {
  const [a, b] = exampleMeasurements({ quantities: [{ id: "a", is_given: true, slot_count: 9, default_value: 3 }, { id: "b", is_given: true, slot_count: 9 }] });
  assert.deepEqual(a.values, [3]);
  assert.deepEqual(b.values, [1]);
});

test("exampleMeasurements: elige el primer instrumento compatible con escala", () => {
  const instruments = [
    { id: "vacio", quantity: "longitud", scales: [] },
    { id: "regla", quantity: "longitud", scales: [{ id: "mm" }, { id: "cm" }] },
    { id: "balanza", quantity: "masa", scales: [{ id: "g" }] },
  ];
  const [L, g, x] = exampleMeasurements(
    { quantities: [{ id: "L", quantity: "longitud" }, { id: "g", quantity: "longitud", is_given: true }, { id: "x" }] },
    { instruments },
  );
  assert.equal(L.instrument_id, "regla");
  assert.equal(L.scale_id, "mm");
  assert.equal(g.instrument_id, null);
  assert.equal(x.instrument_id, null);
});

test("exampleMeasurements: el cociente entre dos series varía entre puntos (eje V/t)", () => {
  const def = {
    analysis_kind: "regresion_lineal",
    quantities: [
      { id: "V", per_point: true, repeated: true, replicas_per_point: 2 },
      { id: "t", per_point: true, repeated: true, replicas_per_point: 2 },
    ],
  };
  const [V, t] = exampleMeasurements(def);
  const q = V.point_replicas.map((reps, p) => 1 / (reps[0] / t.point_replicas[p][0]));
  assert.ok((Math.max(...q) - Math.min(...q)) / Math.max(...q) > 0.1, `1/Q casi constante: ${q}`);
});

test("practiceGuideSteps: el paso de serie aparece solo con regresión o curva", () => {
  const ids = (def) => practiceGuideSteps(def).map((s) => s.id);
  assert.deepEqual(ids({ analysis_kind: "estadistico", parts: [] }), ["datos", "partes", "secciones", "magnitudes", "mensurandos", "revisar"]);
  assert.deepEqual(ids({ analysis_kind: "regresion_lineal" }), ["datos", "partes", "secciones", "magnitudes", "serie", "mensurandos", "revisar"]);
  assert.ok(ids({ analysis_kind: "curva", parts: [{ effective_kind: "estadistico" }, { effective_kind: "curva" }] }).includes("serie"));
  assert.deepEqual(ids(null), ["datos", "partes", "secciones", "magnitudes", "mensurandos", "revisar"]);
});

test("guideStepOrNext: un paso que ya no aplica cae al siguiente que sí", () => {
  const estadistica = { analysis_kind: "estadistico", parts: [] };
  assert.equal(guideStepOrNext(estadistica, "serie"), "mensurandos");
  assert.equal(guideStepOrNext(estadistica, "magnitudes"), "magnitudes");
  assert.equal(guideStepOrNext({ analysis_kind: "curva" }, "serie"), "serie");
  assert.equal(guideStepOrNext(estadistica, "desconocido"), "datos");
});

function determinationDefinition(display = "bloques", average = true) {
  const determinations = { count: 3, label: "Medida", average, display };
  const scoped = { scope: "", ...determinations };
  return {
    analysis_kind: "estadistico",
    determinations,
    resolved: { symbol_parts: {}, determinations: { T: scoped, m: scoped, L: scoped, g: scoped, k: scoped } },
    quantities: [
      { id: "qT", symbol: "T", repeated: true, per_determination: true },
      { id: "qm", symbol: "m", is_given: true, per_determination: true, default_value: 2 },
      { id: "qL", symbol: "L", repeated: false },
    ],
    results: [
      { symbol: "g", name: "Gravedad", formula: "4*pi^2*L/T^2", is_final: true },
      { symbol: "k", name: "Constante", formula: "g*m", is_final: true },
      { symbol: "doble", name: "Doble", formula: "2*L", is_final: true },
      { symbol: "rel", name: "Relativo", formula: "g_medio/9.8", is_final: true },
    ],
  };
}

test("determinaciones: el cliente lee lo que resolvió el servidor", () => {
  const def = determinationDefinition();
  assert.equal(determinationsFor(def, "T").count, 3);
  assert.equal(determinationsFor(def, "doble"), null);
  assert.equal(determinationsFor({}, "T"), null);
  assert.equal(symbolPart({ resolved: { symbol_parts: { g: "stat" } } }, "g"), "stat");
  assert.equal(symbolPart(def, "g"), null);
});

test("determinaciones: filas del resultado final", () => {
  const def = determinationDefinition();
  const rows = expandDeterminationResults(def, def.results);
  assert.deepEqual(
    rows.map((r) => r.symbol),
    ["g#1", "g#2", "g#3", "g_medio", "k#1", "k#2", "k#3", "k_medio", "doble", "rel"],
  );
  assert.equal(rows[1].name, "Gravedad — Medida 2");
  assert.equal(rows[1].base, "g");
  assert.equal(rows[1].determination.tabs, false);
  const tabs = expandDeterminationResults(determinationDefinition("pestanas", false), def.results);
  assert.ok(!tabs.some((r) => r.symbol.endsWith("_medio")));
  assert.equal(tabs[2].determination.tabs, true);
});

test("exampleMeasurements: determinaciones, también en un dato de cátedra", () => {
  const [T, m, L] = exampleMeasurements(determinationDefinition());
  assert.equal(T.operator_replicas.length, 3);
  assert.equal(T.operator_replicas[0].length, 3);
  assert.deepEqual(m.operator_replicas.map((g) => g.length), [1, 1, 1]);
  assert.deepEqual(m.values, []);
  assert.ok(m.given_u > 0);
  assert.deepEqual(L.values.length, 1);
});

test("validateMeasurements: cada determinación necesita lo suyo", () => {
  const meta = {
    qT: { name: "Período", groupLabel: "Medida" },
    qm: { name: "Masa", isGiven: true, groupLabel: "Medida" },
  };
  const T = (groups) => ({ quantity_id: "qT", values: [], operator_replicas: groups });
  const m = (groups, given_u = 0.1) => ({ quantity_id: "qm", values: [], given_u, operator_replicas: groups });
  assert.equal(validateMeasurements([T([[1], [2], [3]]), m([[1], [1], [1]])], "estadistico", meta), null);
  assert.match(validateMeasurements([T([[1], [], [3]])], "estadistico", meta), /falta cargar Medida 2/);
  assert.match(validateMeasurements([m([[1], [], [1]])], "estadistico", meta), /falta cargar Medida 2/);
  assert.match(validateMeasurements([m([[1], [1], [1]], null)], "estadistico", meta), /incertidumbre U/);
});

test("validateMeasurements: en una práctica de series las determinaciones se validan por grupo", () => {
  const meta = {
    x: { name: "x", perPoint: true },
    T: { name: "Periodo", perPoint: false, groupLabel: "Medida" },
  };
  const x = { quantity_id: "x", values: [1, 2, 3] };
  const T = (groups) => ({ quantity_id: "T", values: [], operator_replicas: groups });
  assert.equal(validateMeasurements([x, T([[1], [2]])], "regresion_lineal", meta), null);
  assert.match(validateMeasurements([x, T([[1], []])], "regresion_lineal", meta), /falta cargar Medida 2/);
  assert.match(validateMeasurements([x, T([])], "regresion_lineal", meta), /falta cargar Medida 1/);
});

test("exactNumber: todos los dígitos, coma decimal y potencia de 10 si es muy grande o muy chico", () => {
  assert.equal(exactNumber(8.314462618), "8,314462618");
  assert.equal(exactNumber(96485.33212), "96485,33212");
  assert.equal(exactNumber(1), "1");
  assert.equal(exactNumber(0), "0");
  assert.equal(exactNumber(-0.002), "-0,002");
  assert.equal(exactNumber(0.0002), "0,0002");
  assert.equal(exactNumber(0.00002), "2 × 10⁻⁵");
  assert.equal(exactNumber(6.02214076e23), "6,02214076 × 10²³");
  assert.equal(exactNumber(1.380649e-23), "1,380649 × 10⁻²³");
  assert.equal(exactNumber(22.99, 0.001), "22,990");
  assert.equal(exactNumber(1.008, 0.0002), "1,0080");
  assert.equal(exactNumber(8.5, 0.1), "8,5");
  assert.equal(exactNumber(1, 2e-7), "1");
  assert.equal(exactNumber(6.02214076e23, 0.0001), "6,02214076 × 10²³");
});

test("nuText redondea hacia abajo, null es ∞ y lo ausente o NaN no se muestra", () => {
  assert.equal(nuText(3), "3");
  assert.equal(nuText(7.9), "7");
  assert.equal(nuText(92.99999999999999), "93");
  assert.equal(nuText(null), "∞");
  assert.equal(nuText(Infinity), "∞");
  assert.equal(nuText(1e5), "100000");
  assert.equal(nuText(1e5 + 1), "∞");
  assert.equal(nuText(1e21), "∞");
  assert.equal(nuText(undefined), null);
  assert.equal(nuText("NaN"), null);
  assert.equal(nuEffHtml(undefined), "");
  assert.ok(nuEffHtml(12.4).includes("ν_eff = 12"));
  assert.ok(nuEffHtml(12.4, "ν").includes(">ν = 12<"));
});

test("uLabel muestra el k con coma decimal, cae a 2 si falta, y en modo t el nivel", () => {
  assert.equal(uLabel({ k: 2 }), "U (k = 2)");
  assert.equal(uLabel({ k: 1.96 }), "U (k = 1,96)");
  assert.equal(uLabel({ k: 1.234567 }), "U (k = 1,234567)");
  assert.equal(uLabel(undefined), "U (k = 2)");
  assert.equal(uLabel({ k: NaN }), "U (k = 2)");
  assert.equal(uLabel({ k: 2, confidence: 95 }), "U (t, 95 %)");
  assert.equal(uLabel({ k: 2, confidence: 95.45 }), "U (t, 95,45 %)");
});

test("definitionExpansion usa la de la parte, si no la de la práctica, si no k = 2", () => {
  const def = {
    expansion: { mode: "k", k: 3 },
    parts: [{ id: "a", expansion: { mode: "k", k: 1.5 } }, { id: "b" }, { id: "c", expansion: { mode: "t", confidence: 99 } }],
  };
  assert.deepEqual(definitionExpansion(def, "a"), { k: 1.5 });
  assert.deepEqual(definitionExpansion(def, "b"), { k: 3 });
  assert.deepEqual(definitionExpansion(def, "c"), { k: 2, confidence: 99 });
  assert.deepEqual(definitionExpansion(def), { k: 3 });
  assert.deepEqual(definitionExpansion({}), { k: 2 });
  const t = { expansion: { mode: "t", confidence: 95 }, parts: [{ id: "a" }] };
  assert.equal(uLabel(definitionExpansion(t, "a")), "U (t, 95 %)");
});

test("analysisSections saca de la parte lo compartido re-expandido y lo deja para comparar", () => {
  const shared = { symbol: "L", result: { u_expanded: 0.2 } };
  const again = { symbol: "L", result: { u_expanded: 0.25 } };
  const own = { symbol: "T" };
  const [, a, b] = analysisSections({
    k: 2,
    quantities: [shared],
    derived: [{ symbol: "g" }],
    parts: [
      { title: "A", analysis: { k: 2, confidence: 95, quantities: [again, own], derived: [{ symbol: "g", u_expanded: 1 }, { symbol: "h" }] } },
      { title: "B", analysis: { k: 2, quantities: [own], derived: [{ symbol: "h" }] } },
    ],
  });
  assert.deepEqual(a.analysis.quantities, [own]);
  assert.deepEqual(a.analysis.derived, [{ symbol: "h" }]);
  assert.deepEqual(a.measured, [again, own]);
  assert.equal(a.theoretical[0].u_expanded, 1);
  assert.equal(b.measured, undefined);
  assert.deepEqual(b.analysis.quantities, [own]);
});

test("analysisSections hereda el k del análisis en las partes que no lo traen", () => {
  const [, a, b] = analysisSections({ k: 3, parts: [{ title: "A", analysis: {} }, { title: "B", analysis: { k: 1.5 } }] });
  assert.equal(a.analysis.k, 3);
  assert.equal(b.analysis.k, 1.5);
  const [, c, d] = analysisSections({ k: 2, confidence: 95, parts: [{ title: "C", analysis: {} }, { title: "D", analysis: { k: 3 } }] });
  assert.equal(c.analysis.confidence, 95);
  assert.equal(d.analysis.confidence, undefined);
});

test("hasCompatibilityTest: con partes mira cada parte y la sección compartida", () => {
  const result = (symbol, compare_with) => ({ symbol, compare_with });
  const def = (analysis_kind, results, parts = [], symbol_parts = {}) => ({ analysis_kind, results, parts, resolved: { symbol_parts } });
  assert.equal(hasCompatibilityTest(def("estadistico", [result("t", "")])), false);
  assert.equal(hasCompatibilityTest(def("estadistico", [result("t", "x")])), true);
  assert.equal(hasCompatibilityTest(def("regresion_lineal", [result("t", "x")])), false);
  const reg = { id: "a", effective_kind: "regresion_lineal" };
  const inPart = { t: "a", x: "a" };
  assert.equal(hasCompatibilityTest(def("estadistico", [result("t", "x")], [reg], inPart)), false);
  assert.equal(hasCompatibilityTest(def("regresion_lineal", [result("t", "x")], [{ id: "a", effective_kind: "estadistico" }], inPart)), true);
  assert.equal(hasCompatibilityTest(def("regresion_lineal", [result("t", "x")], [reg])), true);
  const est = { id: "b", effective_kind: "estadistico" };
  assert.equal(hasCompatibilityTest(def("estadistico", [result("t", "x")], [reg, est], inPart)), false);
  assert.equal(hasCompatibilityTest(def("estadistico", [result("t", "x")], [reg, est], { x: "a" })), false);
  assert.equal(hasCompatibilityTest(def("estadistico", [result("t", "x")], [reg, est], { x: "b" })), true);
});

test("la referencia heredada sale del grupo y si no del curso", () => {
  const refs = [
    { result_id: "r1", group_id: null, subgroup_number: null, value: 1 },
    { result_id: "r1", group_id: "g1", subgroup_number: null, value: 2 },
    { result_id: "r2", group_id: null, subgroup_number: null, value: 3 },
  ];
  assert.equal(inheritedReference(refs, "r1"), null);
  assert.equal(inheritedReference(refs, "r1", "g1").value, 1);
  assert.equal(inheritedReference(refs, "r1", "g1", 2).value, 2);
  assert.equal(inheritedReference(refs, "r1", "g2", 1).value, 1);
  assert.equal(inheritedReference(refs, "r3", "g1", 1), null);
});

test("las referencias listan los resultados del borrador y de la versión publicada", () => {
  const draft = { results: [{ id: "r1", symbol: "g2" }, { id: "r3", symbol: "n" }], display_symbols: { g2: "g_2" } };
  const published = { results: [{ id: "r1", symbol: "g" }, { id: "r2", symbol: "h" }], display_symbols: { g: "g_0" } };
  const merged = mergeDefinitions(draft, published);
  assert.deepEqual(merged.results.map((r) => r.symbol), ["g2", "n", "h"]);
  assert.deepEqual(merged.display_symbols, { g: "g_0", g2: "g_2" });
});

test("los números de una referencia rechazan lo inválido y lo no finito", () => {
  const input = (value, badInput = false) => ({ value, validity: { badInput } });
  assert.equal(referenceNumber(input(" 0.2 "), "U"), 0.2);
  assert.equal(referenceNumber(input(""), "U"), null);
  assert.throws(() => referenceNumber(input("", true), "U"), /U: no es un número válido/);
  assert.throws(() => referenceNumber(input("1e999"), "Valor"), /Valor: no es un número válido/);
});

test("fileSizeText usa B, KB y MB con coma decimal", () => {
  assert.equal(fileSizeText(0), "0 B");
  assert.equal(fileSizeText(1023), "1023 B");
  assert.equal(fileSizeText(1536), "1,5 KB");
  assert.equal(fileSizeText(10 * 1024), "10 KB");
  assert.equal(fileSizeText(2.25 * 1024 * 1024), "2,3 MB");
  assert.equal(fileSizeText(1048575), "1 MB");
  assert.equal(fileSizeText(1048524), "1023,9 KB");
});

test("practiceFilesHtml lista guías con descarga y, si corresponde, borrar", () => {
  assert.equal(practiceFilesHtml([]), "");
  const files = [{ id: "a b", original_name: "<guía>.pdf", size: 2048 }];
  const html = practiceFilesHtml(files);
  assert.match(html, /href="\/api\/files\/a%20b"/);
  assert.match(html, /&lt;guía&gt;\.pdf/);
  assert.match(html, /2 KB/);
  assert.doesNotMatch(html, /data-file-delete/);
  assert.match(practiceFilesHtml(files, { canDelete: true }), /data-file-delete="a b"/);
});

test("submissionFilesHtml: subir y borrar solo con can_attach, nada vacío sin él", () => {
  const files = [{ id: "f1", original_name: "informe.pdf", size: 2048 }];
  assert.equal(submissionFilesHtml([]), "");
  const readOnly = submissionFilesHtml(files);
  assert.match(readOnly, /informe\.pdf/);
  assert.doesNotMatch(readOnly, /data-file-delete|<form|de 10/);
  const empty = submissionFilesHtml([], { canAttach: true });
  assert.match(empty, /0 de 10/);
  assert.match(empty, /Todavía no hay adjuntos/);
  assert.match(empty, /<input type="file" name="file" accept="\.pdf,/);
  const editable = submissionFilesHtml(files, { canAttach: true });
  assert.match(editable, /1 de 10/);
  assert.match(editable, /data-file-delete="f1"/);
  assert.match(submissionFilesHtml(files, { canAttach: true, uploading: true }), /<button type="submit" disabled>/);
  const full = submissionFilesHtml(Array.from({ length: 10 }, (_, i) => ({ ...files[0], id: `f${i}` })), { canAttach: true });
  assert.match(full, /10 de 10/);
  assert.doesNotMatch(full, /<form/);
  assert.match(full, /borrá alguno/);
});

test("changedCheckbox solo devuelve el valor si la casilla cambió", async () => {
  const { changedCheckbox } = await import("../static/lib.js");
  assert.equal(changedCheckbox({ checked: true, defaultChecked: true }), undefined);
  assert.equal(changedCheckbox({ checked: false, defaultChecked: false }), undefined);
  assert.equal(changedCheckbox({ checked: true, defaultChecked: false }), true);
  assert.equal(changedCheckbox({ checked: false, defaultChecked: true }), false);
});

test("edited dice si un texto, una casilla o una lista cambiaron", async () => {
  const { edited } = await import("../static/lib.js");
  assert.equal(edited({ type: "text", tagName: "INPUT", value: "Ana", defaultValue: "Ana" }), false);
  assert.equal(edited({ type: "text", tagName: "INPUT", value: "", defaultValue: "Ana" }), true);
  assert.equal(edited({ type: "checkbox", tagName: "INPUT", value: "on", defaultValue: "", checked: true, defaultChecked: true }), false);
  assert.equal(edited({ type: "checkbox", tagName: "INPUT", checked: false, defaultChecked: true }), true);
  assert.equal(edited({ type: "select-one", tagName: "SELECT", selectedOptions: [{ defaultSelected: true }] }), false);
  assert.equal(edited({ type: "select-one", tagName: "SELECT", selectedOptions: [{ defaultSelected: false }] }), true);
});

test("formSnapshot y restoreSnapshot conservan casillas y textos", async () => {
  const { formSnapshot, restoreSnapshot } = await import("../static/lib.js");
  const name = { name: "name", type: "text", value: "Física" };
  const box = { name: "results_published", type: "checkbox", checked: true, value: "on" };
  const form = { elements: Object.assign([name, box, { name: "", type: "submit" }], { name, results_published: box }) };
  const snapshot = formSnapshot(form);
  name.value = "";
  box.checked = false;
  restoreSnapshot(form, snapshot);
  assert.equal(name.value, "Física");
  assert.equal(box.checked, true);
  assert.deepEqual(formSnapshot(null), []);
});

test("restoreSnapshot busca por nombre aunque sea un número y no elige una opción que ya no está", async () => {
  const { restoreSnapshot } = await import("../static/lib.js");
  const first = { name: "1", tagName: "INPUT", value: "" };
  const second = { name: "2", tagName: "INPUT", value: "" };
  const course = { name: "course_id", tagName: "SELECT", value: "a", options: [{ value: "a" }, { value: "b" }] };
  const form = { elements: [first, second, course] };
  restoreSnapshot(form, [["1", "Uno"], ["course_id", "z"]]);
  assert.deepEqual([first.value, second.value, course.value], ["Uno", "", "a"]);
  restoreSnapshot(form, [["course_id", "b"]]);
  assert.equal(course.value, "b");
});

test("markSaved deja como editado solo lo que cambió después de enviar", async () => {
  const { formSnapshot, markSaved, unsavedFields } = await import("../static/lib.js");
  const name = { name: "name", type: "text", tagName: "INPUT", value: "Nuevo", defaultValue: "Viejo" };
  const start = { name: "start_time", type: "time", tagName: "INPUT", value: "09:00", defaultValue: "08:00" };
  const form = { elements: [name, start] };
  markSaved(form, { name: "Nuevo", start_time: "08:30" });
  assert.deepEqual(unsavedFields(form), [["start_time", "09:00"]]);
  assert.deepEqual(unsavedFields(null), []);
  const half = { name: "start_time", type: "time", tagName: "INPUT", value: "", defaultValue: "08:00", validity: { badInput: true } };
  assert.deepEqual(unsavedFields({ elements: [half] }), []);
  assert.deepEqual(formSnapshot({ elements: [half] }), []);
});

test("courseExportUrl arma la ruta de exportación del curso", () => {
  assert.equal(courseExportUrl("fisica-2026", "libreta"), "/api/academic/courses/fisica-2026/export/libreta.csv");
  assert.equal(courseExportUrl("a b/c", "entregas"), "/api/academic/courses/a%20b%2Fc/export/entregas.csv");
});

test("dispositionFilename prefiere filename* en UTF-8, cae al nombre ASCII y luego al de la URL", () => {
  assert.equal(
    dispositionFilename(`attachment; filename="libreta-F_sica I-2026.csv"; filename*=UTF-8''libreta-F%C3%ADsica%20I-2026.csv`),
    "libreta-Física I-2026.csv",
  );
  assert.equal(dispositionFilename(`attachment; filename="entregas.csv"`), "entregas.csv");
  assert.equal(dispositionFilename(`attachment; filename="x.csv"; filename*=UTF-8''%E0%A4%A`), "x.csv");
  assert.equal(dispositionFilename(null), "descarga");
  assert.equal(dispositionFilename(null, "/api/academic/courses/c1/export/libreta.csv?x=1"), "libreta.csv");
  assert.equal(dispositionFilename("attachment", "/api/academic/courses/c1/export/entregas.csv"), "entregas.csv");
});

test("whileDisabled deshabilita el botón mientras dura la tarea, también si falla", async () => {
  const button = { disabled: false };
  let during;
  assert.equal(await whileDisabled(button, async () => ((during = button.disabled), "ok")), "ok");
  assert.equal(during, true);
  assert.equal(button.disabled, false);
  await assert.rejects(whileDisabled(button, async () => { throw new Error("falló"); }), /falló/);
  assert.equal(button.disabled, false);
});

test("availableCourseTeachers deja afuera al personal y a las personas inscriptas en el curso", () => {
  const people = (...ids) => ids.map((id) => ({ id }));
  const institute = { staff: people("ana", "beto", "caro") };
  const ids = (course) => availableCourseTeachers(institute, course).map((teacher) => teacher.id);
  assert.deepEqual(ids({ staff: people("ana"), members: people("caro", "dani") }), ["beto"]);
  assert.deepEqual(ids({ staff: people("ana", "beto"), members: people("caro") }), []);
  assert.deepEqual(availableCourseTeachers(undefined, { staff: [], members: [] }), []);
});

test("availableCoursesForStudent deja afuera archivados, los que ya cursa, los que integra como personal y los que no puedo inscribirle", () => {
  const course = (id, extra = {}) => ({ id, institute_id: "i1", can_manage: true, members: [], staff: [], ...extra });
  const institute = (id, can_manage) => ({ id, can_manage, staff: [{ id: "ana", manager: true }, { id: "beto", manager: false }] });
  const academic = {
    courses: [
      course("libre"),
      course("archivado", { active: false }),
      course("cursa", { members: [{ id: "ana" }, { id: "beto" }] }),
      course("ensena", { staff: [{ id: "ana", manager: false }, { id: "beto", manager: true }] }),
      course("ajeno", { institute_id: "i2" }),
    ],
    institutes: [institute("i1", true), institute("i2", false)],
  };
  const ids = (person) => availableCoursesForStudent(academic, person).map((c) => c.id);
  assert.deepEqual(ids("ana"), ["libre"]);
  assert.deepEqual(ids("beto"), ["libre", "ajeno"]);
});

test("managesInstituteOf mira quién administra el instituto del curso", () => {
  const academic = { institutes: [{ id: "i1", staff: [{ id: "ana", manager: true }, { id: "beto", manager: false }] }] };
  assert.equal(managesInstituteOf(academic, { institute_id: "i1" }, "ana"), true);
  assert.equal(managesInstituteOf(academic, { institute_id: "i1" }, "beto"), false);
  assert.equal(managesInstituteOf(academic, { institute_id: "i2" }, "ana"), false);
});

test("importQuestion pregunta una sola vez por las cuentas docentes que se inscriben", () => {
  const ask = (...rows) => importQuestion({ rows }, "Física");
  const row = (stops_managing) => (name) => ({ name: "Nombre Del Archivo", teacher: { id: name, name, stops_managing } });
  const stops = row(true);
  const plain = row(false);
  const oneStops = "Ana administra el instituto: mientras curse «Física» deja de administrar ese curso, no va a poder editar sus prácticas y otra persona tiene que darle de baja.";
  const onePlain = "Dani tiene una cuenta docente: mientras curse «Física» no va a poder editar las prácticas de este curso.";
  assert.equal(ask({ name: "Dani" }), "");
  assert.equal(ask(stops("Ana"), { name: "Dani" }), `${oneStops} ¿Seguimos?`);
  assert.equal(ask(plain("Dani")), `${onePlain} ¿Seguimos?`);
  assert.deepEqual(ask(plain("Dani"), stops("Ana")).split("\n\n"), [oneStops, `${onePlain} ¿Seguimos?`]);
  assert.equal(
    ask(...["Ana", "Beto", "Caro"].map(stops)),
    "Ana, Beto y Caro administran el instituto: mientras cursen «Física» dejan de administrar ese curso, no van a poder editar sus prácticas y otra persona tiene que darles de baja. ¿Seguimos?",
  );
  const five = ["Ana", "Beto", "Caro", "Dani", "Eva"];
  const pluralPlain = "tienen cuentas docentes: mientras cursen «Física» no van a poder editar las prácticas de este curso. ¿Seguimos?";
  assert.equal(ask(...five.map(plain)), `Ana, Beto, Caro, Dani y Eva ${pluralPlain}`);
  assert.equal(ask(...five.map(plain), plain("Fede"), plain("Gabi")), `Ana, Beto, Caro, Dani, Eva y 2 más ${pluralPlain}`);
});

test("importedText dice cuántas filas quedaron con aviso o con error", () => {
  const text = (...statuses) => importedText({ rows: statuses.map((status) => ({ status })) });
  assert.equal(text("nuevo", "inscribir", "ya_inscripto"), "Inscriptos importados");
  assert.equal(text("aviso"), "Inscriptos importados. Quedó 1 fila con aviso.");
  assert.equal(text("error", "error"), "Inscriptos importados. Quedaron 2 filas con error.");
  assert.equal(text("aviso", "error"), "Inscriptos importados. Quedaron 1 fila con aviso y 1 con error.");
  assert.equal(text("aviso", "nuevo", "aviso", "error"), "Inscriptos importados. Quedaron 2 filas con aviso y 1 con error.");
});
