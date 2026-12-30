import { test } from "node:test";
import assert from "node:assert/strict";

import { gradePreviewHtml, gradeTableHtml, gradeTablePlan, gradeTableRequest, gradeTableState } from "../static/grade-table.js";

const practices = ["a", "b", "c", "d"].map((id) => ({ id, name: `P-${id}` }));
let nextId = 0;
const item = (weight_points, practice_id = null, id = `i${(nextId += 1)}`) => ({ id, name: id, weight_points, max_points: 10, practice_id });
const category = (kind, name, items, extra = {}) => ({
  id: `cat-${name}`, kind, name, items, equal_items: false, total_points: items.reduce((acc, entry) => acc + entry.weight_points, 0), ...extra,
});
const bookOf = (...categories) => ({ course: { id: "curso" }, categories });
const planWith = (book, changes = {}, rows = practices) => gradeTablePlan(book, rows, { ...gradeTableState(book, rows).values, ...changes });
const isEmpty = (plan) => {
  assert.deepEqual([plan.add, plan.weights, plan.converts, plan.problems], [[], [], [], []]);
};
const saved = (book, plan) => {
  const categories = book.categories.map((entry) => ({
    ...entry,
    items: entry.items.map((old) => ({ ...old, weight_points: plan.weights.find((change) => change.id === old.id)?.weight_points ?? old.weight_points })),
  }));
  for (const added of plan.add) {
    let target = categories.find((entry) => entry.kind === added.kind);
    if (!target) categories.push((target = category(added.kind, added.category_name, [])));
    target.items.push({ ...item(added.weight_points, added.practice_id), name: added.name, max_points: added.max_points });
  }
  return bookOf(...categories);
};
const GENERAL = { "general.informe": "5", "general.count": "2", "general.points": "2.5" };
const EXAMPLE = {
  ...GENERAL,
  "practice.b.informe": "10",
  "practice.c.count": "1",
  "practice.c.points": "5",
  "parcial.count": "2",
  "parcial.points": "20",
  "examen.points": "15",
};

test("curso vacío: valores generales, excepciones, parciales y examen suman 100", () => {
  const plan = planWith(bookOf(), EXAMPLE);
  assert.deepEqual(plan.problems, []);
  assert.equal(plan.add.length, 14);
  assert.deepEqual(plan.subtotals, { informe: 25, pregunta: 20, parcial: 40, examen: 15, concepto: 0 });
  assert.equal(plan.total, 100);
  assert.deepEqual(plan.add[0], { kind: "informe", category_name: "Informes", name: "Informe – P-a", max_points: 5, weight_points: 5, practice_id: "a" });
  assert.deepEqual(plan.add.slice(4).map((entry) => entry.name), [
    "Pregunta 1 – P-a", "Pregunta 2 – P-a", "Pregunta 1 – P-b", "Pregunta 2 – P-b", "Pregunta 1 – P-c",
    "Pregunta 1 – P-d", "Pregunta 2 – P-d", "Parcial 1", "Parcial 2", "Examen",
  ]);
});

test("una práctica en 0 no lleva ítem y un general vacío no crea nada", () => {
  isEmpty(planWith(bookOf()));
  const plan = planWith(bookOf(), { ...GENERAL, "practice.a.informe": "0", "practice.a.count": "0" });
  assert.equal(plan.add.length, 9);
  assert.ok(plan.add.every((entry) => entry.practice_id !== "a"));
  assert.equal(planWith(bookOf(), { "practice.a.informe": "3" }).add.length, 1);
});

test("«Se corrige sobre» vacío usa los puntos; con valor va a todos los nuevos del tipo", () => {
  const plan = planWith(bookOf(), { ...EXAMPLE, "over.pregunta": "10" });
  const scales = (kind) => plan.add.filter((entry) => entry.kind === kind).map((entry) => entry.max_points);
  assert.deepEqual(scales("informe"), [5, 10, 5, 5]);
  assert.deepEqual(scales("pregunta"), Array(7).fill(10));
  assert.deepEqual(scales("parcial"), [20, 20]);
});

test("la vista previa muestra los puntos sin redondear", () => {
  const thirds = planWith(bookOf(), { "parcial.count": "3", "parcial.points": "33.3333", "examen.points": "1234.56" });
  const html = gradePreviewHtml(thirds, { count: 1, points: 12345.678 });
  for (const text of ["Parciales: <strong>99,9999</strong>", "Examen: <strong>1234,56</strong>", ">1334,5599</strong> puntos", "Otros ítems: 12345,678 puntos"]) {
    assert.ok(html.includes(text), `${text} en ${html}`);
  }
  const lost = planWith(bookOf(category("examen", "Examen", [], { equal_items: true, total_points: 1234.56 })), { "examen.points": "1" });
  assert.match(gradePreviewHtml(lost, { count: 0 }), /pierde su total de 1234,56 puntos/);
});

test("«Se corrige sobre» arranca con la escala que comparten los ítems del tipo", () => {
  const scaled = (weight, max_points, practiceId) => ({ ...item(weight, practiceId), max_points });
  const book = bookOf(
    category("informe", "Informes", [scaled(5, 10, "a"), scaled(10, 10, "b"), scaled(3, 7, "archivada")]),
    category("pregunta", "Preguntas", [scaled(2, 2, "a"), scaled(2, 2, "b")]),
    category("parcial", "Parciales", [scaled(20, 100), scaled(20, 50)]),
    category("examen", "Examen", [scaled(15, 100)]),
  );
  const { values } = gradeTableState(book, practices);
  assert.deepEqual(["informe", "pregunta", "parcial", "examen", "concepto"].map((kind) => values[`over.${kind}`]), ["10", "", "", "100", ""]);
  isEmpty(planWith(book));
  const maxOf = (changes) => planWith(book, changes).add.map((entry) => entry.max_points);
  assert.deepEqual(maxOf({ "practice.c.informe": "5" }), [10]);
  assert.deepEqual(maxOf({ "practice.c.informe": "5", "over.informe": "" }), [5]);
});

test("una cantidad de más de 50 se avisa, salvo que los ítems ya existan", () => {
  assert.deepEqual(planWith(bookOf(), { "general.count": "51", "general.points": "1" }).problems, ["General: cantidad de preguntas: tiene que ser un número entero entre 0 y 50."]);
  assert.equal(planWith(bookOf(), { "parcial.count": "50", "parcial.points": "1" }).add.length, 50);
  const book = bookOf(category("parcial", "Parciales", Array.from({ length: 60 }, () => item(1))));
  isEmpty(planWith(book));
  assert.equal(planWith(book, { "parcial.count": "61" }).problems.length, 1);
});

test("pasado el límite de 500 deja de armar ítems, pero los totales quedan bien", () => {
  const rows = Array.from({ length: 30 }, (_, index) => ({ id: `r${index}`, name: `R${index}` }));
  const plan = planWith(bookOf(category("examen", "Final", [])), { "general.count": "50", "general.points": "0.1", "examen.points": "15" }, rows);
  assert.equal(plan.add.length, 501);
  assert.deepEqual([plan.subtotals.pregunta, plan.total], [150, 165]);
  assert.deepEqual(plan.problems, ["Se pueden guardar hasta 500 cambios por vez."]);
  assert.deepEqual(plan.targets, [{ kind: "examen", names: ["Final"] }]);
  assert.match(gradePreviewHtml(plan, { count: 0 }), /Se crean 1501 ítems\./);
  const fits = planWith(bookOf(), { "general.count": "50", "general.points": "1" }, rows.slice(0, 10));
  assert.deepEqual([fits.add.length, fits.problems.length], [500, 0]);
});

test("las sumas no arrastran error de coma flotante", () => {
  const seven = Array.from({ length: 7 }, (_, index) => ({ id: `s${index}`, name: `S${index}` }));
  assert.equal(planWith(bookOf(), { "general.informe": "2.5" }, seven).total, 17.5);
  assert.equal(planWith(bookOf(), { "general.informe": "0.1" }, seven).total, 0.7);
  const plan = planWith(bookOf(), { "general.informe": "2.5" }, seven);
  assert.match(gradePreviewHtml(plan, { count: 0 }), /Total del curso: <strong[^>]*>17,5<\/strong>/);
});

test("reabrir: guardar sin tocar no cambia nada y las celdas iguales al general quedan vacías", () => {
  const book = saved(bookOf(), planWith(bookOf(), EXAMPLE));
  const { values } = gradeTableState(book, practices);
  assert.equal(values["general.informe"], "5");
  assert.equal(values["general.count"], "2");
  assert.equal(values["practice.a.informe"], "");
  assert.equal(values["practice.b.informe"], "10");
  assert.equal(values["practice.c.count"], "1");
  isEmpty(planWith(book));
});

test("cambiar el general solo cambia las prácticas que lo heredan", () => {
  const book = saved(bookOf(), planWith(bookOf(), EXAMPLE));
  const plan = planWith(book, { "general.informe": "6" });
  assert.deepEqual(plan.add, []);
  const reports = book.categories[0].items;
  assert.deepEqual(plan.weights, [0, 2, 3].map((index) => ({ id: reports[index].id, weight_points: 6 })));
  assert.equal(plan.subtotals.informe, 28);
});

test("una práctica recién habilitada arranca en 0 y al vaciar la celda suma sus ítems", () => {
  const book = saved(bookOf(), planWith(bookOf(), EXAMPLE));
  const rows = [...practices, { id: "e", name: "P-e" }];
  const { values } = gradeTableState(book, rows);
  assert.deepEqual([values["practice.e.informe"], values["practice.e.count"], values["practice.e.points"]], ["0", "0", ""]);
  isEmpty(planWith(book, {}, rows));
  assert.deepEqual(
    planWith(book, { "practice.e.informe": "", "practice.e.count": "" }, rows).add.map((entry) => entry.name),
    ["Informe – P-e", "Pregunta 1 – P-e", "Pregunta 2 – P-e"],
  );
});

test("los ítems nuevos toman el primer número libre y no repiten nombres del mismo tipo", () => {
  const book = saved(bookOf(), planWith(bookOf(), EXAMPLE));
  const plan = planWith(book, { "practice.c.count": "3", "parcial.count": "3" });
  assert.deepEqual(plan.add.map((entry) => entry.name), ["Pregunta 2 – P-c", "Pregunta 3 – P-c", "Parcial 3"]);
  assert.deepEqual(plan.add.map((entry) => entry.weight_points), [5, 5, 20]);
  const named = (name, practiceId) => ({ ...item(5, practiceId), name });
  const gaps = bookOf(
    category("pregunta", "Preguntas", [named("Pregunta 2 – P-a", "a"), named("pregunta 1 – P-b", null)]),
    category("parcial", "Parciales", [named("Parcial 2"), named("Parcial 3")]),
    category("informe", "Informes", [named("Informe – P-a", null)]),
    category("otro", "Otros", [named("Parcial 1")]),
  );
  const names = planWith(gaps, { "practice.a.count": "3", "practice.b.count": "2", "parcial.count": "4", "practice.a.informe": "5", "practice.b.informe": "5" })
    .add.map((entry) => entry.name);
  assert.deepEqual(names, [
    "Informe 2 – P-a", "Informe – P-b", "Pregunta 1 – P-a", "Pregunta 3 – P-a", "Pregunta 2 – P-b", "Pregunta 3 – P-b", "Parcial 1", "Parcial 4",
  ]);
  const twins = [{ id: "x", name: "Igual" }, { id: "y", name: "Igual" }];
  assert.deepEqual(planWith(bookOf(), { "general.count": "1", "general.points": "1" }, twins).add.map((entry) => entry.name), ["Pregunta 1 – Igual", "Pregunta 2 – Igual"]);
});

test("en empate, el general es el de la primera práctica", () => {
  const book = bookOf(category("informe", "Informes", [item(8, "b"), item(6, "a")]));
  assert.equal(gradeTableState(book, practices).values["general.informe"], "6");
});

test("los puntajes distintos son de solo lectura y nunca se envían", () => {
  const book = bookOf(
    category("pregunta", "Preguntas", [item(2, "a"), item(2, "b")]),
    category("pregunta", "Extra", [item(3, "a")]),
    category("parcial", "Parciales", [item(10), item(20)]),
  );
  const { mixed } = gradeTableState(book, practices);
  assert.deepEqual([...mixed], ["pregunta.a", "parcial"]);
  isEmpty(planWith(book));
  const plan = planWith(book, { "general.points": "4", "practice.a.count": "9", "practice.a.points": "7", "parcial.count": "5", "parcial.points": "1" });
  assert.deepEqual(plan.add, []);
  assert.deepEqual(plan.weights.map((change) => change.id), [book.categories[0].items[1].id]);
  assert.equal(plan.subtotals.pregunta, 9);
  assert.equal(plan.subtotals.parcial, 30);
  const html = gradeTableHtml(book, gradeTableState(book, practices), practices);
  assert.equal(html.match(/Puntajes distintos: se editan abajo/g).length, 2);
  assert.ok(!html.includes('name="practice.a.count"') && !html.includes('name="parcial.count"'));
});

test("bajar la cantidad o dejar en 0 un ítem existente es un problema", () => {
  const book = saved(bookOf(), planWith(bookOf(), EXAMPLE));
  for (const change of [
    { "practice.c.count": "0" }, { "general.count": "1" }, { "practice.b.informe": "0" }, { "general.informe": "" },
    { "practice.c.points": "0" }, { "parcial.count": "1" }, { "parcial.count": "" }, { "examen.points": "0" }, { "examen.points": "" },
  ]) {
    const plan = planWith(book, change);
    assert.equal(plan.problems.length, 1, JSON.stringify(change));
    assert.match(plan.problems[0], /Para quitar ítems usá el esquema de abajo\./);
    assert.deepEqual([plan.add, plan.weights, plan.total], [[], [], 100]);
  }
});

test("valores fuera de rango, no numéricos o demasiados ítems se avisan antes de enviar", () => {
  for (const change of [
    { "general.informe": "-1" }, { "general.informe": "0.001" }, { "general.informe": "100001" }, { "general.informe": "no es un número" },
    { "practice.a.count": "1.5" }, { "practice.a.count": "51" }, { "practice.a.count": "1e9" }, { "practice.a.count": "2" },
    { "over.examen": "0" }, { "parcial.count": "2" }, { "general.count": "51", "general.points": "1" }, { "parcial.count": "51", "parcial.points": "1" },
  ]) assert.equal(planWith(bookOf(), change).problems.length, 1, JSON.stringify(change));
  assert.match(planWith(bookOf(), { "practice.a.informe": "-1" }).problems[0], /^P-a: puntos del informe: tiene que ser 0 o/);
});

test("puntos sin cantidad se avisan una sola vez; una cantidad 0 es una decisión", () => {
  const problems = (changes, book = bookOf()) => planWith(book, changes).problems;
  assert.deepEqual(problems({ "parcial.points": "20" }), ["Parciales: cantidad: falta indicar cuántos ítems son."]);
  assert.deepEqual(problems({ "general.points": "2" }), ["General: cantidad de preguntas: falta indicar cuántos ítems son."]);
  assert.deepEqual(problems({ "general.points": "2", "practice.a.points": "3" }), ["General: cantidad de preguntas: falta indicar cuántos ítems son."]);
  assert.deepEqual(problems({ "practice.b.points": "3" }), ["P-b: cantidad de preguntas: falta indicar cuántos ítems son."]);
  assert.deepEqual(problems({ "parcial.points": "20", "parcial.count": "0", "general.points": "2", "general.count": "0" }), []);
  assert.deepEqual(problems({ "general.points": "2", ...Object.fromEntries(practices.map(({ id }) => [`practice.${id}.count`, "1"])) }), []);
  const zero = ["P-b: cantidad de preguntas: está en 0, pero la práctica tiene puntos propios. Poné la cantidad o vaciá los puntos."];
  assert.deepEqual(problems({ "practice.b.points": "3" }, bookOf(category("pregunta", "Preguntas", [item(2, "a")]))), zero);
  assert.deepEqual(problems({ "practice.b.points": "3", "practice.b.count": "0" }), zero);
  assert.deepEqual(problems({ "general.points": "3", "general.count": "0", "practice.b.count": "0" }), []);
});

test("un 0 escrito en los puntos de las preguntas quiere decir que la práctica no lleva", () => {
  const plan = planWith(bookOf(), { ...GENERAL, "practice.a.points": "0" });
  assert.deepEqual(plan.problems, []);
  assert.deepEqual([plan.add.filter((entry) => entry.practice_id === "a").length, plan.subtotals.pregunta], [1, 15]);
  isEmpty(planWith(bookOf(), { "general.count": "2", "general.points": "0" }));
  assert.deepEqual(planWith(bookOf(), { "general.count": "2" }).problems, ["General: puntos de cada pregunta: falta indicar cuánto vale."]);
  const own = planWith(bookOf(), { "general.points": "0", "practice.a.count": "2" });
  assert.deepEqual([own.problems, own.add], [["P-a: puntos de cada pregunta: falta indicar cuánto vale."], []]);
  isEmpty(planWith(bookOf(), { "general.points": "0", "practice.a.count": "2", "practice.a.points": "0" }));
  const existing = planWith(bookOf(category("pregunta", "Preguntas", [item(2, "a")])), { "practice.a.points": "0" });
  assert.match(existing.problems[0], /Para quitar ítems/);
});

test("cantidad y puntos de una práctica sin preguntas: crea, avisa o calla en cada combinación", () => {
  const rows = [practices[0]];
  const fields = {
    "P-a: cantidad": "P-a: cantidad de preguntas", "General: cantidad": "General: cantidad de preguntas",
    "P-a: puntos": "P-a: puntos de cada pregunta", "General: puntos": "General: puntos de cada pregunta",
  };
  const sources = [["propio", "0"], ["propio", "2"], ["heredado", ""], ["heredado", "0"], ["heredado", "2"]];
  const matrix = {
    "propio 0": ["calla", "P-a: cantidad", "calla", "calla", "calla"],
    "propio 2": ["calla", "crea", "General: puntos", "P-a: puntos", "crea"],
    "heredado ": ["calla", "P-a: cantidad", "calla", "calla", "General: cantidad"],
    "heredado 0": ["calla", "P-a: cantidad", "calla", "calla", "calla"],
    "heredado 2": ["calla", "crea", "General: puntos", "calla", "crea"],
  };
  const cells = (column, [source, value], hidden) => (source === "propio"
    ? { [`practice.a.${column}`]: value, [`general.${column}`]: hidden }
    : { [`practice.a.${column}`]: "", [`general.${column}`]: value });
  for (const count of sources) {
    sources.forEach((points, index) => {
      for (const hiddenCount of count[0] === "propio" ? ["", "0", "3"] : [""]) {
        for (const hiddenPoints of points[0] === "propio" ? ["", "0", "3"] : [""]) {
          const plan = planWith(bookOf(), { ...cells("count", count, hiddenCount), ...cells("points", points, hiddenPoints) }, rows);
          let expected = matrix[count.join(" ")][index];
          if (count.join(" ") === "heredado " && points.join(" ") === "propio 2" && hiddenPoints === "3") expected = "General: cantidad";
          const where = `cantidad ${count.join(" ")} (general ${hiddenCount}), puntos ${points.join(" ")} (general ${hiddenPoints})`;
          assert.equal(plan.add.length, expected === "crea" ? 2 : 0, where);
          assert.equal(plan.problems.length, expected in fields ? 1 : 0, where);
          if (expected in fields) assert.ok(plan.problems[0].startsWith(`${fields[expected]}: `), `${where}: ${plan.problems[0]}`);
        }
      }
    });
  }
  const existing = planWith(bookOf(category("pregunta", "Preguntas", [item(2, "a")])), { "general.count": "0", "practice.a.points": "3" }, rows);
  assert.equal(existing.problems.length, 1);
  assert.match(existing.problems[0], /Para quitar ítems/);
});

test("una pregunta nueva va a la categoría que ya tiene las de su práctica", () => {
  const equal = { equal_items: true, total_points: 10 };
  const book = bookOf(
    category("pregunta", "Preguntas", [item(10, "b")], equal),
    category("pregunta", "Taller", [item(2, "a")]),
    category("pregunta", "Repetida", [item(2, "a")]),
  );
  const own = planWith(book, { "practice.a.count": "3" });
  assert.deepEqual([own.add.length, own.converts, own.targets], [1, [], [{ kind: "pregunta", names: ["Taller"] }]]);
  assert.match(gradePreviewHtml(own, { count: 0 }), /Las preguntas nuevas van a la categoría «Taller»\./);
  const both = planWith(book, { "practice.a.count": "3", "practice.c.count": "1", "practice.c.points": "2" });
  assert.deepEqual(both.targets, [{ kind: "pregunta", names: ["Preguntas", "Taller"] }]);
  assert.deepEqual(both.converts.map((entry) => entry.name), ["Preguntas"]);
  assert.match(gradePreviewHtml(both, { count: 0 }), /van a las categorías «Preguntas» y «Taller», según la práctica\./);
  assert.deepEqual(planWith(book, { "practice.c.count": "1", "practice.c.points": "2" }).targets, []);
});

test("con varios exámenes o conceptos la etiqueta aclara que los puntos son de cada uno", () => {
  const htmlOf = (...items) => {
    const book = bookOf(category("examen", "Examen", items));
    return gradeTableHtml(book, gradeTableState(book, practices), practices);
  };
  assert.match(htmlOf(item(10), item(10)), /<label>Examen \(2 ítems\): puntos de cada uno </);
  assert.match(htmlOf(item(10)), /<label>Examen: puntos </);
});

test("el resumen omite lo que es 0", () => {
  const summary = (creates, weights) => {
    const html = gradePreviewHtml({ ...planWith(bookOf()), creates, weights: Array(weights).fill({}) }, { count: 0 });
    return html.match(/data-grade-table-summary>([^<]*)</)[1];
  };
  assert.equal(summary(28, 0), "Se crean 28 ítems.");
  assert.equal(summary(1, 0), "Se crea 1 ítem.");
  assert.equal(summary(0, 1), "Cambia 1 puntaje.");
  assert.equal(summary(0, 3), "Cambian 3 puntajes.");
  assert.equal(summary(1, 2), "Se crea 1 ítem y cambian 2 puntajes.");
  assert.equal(summary(0, 0), "No hay cambios para guardar.");
});

test("una categoría de ítems iguales se convierte solo si se la toca", () => {
  const share = 10 / 3;
  const book = bookOf(
    category("pregunta", "Preguntas", ["a", "b", "c"].map((id) => item(share, id)), { equal_items: true, total_points: 10 }),
    category("examen", "Final", [], { equal_items: true, total_points: 30 }),
  );
  isEmpty(planWith(book));
  assert.deepEqual(planWith(book, { "general.informe": "5" }).converts, []);
  assert.deepEqual(planWith(book, { "practice.a.points": "4" }).converts, [{ id: "cat-Preguntas", name: "Preguntas", lost_total: null }]);
  assert.equal(planWith(book, { "practice.d.count": "" }).converts.length, 1);
  const exam = planWith(book, { "examen.points": "15" });
  assert.deepEqual(exam.converts, [{ id: "cat-Final", name: "Final", lost_total: 30 }]);
  const html = gradePreviewHtml(exam, { count: 0 });
  assert.match(html, /El examen nuevo va a la categoría «Final»\./);
  assert.match(html, /Final deja de repartirse en partes iguales y pierde su total de 30 puntos/);
});

test("los ítems que la tabla no muestra cuentan en el total", () => {
  const book = bookOf(
    category("informe", "Informes", [item(5, "a"), item(7, "archivada"), item(1)]),
    category("otro", "Otros", [item(2.5)]),
  );
  assert.deepEqual(gradeTableState(book, practices).others, { count: 3, points: 10.5 });
  const plan = planWith(book);
  isEmpty(plan);
  assert.equal(plan.total, 15.5);
  assert.match(gradePreviewHtml(plan, { count: 3, points: 10.5 }), /Otros ítems: 10,5 puntos/);
});

test("el pedido lleva todos los ítems vistos con su aporte exacto", () => {
  const book = bookOf(category("informe", "Informes", [item(10 / 3, "archivada", "x")]), category("otro", "Otros", [item(1, undefined, "y")]));
  assert.deepEqual(gradeTableRequest(book, { add: [], weights: [] }).expected, [
    { id: "x", weight_points: 10 / 3, practice_id: "archivada", kind: "informe" },
    { id: "y", weight_points: 1, practice_id: null, kind: "otro" },
  ]);
});

test("redibujar con cambios sin guardar conserva qué celdas heredan del general", () => {
  const before = bookOf(category("informe", "Informes", [item(5, "a", "a1"), item(5, "b", "b1"), item(7, "c", "c1")]));
  const drawn = gradeTableState(before, practices);
  const after = bookOf(category("informe", "Informes", [item(7, "a", "a1"), item(7, "c", "c1")]));
  const { values } = gradeTableState(after, practices, drawn);
  assert.equal(values["general.informe"], "5");
  assert.equal(values["practice.a.informe"], "7");
  assert.equal(values["practice.b.informe"], "0");
  assert.equal(values["practice.c.informe"], "7");
  assert.equal(values["practice.d.informe"], "0");
  isEmpty(gradeTablePlan(after, practices, { ...values, "general.informe": "6" }));

  const created = gradeTableState(after, practices, gradeTableState(bookOf(), practices)).values;
  const plan = gradeTablePlan(after, practices, { ...created, "general.informe": "5" });
  assert.deepEqual(plan.add.map((entry) => entry.practice_id), ["b", "d"]);
  assert.deepEqual(plan.weights, []);
});

test("los nombres se escapan y sin prácticas quedan parciales, examen y concepto", () => {
  const rows = [{ id: "x", name: '<img src=x onerror="1">' }];
  const html = gradeTableHtml(bookOf(), gradeTableState(bookOf(), rows), rows);
  assert.ok(!html.includes("<img"));
  assert.match(html, /aria-label="&lt;img/);
  const bad = gradePreviewHtml(planWith(bookOf(), { "practice.x.informe": "-1" }, rows), { count: 0 });
  assert.ok(bad.includes("&lt;img") && !bad.includes("<img"));
  const none = gradeTableHtml(bookOf(), gradeTableState(bookOf(), []), []);
  assert.match(none, /Este curso todavía no tiene prácticas publicadas\./);
  assert.ok(!none.includes("<table"));
  for (const name of ["parcial.count", "examen.points", "concepto.points"]) assert.ok(none.includes(`name="${name}"`));
  assert.equal(planWith(bookOf(), { "concepto.points": "5" }, []).add.length, 1);
});
