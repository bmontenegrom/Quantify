import { test } from "node:test";
import assert from "node:assert/strict";
import {
  columnSections,
  fixedGivenHtml,
  instrumentSelectorsHtml,
  retiredInstrumentNote,
  inputUnits,
  unitSelectHtml,
  unitConversion,
  toDeclaredUnit,
  fromDeclaredUnit,
  restoreUnitChoices,
  isFixedGiven,
  appreciationField,
  appreciationPayload,
  appreciationValidity,
  rememberTyped,
  typedFor,
  savedAppreciation,
  lostAppreciationNote,
} from "../static/forms-shared.js";
import { state } from "../static/state.js";

test("columnSections: solo las secciones con columnas de la serie y sin magnitudes compartidas", () => {
  const definition = {
    quantities: [
      { symbol: "x", per_point: true, is_given: false },
      { symbol: "L", per_point: false, is_given: false },
      { symbol: "g0", per_point: true, is_given: true },
    ],
  };
  const sections = [
    { title: "Barrido", symbols: ["x"] },
    { title: "Mixta", symbols: ["x", "L"] },
    { title: "Dato", symbols: ["g0"] },
    { title: "Final", symbols: [] },
    { id: "p", series: true },
  ];
  assert.deepEqual(
    columnSections(definition, sections).map((s) => s.title),
    ["Barrido"],
  );
});

test("instrumentSelectorsHtml: filtra por magnitud y solo preselecciona el cronómetro si se pide", () => {
  const instruments = [
    { id: "regla", name: "Regla", quantity: "longitud" },
    { id: "crono", name: "Cronómetro", quantity: "tiempo" },
    { id: "reloj", name: "Reloj", quantity: "tiempo" },
  ];
  const q = { quantity: "tiempo" };
  const plain = instrumentSelectorsHtml(instruments, q);
  assert.ok(!plain.includes("regla"));
  assert.ok(plain.includes('value="reloj"'));
  assert.ok(!plain.includes("selected"));
  assert.ok(instrumentSelectorsHtml(instruments, q, true).includes('value="crono" selected'));
});

test("retiredInstrumentNote: avisa si el instrumento o la escala guardados ya no están", () => {
  const instruments = [{ id: "regla", scales: [{ id: "mm" }] }];
  assert.equal(retiredInstrumentNote(instruments, { instrument_id: null }), null);
  assert.equal(retiredInstrumentNote(instruments, { instrument_id: "regla", scale_id: "mm" }), null);
  assert.match(retiredInstrumentNote(instruments, { instrument_id: "calibre" }), /instrumento/);
  assert.match(retiredInstrumentNote(instruments, { instrument_id: "regla", scale_id: "cm" }), /única que queda/);
  const twoScales = [{ id: "regla", scales: [{ id: "mm" }, { id: "dm" }] }];
  assert.match(retiredInstrumentNote(twoScales, { instrument_id: "regla", scale_id: "cm" }), /Elegí otra/);
  const noScales = [{ id: "regla", scales: [] }];
  assert.match(retiredInstrumentNote(noScales, { instrument_id: "regla", scale_id: "cm" }), /ya no tiene escalas/);
});

test("unidades de entrada: las del servidor, o la declarada sola", () => {
  state.practiceForm = {
    definition: { resolved: { input_units: { L: [{ label: "cm", factor: 1, offset: 0 }, { label: "mm", factor: 0.1, offset: 0 }] } } },
  };
  assert.deepEqual(inputUnits("L", "cm").map((u) => u.label), ["cm", "mm"]);
  assert.deepEqual(inputUnits("x", "s"), [{ label: "s", factor: 1, offset: 0 }]);
  state.practiceForm = null;
});

test("unitSelectHtml: desplegable con 2 o más unidades, texto con una", () => {
  const select = unitSelectHtml([
    { label: "cm", factor: 1, offset: 0 },
    { label: "mm", factor: 0.1, offset: 0 },
  ]);
  assert.match(select, /<select class="unit-select"/);
  assert.match(select, /<option value="0" data-factor="1" data-offset="0" selected>cm<\/option>/);
  assert.match(select, /data-factor="0.1"/);
  assert.match(unitSelectHtml([{ label: "s", factor: 1, offset: 0 }]), /<span class="replica-unit">/);
  assert.equal(unitSelectHtml([{ label: "s", factor: 1, offset: 0 }], { text: false }), "");
});

test("unitConversion: factor y desplazamiento de la unidad elegida, o ninguno", () => {
  const wrap = (dataset) => ({ querySelector: () => (dataset ? { selectedOptions: [{ dataset }] } : null) });
  assert.deepEqual(unitConversion(wrap({ factor: "0.1", offset: "0" })), { factor: 0.1, offset: 0 });
  assert.deepEqual(unitConversion(wrap({ factor: "1", offset: "273.15" })), { factor: 1, offset: 273.15 });
  assert.deepEqual(unitConversion(wrap(null)), { factor: 1, offset: 0 });
  assert.deepEqual(unitConversion(null), { factor: 1, offset: 0 });
});

test("toDeclaredUnit: convierte sin ruido de coma flotante y la U ignora el desplazamiento", () => {
  const wrap = (factor, offset) => ({ querySelector: () => ({ selectedOptions: [{ dataset: { factor, offset } }] }) });
  assert.equal(toDeclaredUnit("3", wrap("0.1", "0")), 0.3);
  assert.equal(toDeclaredUnit("20", wrap("1", "273.15")), 293.15);
  assert.equal(toDeclaredUnit("0.5", wrap("1", "273.15"), { uncertainty: true }), 0.5);
  assert.ok(Number.isNaN(toDeclaredUnit("abc", wrap("1", "0"))));
});

test("fromDeclaredUnit deshace toDeclaredUnit, con la U sin desplazamiento", () => {
  assert.equal(fromDeclaredUnit(1, { factor: 0.01, offset: 0 }), 100);
  assert.equal(fromDeclaredUnit(293.15, { factor: 1, offset: 273.15 }), 20);
  assert.equal(fromDeclaredUnit(0.5, { factor: 1, offset: 273.15 }, { uncertainty: true }), 0.5);
  assert.equal(fromDeclaredUnit(0.116666666666667, { factor: 1 / 60, offset: 0 }), 7);
  assert.equal(fromDeclaredUnit(273.25, { factor: 1, offset: 273.15 }), 0.1);
  assert.equal(fromDeclaredUnit(255.372222222222, { factor: 5 / 9, offset: 459.67 * (5 / 9) }), 0);
  assert.equal(fromDeclaredUnit(0.3333333333333, { factor: 1, offset: 0 }), 0.3333333333333);
});

test("restoreUnitChoices: una U de temperatura en °C vuelve sin el desplazamiento", () => {
  const holder = { dataset: { quantityId: "T" } };
  const field = (cls, value) => {
    const input = { value, classList: [cls], dataset: {} };
    const select = {
      selectedIndex: 0,
      options: [{ dataset: { factor: "1", offset: "0" } }, { dataset: { factor: "1", offset: "273.15" } }],
      get selectedOptions() { return [this.options[this.selectedIndex]]; },
      closest: (sel) => (sel.includes(".replica-input-wrap") ? wrap : holder),
      dispatchEvent() {},
    };
    const wrap = {
      querySelector: (sel) => (sel === ".unit-select" ? select : sel === '[class$="-u"]' && cls.endsWith("-u") ? input : null),
      querySelectorAll: () => [input],
    };
    return { input, select };
  };
  const value = field("measure-given-value", "293.15");
  const u = field("measure-given-u", "0.5");
  const container = { querySelectorAll: () => [value.select, u.select] };
  const units = { T: [{ label: "K", factor: 1, offset: 0 }, { label: "°C", factor: 1, offset: 273.15 }] };
  restoreUnitChoices(container, { units: { "T|v|0": "°C", "T|u|0": "°C" }, inputUnits: units }, units);
  assert.equal(value.input.value, 20);
  assert.equal(u.input.value, 0.5);
  assert.equal(u.select.selectedIndex, 1);
});

test("isFixedGiven: un dato fijo sin valor se carga como cualquier dato", () => {
  assert.equal(isFixedGiven({ is_given: true, fixed: true, default_value: 0 }), true);
  assert.equal(isFixedGiven({ is_given: true, fixed: true, default_value: null }), false);
  assert.equal(isFixedGiven({ is_given: true, fixed: false, default_value: 1 }), false);
});

test("fixedGivenHtml muestra el k con el que la cátedra dio la U", () => {
  const q = { id: "q", is_given: true, fixed: true, has_uncertainty: true, default_value: 1, default_u: 0.002, given_k: 1.96, unit: "" };
  assert.ok(fixedGivenHtml(q, "d").includes("± 0,002 (k = 1,96)"));
});

test("appreciationField solo aparece con escalas de apreciación", () => {
  assert.equal(appreciationField({ b_model: "resolucion", unit: "mm", appreciation: null }, ""), null);
  const scale = { b_model: "apreciacion", unit: "g/cm3", appreciation: 0.001 };
  assert.deepEqual(appreciationField(scale, ""), { unit: "g/cm3", placeholder: 0.001, value: 0.001 });
  assert.equal(appreciationField(scale, "0.002").value, 0.002);
  const noAppreciation = { b_model: "apreciacion", unit: "mm", appreciation: null, step: 0.5 };
  assert.deepEqual(appreciationField(noAppreciation, ""), { unit: "mm", placeholder: 0.5, value: 0.5 });
});

test("appreciationPayload solo manda una apreciación distinta de la escala", () => {
  const scale = { b_model: "apreciacion", unit: "g/cm3", appreciation: 0.001 };
  assert.equal(appreciationPayload(scale, "0.001"), null);
  assert.equal(appreciationPayload(scale, ""), null);
  assert.equal(appreciationPayload(scale, "0.002"), 0.002);
  assert.equal(appreciationPayload(scale, "0"), 0);
  assert.equal(appreciationPayload(scale, "-1"), -1);
  assert.equal(appreciationPayload(scale, "abc"), null);
  assert.equal(appreciationPayload({ b_model: "resolucion", unit: "mm", appreciation: 0.001 }, "0.002"), null);
  const byStep = { b_model: "apreciacion", unit: "mm", appreciation: null, step: 0.5 };
  assert.equal(appreciationPayload(byStep, "0.5"), null);
  assert.equal(appreciationPayload(byStep, "0.2"), 0.2);
});

test("rememberTyped guarda la apreciación escrita por escala: A→B→A conserva ambas", () => {
  let memory = rememberTyped(undefined, "A", "0.005");
  memory = rememberTyped(memory, "B", "0.02");
  assert.equal(typedFor(memory, "A"), "0.005");
  assert.equal(typedFor(memory, "B"), "0.02");
  assert.equal(typedFor(memory, "C"), null);
  assert.equal(typedFor(undefined, "A"), null);
});

test("savedAppreciation solo restaura la apreciación guardada en su misma escala", () => {
  const saved = { scale_id: "A", appreciation: 0.002, appreciation_unit: "mm" };
  assert.equal(savedAppreciation(saved, { id: "A", unit: "mm" }), 0.002);
  assert.equal(savedAppreciation(saved, { id: "B", unit: "mm" }), null);
  assert.equal(savedAppreciation(saved, { id: "A", unit: "cm" }), null);
  assert.equal(savedAppreciation({ ...saved, appreciation: null }, { id: "A", unit: "mm" }), null);
  assert.equal(savedAppreciation({ scale_id: null, appreciation: null }, null), null);
});

test("lostAppreciationNote dice el valor y la unidad originales", () => {
  assert.equal(
    lostAppreciationNote({ appreciation: 0.002, appreciation_unit: "g/cm3" }),
    "Tu apreciación anterior (0,002 g/cm3) no se recuperó porque la escala cambió. Revisala antes de guardar.",
  );
  assert.match(lostAppreciationNote({ appreciation: 0.5, appreciation_unit: null }), /\(0,5\)/);
  assert.equal(lostAppreciationNote({ appreciation: null }), null);
});

test("appreciationValidity marca inválida una apreciación que no es mayor que 0", () => {
  const message = "La apreciación tiene que ser un número mayor que 0.";
  assert.equal(appreciationValidity("0", true), message);
  assert.equal(appreciationValidity("-1", true), message);
  assert.equal(appreciationValidity("0.002", true), "");
  assert.equal(appreciationValidity("", true), "");
  assert.equal(appreciationValidity("0", false), "");
  assert.equal(appreciationValidity("-1", false), "");
});

test("una escala con apreciación inválida usa el paso y no manda nada si no se toca", () => {
  for (const appreciation of [0, -1]) {
    const scale = { b_model: "apreciacion", unit: "mm", appreciation, step: 0.5 };
    assert.deepEqual(appreciationField(scale, ""), { unit: "mm", placeholder: 0.5, value: 0.5 });
    assert.equal(appreciationPayload(scale, "0.5"), null);
    assert.equal(appreciationValidity("0.5", true), "");
    assert.equal(appreciationPayload(scale, "0"), 0);
    assert.equal(appreciationPayload(scale, "0.2"), 0.2);
  }
});
