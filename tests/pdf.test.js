import test from "node:test";
import assert from "node:assert/strict";
import { domToPdf, downloadPdf, loadPdfMake, pdfDocument, pdfFileName } from "../static/pdf.js";

const text = (value) => ({ nodeType: 3, textContent: value, childNodes: [] });
const el = (tag, attrs = {}, ...childNodes) => ({
  nodeType: 1,
  tagName: tag.toUpperCase(),
  childNodes: childNodes.map((child) => (typeof child === "string" ? text(child) : child)),
  getAttribute: (name) => attrs[name] ?? null,
  hasAttribute: (name) => name in attrs,
  classList: { contains: (name) => (attrs.class ?? "").split(" ").includes(name) },
});
const row = (tag, ...cells) => el("tr", {}, ...cells.map((cell) => el(tag, {}, cell)));

test("pdfFileName une las partes, saltea las vacías y limpia los caracteres inválidos", () => {
  assert.equal(pdfFileName("entrega", "Fluidos I", "Grupo 1"), "entrega-Fluidos I-Grupo 1.pdf");
  assert.equal(pdfFileName("libreta", "A/B", ""), "libreta-A-B.pdf");
  assert.equal(pdfFileName("notas", 'a<b>:"\\|?*\n\tc'), "notas-a-b---------c.pdf");
});

test("pdfDocument arma la hoja A4 con encabezado y pie", () => {
  const options = { title: "T", header: "Física (2026)", content: [], now: new Date("2026-12-21T18:02:00Z") };
  const dd = pdfDocument(options);
  assert.equal(dd.pageSize, "A4");
  assert.equal(dd.pageOrientation, "portrait");
  assert.equal(dd.info.title, "T");
  assert.deepEqual(dd.defaultStyle, { font: "Roboto", fontSize: 9 });
  assert.deepEqual(dd.footer(2, 5).columns.map((c) => c.text), ["Generado 21/12/2026 15:02", "Página 2 de 5"]);
  assert.deepEqual(dd.header(1, 5).columns.map((c) => c.text), ["Física (2026)", "Quantify"]);
  assert.equal(pdfDocument({ ...options, orientation: "landscape" }).pageOrientation, "landscape");
  const night = pdfDocument({ ...options, now: new Date("2027-01-01T01:30:00Z") });
  assert.equal(night.footer(1, 1).columns[0].text, "Generado 31/12/2026 22:30");
});

test("domToPdf convierte títulos y tablas y saltea controles y lo oculto", () => {
  const nodes = domToPdf(
    el("div", {},
      el("h3", {}, " Resultados "),
      el("div", { class: "data-table-wrap" },
        el("table", {},
          el("thead", {}, row("th", "Magnitud", "Valor")),
          el("tbody", {}, row("td", "a", "1"), row("td", "b", el("b", {}, "2 ", el("i", {}, "± 0,1"))), row("td", "c", "3")))),
      el("button", {}, "Guardar"),
      el("div", { hidden: "" }, "secreto"),
      el("p", { class: "x hidden" }, "secreto"),
      el("p", { "data-pdf-skip": "" }, "secreto")),
  );
  assert.equal(nodes.length, 2);
  assert.deepEqual(nodes[0], { text: "Resultados", style: "h3" });
  const { table, layout } = nodes[1];
  assert.equal(layout, "lightHorizontalLines");
  assert.equal(table.headerRows, 1);
  assert.equal(table.dontBreakRows, true);
  assert.equal(table.widths.length, 2);
  assert.equal(table.body.length, 4);
  assert.deepEqual(table.body[0][0], { text: "Magnitud", bold: true });
  assert.equal(table.body[2][1].text, "2 ± 0,1");
});

test("domToPdf: tabla sin thead, y tabla vacía", () => {
  const [node] = domToPdf(el("div", {}, el("table", {}, el("tbody", {}, row("td", "a", "b")))));
  assert.equal(node.table.headerRows, 0);
  assert.deepEqual(domToPdf(el("div", {}, el("table", {}))), []);
});

test("domToPdf respeta colspan y rowspan en encabezados de dos filas", () => {
  const [{ table }] = domToPdf(
    el("table", {},
      el("thead", {},
        el("tr", {}, el("th", { rowspan: "2" }, "Resultado"), el("th", { colspan: "2" }, "App")),
        row("th", "Valor", "t")),
      el("tbody", {}, row("td", "g", "9,8", "1"), el("tr", {}, el("td", { colspan: "3" }, "Sin datos")))),
  );
  assert.equal(table.headerRows, 2);
  assert.ok(table.body.every((cells) => cells.length === 3));
  assert.equal(table.body[0][0].rowSpan, 2);
  assert.equal(table.body[0][1].colSpan, 2);
  assert.deepEqual(table.body[1].map((cell) => cell.text), ["", "Valor", "t"]);
  assert.equal(table.body[3][0].colSpan, 3);
});

test("domToPdf conserva subíndices, exponentes, saltos del comentario y contenido plegado", () => {
  const texts = (root) => domToPdf(root).map((node) => node.text);
  assert.deepEqual(texts(el("div", {}, el("p", {}, "τ", el("sub", {}, "c"), " en 10", el("sup", {}, "2")))), [
    [{ text: "τ" }, { text: "c", sub: true }, { text: " en 10" }, { text: "2", sup: true }],
  ]);
  assert.deepEqual(texts(el("div", {}, el("p", { class: "teacher-comment-body" }, "uno\ndos"), el("p", {}, "tres\n   cuatro"))), ["uno\ndos", "tres cuatro"]);
  assert.deepEqual(texts(el("details", {}, el("summary", {}, "Detalle"), el("p", {}, "adentro"))), ["Detalle", "adentro"]);
  assert.deepEqual(texts(el("div", { class: "warnings" }, el("strong", {}, "Advertencias"), el("span", {}, "a"), el("span", {}, "b"))), ["Advertencias", "a", "b"]);
  assert.deepEqual(texts(el("p", {}, "✓ compatibles, Ana ★")), ["√ compatibles, Ana *"]);
});

const field = (tag, attrs, props) => Object.assign(el(tag, attrs), props);
const texts = (root) => domToPdf(root).map((node) => node.text);

test("domToPdf imprime el valor de los campos de un formulario, no sus botones", () => {
  const form = el("form", {},
    el("p", {}, "Valor", field("input", { type: "text" }, { value: "1,23" }), "kg"),
    el("p", {}, "U", field("input", { type: "number" }, { value: "0.05" })),
    el("p", {}, "Estado", field("select", {}, { selectedOptions: [{ textContent: " Aprobada " }] })),
    field("textarea", {}, { value: "uno\ndos" }),
    el("p", {}, field("input", { type: "checkbox" }, { value: "on", checked: true }), "Ausente"),
    el("p", {}, field("input", { type: "checkbox" }, { value: "on", checked: false }), "Final"),
    ...["hidden", "submit", "file", "password"].map((type) => field("input", { type }, { value: "secreto" })),
    el("button", {}, "Guardar"));
  assert.deepEqual(texts(el("div", {}, form)), ["Valor 1,23 kg", "U 0,05", "Estado Aprobada", "uno\ndos", "√ Ausente", "Final"]);
  const [{ table }] = domToPdf(el("table", {}, el("tr", {}, el("td", {}, field("input", {}, { value: "1,23" })))));
  assert.equal(table.body[0][0].text, "1,23");
});

test("domToPdf separa en otra línea lo que se muestra como bloque", () => {
  const small = Object.assign(el("small", {}, "ana@x.com"), { style: { display: "block" } });
  const [{ table }] = domToPdf(el("table", {}, el("tr", {}, el("th", {}, "Ana Pérez", small), el("td", {}, el("div", {}, "a"), " ", el("div", {}, "b")))));
  assert.equal(table.body[0][0].text, "Ana Pérez\nana@x.com");
  assert.equal(table.body[0][1].text, "a\nb");
  assert.deepEqual(texts(el("p", {}, "Ana ", el("small", {}, "docente"))), ["Ana docente"]);
});

test("domToPdf saltea lo que el CSS no muestra", (t) => {
  globalThis.getComputedStyle = (node) => ({ display: node.classList.contains("manager-only") ? "none" : "inline" });
  t.after(() => delete globalThis.getComputedStyle);
  assert.deepEqual(texts(el("div", {}, el("p", { class: "manager-only" }, "secreto"), el("p", {}, "a", el("span", { class: "manager-only" }, "secreto")))), ["a"]);
});

test("los símbolos que Roboto no tiene se reemplazan en el texto, el encabezado y el título", () => {
  assert.deepEqual(texts(el("p", {}, "a → b ← c ⇒ d, vₓ, tₘₐₓ, x\u0304, y\u0304, cafe\u0301, m₁")), ["a -> b <- c => d, v_x, t_max, x, y, café, m₁"]);
  const dd = pdfDocument({ title: "A → B", header: "Curso ★", content: [] });
  assert.equal(dd.header().columns[0].text, "Curso *");
  assert.equal(dd.info.title, "A -> B");
});

test("pdfDocument achica las tablas anchas para que entren en la hoja", () => {
  const table = (columns) => domToPdf(el("table", {},
    el("thead", {}, row("th", ...Array.from({ length: columns }, (_, i) => `Columna ${i}`))),
    el("tbody", {}, row("td", ...Array.from({ length: columns }, () => "9,81 ± 0,05")))));
  const fitted = (columns, orientation) => pdfDocument({ title: "", header: "", orientation, content: table(columns) }).content[0];
  const width = ({ table: { widths }, layout }) =>
    widths.reduce((sum, value, i) => sum + value + layout.paddingLeft(i) + layout.paddingRight(i), 0);

  assert.deepEqual(fitted(3).table.widths, ["auto", "auto", "auto"]);
  assert.equal(fitted(3).fontSize, undefined);
  const wide = fitted(20);
  assert.equal(wide.fontSize, 6);
  assert.ok(wide.table.widths.every(Number.isFinite));
  assert.ok(width(wide) <= 515.29, String(width(wide)));
  assert.equal(wide.table.headerRows, 1);
  assert.ok(fitted(10).fontSize > 6);
  assert.ok(width(fitted(20, "landscape")) <= 761.9);
});

test("downloadPdf carga pdfmake una vez, reintenta si falló y rehabilita el botón", async (t) => {
  const scripts = [];
  let fail = true;
  const pdfMake = {
    setUrlAccessPolicy: (policy) => assert.equal(policy("https://x"), false),
    createPdf: () => ({ getBlob: async () => new Blob(["%PDF-"]) }),
  };
  const saved = [];
  const link = { click: () => saved.push(link.download), remove() {} };
  globalThis.window = {};
  globalThis.document = {
    createElement: (tag) => (tag === "a" ? link : { remove() {} }),
    head: {
      append(script) {
        scripts.push(script.src.split("/").pop());
        queueMicrotask(() => {
          if (fail) return script.onerror();
          window.pdfMake = pdfMake;
          script.onload();
        });
      },
    },
    body: { append() {} },
  };
  t.mock.timers.enable({ apis: ["setTimeout"] });
  t.after(() => {
    delete globalThis.window;
    delete globalThis.document;
  });

  const button = { disabled: false };
  assert.deepEqual(scripts, []);
  const failed = downloadPdf(button, () => ({}), "a.pdf");
  assert.equal(button.disabled, true);
  await assert.rejects(failed, { message: "No se pudo cargar el generador de PDF." });
  assert.equal(button.disabled, false);

  fail = false;
  scripts.length = 0;
  await Promise.all([loadPdfMake(), loadPdfMake()]);
  await downloadPdf(button, () => ({}), "b.pdf");
  assert.deepEqual(scripts, ["pdfmake.min.js", "vfs_fonts.js"]);
  assert.deepEqual(saved, ["b.pdf"]);
  assert.equal(button.disabled, false);
});
