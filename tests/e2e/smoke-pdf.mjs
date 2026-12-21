import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { inflateSync } from "node:zlib";
import { STUDENT, TEACHER, apiPost, assert, cancelDemoSubmission, step, withE2E } from "./lib.mjs";

const PRACTICE = "fluidos-1";
const COMMENT = "Revisar la incertidumbre de η ✓";
const DRAFT = "Borrador sin guardar";
const HIDDEN = "El docente todavía no habilitó los resultados de esta entrega.";
const DATA = {
  h: { values: [0.3, 0.2, 0.1], given_u: 1e-3 },
  V: { point_replicas: [[1e-4, 1.1e-4], [1e-4, 1.1e-4], [1e-4, 1.1e-4]] },
  t: { point_replicas: [[10, 10.4], [15, 15.6], [30, 31]] },
  R: { values: [5e-4], given_u: 1e-6 },
  L: { values: [0.1], given_u: 1e-4 },
  g: { values: [9.8], given_u: 0.01 },
  rho: { values: [1000] },
  Temp: { values: [20] },
};
const downloads = mkdtempSync(join(tmpdir(), "quantify-pdf-"));
const squash = (text) => text.normalize("NFC").replace(/\s+/g, "");

function pdfObjects(bytes) {
  const raw = bytes.toString("latin1");
  const objects = new Map();
  for (const match of raw.matchAll(/(?:^|\n)(\d+) 0 obj\n/g)) {
    const start = match.index + match[0].length;
    const dict = raw.slice(start, raw.indexOf("endobj", start)).split("stream\n")[0];
    const length = Number(/\/Length (\d+)/.exec(dict)?.[1] ?? 0);
    const from = start + dict.length + "stream\n".length;
    const body = length ? bytes.subarray(from, from + length) : null;
    objects.set(match[1], { dict, text: () => (dict.includes("/FlateDecode") ? inflateSync(body) : body).toString("latin1") });
  }
  return objects;
}

const utf16 = (hex) => Buffer.from(hex, "hex").swap16().toString("utf16le");

function glyphMap(cmap) {
  const glyphs = new Map();
  for (const [, from, , list] of cmap.matchAll(/<(\w{4})>\s*<(\w{4})>\s*\[([^\]]*)\]/g)) {
    [...list.matchAll(/<([^>]*)>/g)].forEach(([, hex], i) => glyphs.set(parseInt(from, 16) + i, utf16(hex.replace(/\s/g, ""))));
  }
  return glyphs;
}

function pdfPages(bytes) {
  const objects = pdfObjects(bytes);
  const fonts = new Map();
  for (const { dict } of objects.values()) {
    for (const [, name, id] of dict.matchAll(/\/(F\d+) (\d+) 0 R/g)) {
      const cmap = /\/ToUnicode (\d+) 0 R/.exec(objects.get(id).dict)[1];
      if (!fonts.has(name)) fonts.set(name, glyphMap(objects.get(cmap).text()));
    }
  }
  return [...objects.values()].filter(({ dict }) => /\/Type \/Page\b/.test(dict)).map(({ dict }) => {
    let glyphs = null;
    let text = "";
    const content = objects.get(/\/Contents (\d+) 0 R/.exec(dict)[1]).text();
    for (const [, font, shown] of content.matchAll(/\/(F\d+) [\d.]+ Tf|\[([^\]]*)\] TJ/g)) {
      if (font) glyphs = fonts.get(font);
      else for (const [, hex] of shown.matchAll(/<(\w+)>/g)) for (const code of hex.match(/.{4}/g)) text += glyphs.get(parseInt(code, 16)) ?? "";
    }
    return squash(text);
  });
}

async function downloadPdf(page, button = "#submission-pdf") {
  const [file] = await Promise.all([page.waitForEvent("download"), page.click(button)]);
  const path = join(downloads, file.suggestedFilename());
  await file.saveAs(path);
  const bytes = readFileSync(path);
  assert(bytes.subarray(0, 5).toString() === "%PDF-", `${file.suggestedFilename()} debía empezar con %PDF-`);
  await page.waitForSelector(`${button}:enabled`);
  const pages = pdfPages(bytes);
  const text = pages.join("");
  if (process.env.E2E_PDF_DEBUG) console.log(path, pages);
  return {
    name: file.suggestedFilename(),
    pages,
    shows: (...parts) => parts.forEach((part) => assert(text.includes(squash(part)), `el PDF debía mostrar «${part}»: ${text}`)),
    hides: (...parts) => parts.forEach((part) => assert(!text.includes(squash(part)), `el PDF no debía mostrar «${part}»: ${text}`)),
  };
}

async function openSubmission(page, id) {
  await page.reload();
  await page.waitForSelector("#app-shell:not(.hidden)");
  await page.click('.tab[data-view="submissions"]:visible');
  await page.click(`.submission-item[data-id="${id}"]`);
  await page.waitForSelector("#submission-pdf");
}

async function slowAttachments(page) {
  await page.route("**/api/submissions/*/files", async (route) => {
    await new Promise((resolve) => setTimeout(resolve, 1500));
    await route.continue();
  });
}

try {
  await withE2E({ port: process.env.E2E_PORT ?? "8236", dbName: "quantify-pdf.db" }, async ({ login }) => {
    step("estudiante: el PDF de una entrega sin regresión ni resultados habilitados");
    const { page: sPage } = await login(STUDENT, "estudiante");
    const { demo, course, group } = await sPage.evaluate(async () => {
      const mine = await (await fetch("/api/submissions")).json();
      const { courses } = await (await fetch("/api/academic/context")).json();
      return { demo: mine.find((s) => s.practice_id === "p3-relajacion"), course: courses[0], group: courses[0].groups[0] };
    });
    const pdfmakeLoaded = () => sPage.evaluate(() => Boolean(window.pdfMake));
    await openSubmission(sPage, demo.id);
    assert(!(await pdfmakeLoaded()), "pdfmake no debía cargarse antes de pedir un PDF");
    const plain = await downloadPdf(sPage);
    assert(plain.name === `entrega-${demo.practice_name}-${group.name}.pdf`, `nombre inesperado: ${plain.name}`);
    plain.shows(demo.practice_name, group.name, HIDDEN, `${course.name} (${course.term})`, "Quantify", "Página 1 de 1", "Entregada: ");

    step("estudiante: entrega una práctica con regresión");
    await cancelDemoSubmission(sPage, PRACTICE);
    await apiPost(sPage, `/api/academic/groups/${group.id}/practice-subgroup`, { practice_id: PRACTICE, subgroup_number: 1 });
    const definition = await sPage.evaluate(async (id) => (await fetch(`/api/practices/${id}/definition`)).json(), PRACTICE);
    const { id } = await apiPost(sPage, "/api/submissions/form", {
      course_id: course.id,
      group_id: group.id,
      practice_id: PRACTICE,
      subgroup_number: 1,
      measurements: definition.quantities.map((q) => ({ quantity_id: q.id, instrument_id: null, scale_id: null, values: [], given_u: null, ...DATA[q.symbol] })),
    });
    await sPage.evaluate(async (id) => {
      const me = await (await fetch("/api/auth/me")).json();
      const form = new FormData();
      form.append("file", new File(["datos"], "planilla-medidas.txt", { type: "text/plain" }));
      const r = await fetch(`/api/submissions/${id}/files`, { method: "POST", headers: { "x-csrf-token": me.csrf_token }, body: form });
      if (!r.ok) throw new Error(await r.text());
    }, id);
    const final = definition.results.find((r) => r.is_final);
    await apiPost(sPage, `/api/submissions/${id}/student-results`, { results: [{ symbol: final.symbol, value: 0.00123, u_expanded: 0.00004 }] });

    step("estudiante: el PDF pedido mientras sube un adjunto lo incluye, aunque la entrega se reemplace");
    await openSubmission(sPage, id);
    await sPage.route("**/api/submissions/*/files", async (route) => {
      if (route.request().method() === "POST") await new Promise((resolve) => setTimeout(resolve, 1500));
      await route.continue();
    });
    await sPage.setInputFiles(".submission-file-form input[name=file]", { name: "segundo-adjunto.txt", mimeType: "text/plain", buffer: Buffer.from("más datos") });
    await sPage.click('.submission-file-form button[type="submit"]');
    const uploading = downloadPdf(sPage);
    await sPage.evaluate(async () => {
      const { state } = await import("/state.js");
      state.activeSubmission = { ...state.activeSubmission };
    });
    (await uploading).shows("planilla-medidas.txt", "segundo-adjunto.txt");
    await sPage.unroute("**/api/submissions/*/files");

    step("docente: el PDF trae resultados, gráfico y corrección guardada, sin borradores ni controles de edición");
    const { page } = await login(TEACHER, "docente");
    await slowAttachments(page);
    await openSubmission(page, id);
    const practiceName = await page.locator("#submission-detail-body h3").first().textContent();
    await page.fill('.review-form textarea[name="teacher_comment"]', DRAFT);
    const teacher = await downloadPdf(page);
    assert(teacher.name === `entrega-${practiceName}-${group.name} Subgrupo 1.pdf`, `nombre inesperado: ${teacher.name}`);
    teacher.shows("planilla-medidas.txt", "Ajuste lineal", "±", "0,00123", "Resultado final entregado", "Comentario docente", `Página 1 de ${teacher.pages.length}`);
    const slope = await page.locator("#submission-detail-body svg text").first().textContent();
    teacher.shows(slope);
    teacher.hides(
      DRAFT,
      "Descargar PDF", "Volver al listado", "Guardar", "Integrantes del informe", "Quitar", "Mover informe",
      "Pasa a la libreta", "vinculalo para calificar", "Cargá o corregí",
    );

    step("estudiante: sin publicar no salen análisis, puntos ni lo que el docente no guardó");
    await slowAttachments(sPage);
    await openSubmission(sPage, id);
    const pending = await downloadPdf(sPage);
    await sPage.unroute("**/api/submissions/*/files");
    pending.shows("planilla-medidas.txt", HIDDEN, "Resultado final", "0,00123");
    pending.hides(DRAFT, "±", "Ajuste lineal", "Comentario", "Nota:", "Podés editar", "Cancelar entrega", "Opcional: ingresá", "0 de 10", "Subir");

    step("estudiante: con la revisión guardada sin habilitar resultados, el PDF coincide con la pantalla");
    await apiPost(page, `/api/submissions/${id}/review`, { status: "observada", teacher_comment: COMMENT, results_visible: false });
    await openSubmission(sPage, id);
    const onScreen = (await sPage.locator("#submission-detail-body").textContent()).includes(COMMENT);
    const observed = await downloadPdf(sPage);
    observed.shows(HIDDEN, "observada");
    observed.hides("±", "Ajuste lineal", "Nota:");
    observed[onScreen ? "shows" : "hides"](COMMENT);

    step("estudiante: con la revisión publicada el PDF trae los resultados y el comentario que ve en pantalla");
    await apiPost(page, `/api/submissions/${id}/review`, { status: "aprobada", teacher_comment: COMMENT, results_visible: true });
    await openSubmission(sPage, id);
    const published = await downloadPdf(sPage);
    published.shows("Ajuste lineal", "±", "Comentario del docente", COMMENT, "aprobada");
    published.hides(HIDDEN, "Mostrar el calculo automatico");

    step("estudiante: abrir dos entregas seguidas deja un solo botón, en la última");
    await sPage.evaluate(async ([first, second]) => {
      const { openSubmissionWorkspace } = await import("/submissions.js");
      await Promise.all([openSubmissionWorkspace(first), openSubmissionWorkspace(second)]);
    }, [demo.id, id]);
    await sPage.waitForSelector("#submission-pdf");
    assert((await sPage.locator("#submission-pdf").count()) === 1, "debía haber un solo «Descargar PDF»");
    const shown = await sPage.locator("#submission-detail-body h3").first().textContent();
    assert(shown !== demo.practice_name, `debía quedar abierta la última entrega: ${shown}`);

    step("estudiante: si abre otra entrega mientras esperaba los adjuntos, no baja nada ni avisa");
    await slowAttachments(sPage);
    await openSubmission(sPage, id);
    let downloaded = false;
    const onDownload = () => (downloaded = true);
    sPage.on("download", onDownload);
    await sPage.click("#submission-pdf");
    await sPage.evaluate(async (other) => (await import("/submissions.js")).openSubmissionWorkspace(other), demo.id);
    await sPage.waitForTimeout(2500);
    sPage.off("download", onDownload);
    await sPage.unroute("**/api/submissions/*/files");
    assert(!downloaded, "no debía bajar el PDF de la entrega que se cerró");
    assert((await sPage.locator(".toast").count()) === 0, "no debía aparecer ningún aviso");
    assert(await sPage.locator("#submission-pdf").isEnabled(), "el botón de la entrega nueva debía quedar habilitado");

    step("estudiante: si pdfmake no carga avisa y el botón vuelve a servir");
    await openSubmission(sPage, id);
    await sPage.route("**/vendor/pdfmake/**", (route) => route.abort());
    await sPage.click("#submission-pdf");
    await sPage.waitForSelector('text=No se pudo cargar el generador de PDF.');
    await sPage.unroute("**/vendor/pdfmake/**");
    await downloadPdf(sPage);

    step("docente: carga 7,5 y baja la libreta en PDF desde «Cargar notas» y desde la ficha del curso");
    const me = await sPage.evaluate(async () => (await (await fetch("/api/auth/me")).json()).user);
    const category = await apiPost(page, "/api/grades/categories", { course_id: course.id, kind: "parcial", name: "Parciales", equal_items: true, total_points: 10 });
    const item = await apiPost(page, "/api/grades/components", { category_id: category.id, name: "Primer parcial", max_points: 10 });
    await apiPost(page, "/api/grades/scores", { component_id: item.id, student_id: me.id, raw_points: 7.5 });
    await page.reload();
    await page.waitForSelector("#app-shell:not(.hidden)");
    await page.click('.tab[data-view="gradebook"]:visible');
    await page.selectOption("#gradebook-course-filter", course.id);
    const libreta = await downloadPdf(page, "#gradebook-export-pdf");
    assert(libreta.name === `libreta-${course.name}-${course.term}.pdf`, `nombre inesperado: ${libreta.name}`);
    libreta.shows("Libreta", `${course.name} (${course.term})`, "Alumno", "Grupos", "Parciales", "Faltas", me.display_name, "7,5 / 10");
    libreta.hides("Primer parcial");
    await apiPost(page, "/api/grades/scores", { component_id: item.id, student_id: me.id, raw_points: 8.25 });
    const reloaded = await downloadPdf(page, "#gradebook-export-pdf");
    reloaded.shows("8,25 / 10");
    reloaded.hides("7,5 / 10");
    await apiPost(page, "/api/grades/scores", { component_id: item.id, student_id: me.id, raw_points: 7.5 });
    await page.click('.tab[data-view="courses"]:visible');
    await page.click(`[data-course-open][data-course-id="${course.id}"]`);
    const fromCourse = await downloadPdf(page, "#course-export-pdf");
    assert(fromCourse.name === libreta.name, `la ficha debía bajar ${libreta.name}, bajó ${fromCourse.name}`);
    fromCourse.shows("Libreta", me.display_name, "7,5 / 10");

    step("estudiante: baja su hoja de notas y no ve la libreta del docente");
    await sPage.reload();
    await sPage.waitForSelector("#app-shell:not(.hidden)");
    await sPage.click('.tab[data-view="grades"]:visible');
    const notes = await downloadPdf(sPage, `[data-grade-pdf="${course.id}"]`);
    assert(notes.name === `notas-${me.display_name}-${course.name}.pdf`, `nombre inesperado: ${notes.name}`);
    notes.shows(`${course.name} (${course.term})`, `Alumno: ${me.display_name}`, "Primer parcial", "7,5", "Asistencia");
    notes.hides("Descargar PDF", "Libreta");
    assert((await sPage.locator("#gradebook-export-pdf:visible, #course-export-pdf").count()) === 0, "el estudiante no debía ver la libreta en PDF");
  });
} finally {
  if (!process.env.E2E_PDF_DEBUG) rmSync(downloads, { recursive: true, force: true });
}
