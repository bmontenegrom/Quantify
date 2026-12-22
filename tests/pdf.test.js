import test from "node:test";
import assert from "node:assert/strict";
import { formatDate } from "../static/lib.js";
import { domToPdf, downloadPdf, insertAfterTitle, loadPdfMake, pdfDocument, pdfFileName, svgLabel } from "../static/pdf.js";

const text = (value) => ({ nodeType: 3, textContent: value, childNodes: [] });
const el = (tag, attrs = {}, ...childNodes) => ({
  nodeType: 1,
  tagName: tag.toUpperCase(),
  childNodes: childNodes.map((child) => (typeof child === "string" ? text(child) : child)),
  isConnected: true,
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
  assert.deepEqual(dd.defaultStyle, { font: "DejaVuSans", fontSize: 9 });
  assert.deepEqual(dd.footer(2, 5).columns.map((c) => c.text), [`Generado ${formatDate(options.now)}`, "Página 2 de 5"]);
  assert.deepEqual(dd.header(1, 5).columns.map((c) => c.text), ["Física (2026)", "Quantify"]);
  assert.equal(pdfDocument({ ...options, orientation: "landscape" }).pageOrientation, "landscape");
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
  const preWrap = (value) => Object.assign(el("p", {}, value), { style: { whiteSpace: "pre-wrap" } });
  assert.deepEqual(texts(el("div", {}, el("p", {}, "τ", el("sub", {}, "c"), " en 10", el("sup", {}, "2")))), [
    [{ text: "τ" }, { text: "c", sub: true }, { text: " en 10" }, { text: "2", sup: true }],
  ]);
  assert.deepEqual(texts(el("div", {}, preWrap("uno\ndos"), el("p", {}, "tres\n   cuatro"))), ["uno\ndos", "tres cuatro"]);
  assert.deepEqual(texts(el("details", {}, el("summary", {}, "Detalle"), el("p", {}, "adentro"))), ["Detalle", "adentro"]);
  assert.deepEqual(texts(el("div", { class: "warnings" }, el("strong", {}, "Advertencias"), el("span", {}, "a"), el("span", {}, "b"))), ["Advertencias", "a", "b"]);
  assert.deepEqual(texts(el("p", {}, "✓ compatibles, Ana ★")), ["✓ compatibles, Ana ★"]);
});

const field = (tag, attrs, props) => Object.assign(el(tag, attrs), props);
const texts = (root) => domToPdf(root).map((node) => node.text);

test("domToPdf imprime el valor guardado de los campos, no el borrador ni los botones", () => {
  const form = el("form", {},
    el("p", {}, "Valor", field("input", { type: "text" }, { defaultValue: "1,23", value: "borrador" }), "kg"),
    el("p", {}, "U", field("input", { type: "number" }, { defaultValue: "0.05", value: "borrador" })),
    el("p", {}, "Estado", field("select", {}, { options: [{ textContent: "Pendiente" }, { textContent: " Aprobada ", defaultSelected: true }] })),
    el("p", {}, "Tipo", field("select", {}, { options: [{ textContent: "Parcial" }, { textContent: "Otro" }] })),
    field("textarea", {}, { defaultValue: "uno\ndos", value: "borrador" }),
    el("p", {}, field("input", { type: "checkbox" }, { defaultChecked: true, checked: false }), "Ausente"),
    el("p", {}, field("input", { type: "checkbox" }, { defaultChecked: false, checked: true }), "Final"),
    el("p", {}, field("input", { type: "radio" }, { defaultChecked: true, checked: false }), "Uno", field("input", { type: "radio" }, { defaultChecked: false, checked: true }), "Dos"),
    ...["hidden", "submit", "file", "password"].map((type) => field("input", { type }, { defaultValue: "secreto", value: "borrador" })),
    el("button", {}, "Guardar"));
  assert.deepEqual(texts(el("div", {}, form)), ["Valor 1,23 kg", "U 0,05", "Estado Aprobada", "Tipo Parcial", "uno\ndos", "☑ Ausente", "☐ Final", "☑ Uno ☐ Dos"]);
  const [{ table }] = domToPdf(el("table", {}, el("tr", {}, el("td", {}, field("input", {}, { defaultValue: "1,23", value: "borrador" })))));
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

test("los símbolos que la fuente tiene se conservan y los que no se reemplazan", () => {
  const symbols = "x\u0304 ȳ ∝ ⊥ ≡ ∥ → ✓ ✗ ⅔ ℏ vₓ «»";
  assert.deepEqual(texts(el("p", {}, `${symbols} cafe\u0301 ✅ ❌ ⭐`)), [`${symbols} café ✓ ✗ ★`]);
  const dd = pdfDocument({ title: "A ⭐", header: "Curso ✅", content: [] });
  assert.equal(dd.header().columns[0].text, "Curso ✓");
  assert.equal(dd.info.title, "A ★");
});

test("svgLabel dibuja sueltos los signos combinados que el SVG de pdfmake saltea", () => {
  assert.deepEqual(svgLabel("x\u0304 m", 10), { text: "x¯ m", dx: "0.00 -5.46 0.46 0.00" });
  assert.deepEqual(svgLabel("cafe\u0301", 10), { text: "café", dx: null });
});

test("domToPdf conserva el texto de los botones de ordenar en los títulos, sin la flecha", () => {
  const sort = el("button", { class: "table-sort" }, "Nombre", el("span", { "aria-hidden": "true" }, "▲"));
  const [{ table }] = domToPdf(el("table", {}, el("thead", {}, el("tr", {}, el("th", {}, sort))), el("tbody", {}, el("tr", {}, el("td", {}, "Ana", el("button", { "data-pdf-skip": "" }, "Borrar"))))));
  assert.deepEqual(table.body.map((cells) => cells[0].text), ["Nombre", "Ana"]);
});

test("domToPdf conserva los botones que llevan el dato de una celda", () => {
  const attendance = el("td", {}, "\n  ", el("button", { class: "attendance-cell attendance-present" }, "✓"), "\n");
  const [{ table }] = domToPdf(el("table", {}, el("tr", {}, el("td", {}, "Ana"), attendance)));
  assert.deepEqual(table.body[0].map((cell) => cell.text), ["Ana", "✓"]);
});

test("domToPdf separa las celdas de una tabla anidada", () => {
  const spacedRow = (...cells) => el("tr", {}, "\n  ", ...cells.flatMap((cell) => [el("td", {}, cell), "\n  "]));
  const inner = el("table", {}, "\n", el("tbody", {}, "\n", spacedRow("a", "1"), "\n", spacedRow("b", "2"), "\n"), "\n");
  const [{ table }] = domToPdf(el("table", {}, el("tr", {}, el("td", {}, inner))));
  assert.equal(table.body[0][0].text, "a | 1\nb | 2");
});

test("domToPdf muestra las fechas como DD/MM/AAAA", () => {
  const value = (type, date) => texts(el("p", {}, "Fecha", field("input", { type }, { defaultValue: date, value: "" })));
  assert.deepEqual(value("date", "2026-12-21"), ["Fecha 21/12/2026"]);
  assert.deepEqual(value("datetime-local", "2026-12-21T09:05:30"), ["Fecha 21/12/2026 09:05"]);
  assert.deepEqual(value("date", ""), ["Fecha"]);
});

test("domToPdf respeta los espacios según white-space", () => {
  const spaced = (whiteSpace, value) => domToPdf(Object.assign(el("p", {}, value), { style: { whiteSpace } }))[0].text;
  assert.deepEqual(spaced("pre-wrap", "  a  b\n    c"), [{ text: "  a  b\n    c", preserveLeadingSpaces: true }]);
  assert.deepEqual(spaced("pre", "a\r\n\n\tb"), [{ text: "a\n\n    b", preserveLeadingSpaces: true }]);
  assert.equal(spaced("pre-line", " a  b\n   c "), "a b\nc");
  assert.equal(spaced("normal", " a  b\n   c "), "a b c");
});

test("domToPdf rechaza un elemento fuera de la página o que no se ve", () => {
  const message = "domToPdf necesita un elemento visible en la página";
  assert.throws(() => domToPdf({ ...el("div"), checkVisibility: () => false }), { message });
  const folded = { ...el("p", {}, "adentro"), checkVisibility: () => false };
  assert.deepEqual(texts({ ...el("details", {}, folded), checkVisibility: () => true }), ["adentro"]);
  assert.throws(() => domToPdf({ ...el("div"), isConnected: false }), { message: "domToPdf necesita un elemento visible en la página" });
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
  const wide5 = pdfDocument({ title: "", header: "", content: domToPdf(el("table", {}, el("thead", {}, row("th", ...Array(5).fill("WWWWWWWWWWWWWW"))))) }).content[0];
  assert.ok(wide5.table.widths.every(Number.isFinite), String(wide5.table.widths));
  assert.ok(width(wide5) <= 515.29, String(width(wide5)));
  const many = pdfDocument({ title: "", header: "", content: domToPdf(el("table", {}, row("td", ...Array(90).fill("WWWWWWWWWWWWWW")))) }).content[0];
  assert.ok(width(many) <= 515.29, String(width(many)));
});

test("downloadPdf carga pdfmake una vez, reintenta si falló, avisa los errores y rehabilita el botón", async (t) => {
  const loaded = [];
  let failing = new Set();
  let broken = false;
  let fonts = null;
  const pdfMake = {
    addVirtualFileSystem: (files) => assert.deepEqual([...files["DejaVuSans.ttf"].data], [1, 2]),
    setFonts: (value) => (fonts = value),
    setUrlAccessPolicy: (policy) => assert.equal(policy("https://x"), false),
    createPdf: () => ({
      getBlob: async () => {
        if (broken) throw new Error("interno");
        return new Blob(["%PDF-"]);
      },
    }),
  };
  const saved = [];
  const link = { click: () => saved.push(link.download), remove() {} };
  const request = (url) => {
    const file = String(url).split("/").pop();
    loaded.push(file);
    return !failing.has(file);
  };
  t.mock.method(globalThis, "fetch", async (url) => ({ ok: request(url), arrayBuffer: async () => new Uint8Array([1, 2]).buffer }));
  const logged = t.mock.method(console, "error", () => {});
  globalThis.window = {};
  globalThis.document = {
    createElement: (tag) => (tag === "a" ? link : { remove() {} }),
    head: {
      append(script) {
        const ok = request(script.src);
        queueMicrotask(() => {
          if (!ok) return script.onerror();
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
  assert.deepEqual(loaded, []);
  const rounds = [
    [["DejaVuSans-Bold.ttf", "pdfmake.min.js"], ["DejaVuSans-Bold.ttf", "DejaVuSans.ttf", "pdfmake.min.js"]],
    [["DejaVuSans-Bold.ttf"], ["DejaVuSans-Bold.ttf", "pdfmake.min.js"]],
  ];
  for (const [fails, requested] of rounds) {
    failing = new Set(fails);
    loaded.length = 0;
    const failed = downloadPdf(button, () => ({}), "a.pdf");
    assert.equal(button.disabled, true);
    await assert.rejects(failed, { message: "No se pudo cargar el generador de PDF." });
    assert.equal(button.disabled, false);
    assert.deepEqual(loaded.sort(), requested);
  }

  failing = new Set();
  loaded.length = 0;
  await Promise.all([loadPdfMake(), loadPdfMake()]);
  await downloadPdf(button, () => ({}), "b.pdf");
  assert.deepEqual(loaded, ["DejaVuSans-Bold.ttf"]);
  assert.deepEqual(fonts.DejaVuSans, {
    normal: "DejaVuSans.ttf",
    bold: "DejaVuSans-Bold.ttf",
    italics: "DejaVuSans.ttf",
    bolditalics: "DejaVuSans-Bold.ttf",
  });
  assert.deepEqual(saved, ["b.pdf"]);

  broken = true;
  await assert.rejects(downloadPdf(button, () => ({}), "c.pdf"), { message: "No se pudo generar el PDF." });
  assert.equal(logged.mock.calls[0].arguments[0].message, "interno");
  const failedBuild = downloadPdf(button, () => { throw new Error("armado"); }, "d.pdf");
  await assert.rejects(failedBuild, { message: "No se pudo generar el PDF." });
  assert.equal(logged.mock.calls[1].arguments[0].message, "armado");
  assert.equal(button.disabled, false);
  assert.deepEqual(saved, ["b.pdf"]);
});

test("domToPdf: una entrega sin regresión no lleva gráfico ni avisos de edición", () => {
  const nodes = domToPdf(
    el("section", {},
      el("div", { class: "workspace-head" }, el("button", {}, "Volver al listado"), el("button", { "data-pdf-skip": "" }, "Descargar PDF")),
      el("div", {},
        el("div", {}, el("h3", {}, "Estadística"), el("p", {}, "Ana ★ — Grupo 1"), el("span", { class: "status" }, "pendiente")),
        el("div", { class: "edit-banner", "data-pdf-skip": "" }, "Podés editar esta entrega"),
        el("p", {}, "El docente todavía no habilitó los resultados de esta entrega."))),
  );
  assert.ok(nodes.every((node) => !("svg" in node)));
  assert.deepEqual(nodes.map((node) => node.text), [
    "Estadística", "Ana ★ — Grupo 1", "pendiente", "El docente todavía no habilitó los resultados de esta entrega.",
  ]);
});

test("pdfDocument no deja un título solo al pie de la hoja", () => {
  const { pageBreakBefore } = pdfDocument({ title: "", header: "", content: [] });
  const followedBy = (...nodes) => ({ getFollowingNodesOnPage: () => nodes });
  assert.equal(pageBreakBefore({ style: "h3" }, followedBy()), true);
  assert.equal(pageBreakBefore({ style: "h3" }, followedBy({})), false);
  assert.equal(pageBreakBefore({}, followedBy()), false);
});

test("insertAfterTitle pone el nodo después del primer título y falla si no hay", () => {
  const line = { text: "Entregada" };
  assert.deepEqual(insertAfterTitle([{ text: "aviso" }, { text: "P", style: "h3" }, { text: "x" }], line).map((n) => n.text), ["aviso", "P", "Entregada", "x"]);
  assert.throws(() => insertAfterTitle([{ text: "aviso" }], line), { message: "el documento no tiene título" });
});

test("pdfDocument reparte el ancho de una celda con colspan entre sus columnas", () => {
  const long = Array(8).fill("Incertidumbreexpandida").join(" ");
  const [node] = domToPdf(el("table", {},
    el("thead", {}, el("tr", {}, el("th", { colspan: "2" }, long), el("th", {}, "c"))),
    el("tbody", {}, row("td", "a", "b", "d"))));
  const { widths } = pdfDocument({ title: "", header: "", content: [node] }).content[0].table;
  assert.ok(widths[1] >= widths[0] * 0.9, String(widths));
  assert.ok(widths[1] > widths[2] * 5, String(widths));
});

test("domToPdf saltea lo que tiene visibility: hidden", (t) => {
  globalThis.getComputedStyle = (node) => ({ visibility: node.classList.contains("invisible") ? "hidden" : "visible" });
  t.after(() => delete globalThis.getComputedStyle);
  assert.deepEqual(texts(el("div", {}, el("p", { class: "invisible" }, "secreto"), el("p", {}, "a", el("span", { class: "invisible" }, "secreto")))), ["a"]);
});
