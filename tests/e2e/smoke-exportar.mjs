import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { STUDENT, TEACHER, apiPost, assert, coursesLoaded, step, withE2E } from "./lib.mjs";

const PORT = process.env.E2E_PORT ?? "8235";
const COURSE = "fisica-experimental-i-2026";
const LIBRETA = `/api/academic/courses/${COURSE}/export/libreta.csv`;
const ENTREGAS = `/api/academic/courses/${COURSE}/export/entregas.csv`;
const downloads = mkdtempSync(join(tmpdir(), "quantify-exportar-"));

function parseCsv(text) {
  const rows = [];
  let row = [];
  let cell = "";
  let quoted = false;
  const endCell = () => {
    row.push(cell);
    cell = "";
  };
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quoted && c === '"' && text[i + 1] === '"') {
      cell += '"';
      i++;
    } else if (c === '"') {
      quoted = !quoted;
    } else if (!quoted && c === ";") {
      endCell();
    } else if (!quoted && c === "\r" && text[i + 1] === "\n") {
      endCell();
      rows.push(row);
      row = [];
      i++;
    } else {
      cell += c;
    }
  }
  if (cell || row.length) {
    endCell();
    rows.push(row);
  }
  return rows;
}

assert(
  JSON.stringify(parseCsv('a;"b;""c""\r\nd"\r\n;x\r\n')) === JSON.stringify([["a", 'b;"c"\r\nd'], ["", "x"]]),
  "parseCsv debía respetar las comillas",
);

async function download(page, click) {
  const [file] = await Promise.all([page.waitForEvent("download"), click()]);
  const path = join(downloads, file.suggestedFilename());
  await file.saveAs(path);
  const bytes = readFileSync(path);
  assert(bytes[0] === 0xef && bytes[1] === 0xbb && bytes[2] === 0xbf, `${file.suggestedFilename()} debía empezar con BOM`);
  const [header, ...rows] = parseCsv(bytes.subarray(3).toString("utf8"));
  return { name: file.suggestedFilename(), header, rows };
}

try {
  await withE2E({ port: PORT, dbName: "quantify-exportar.db" }, async ({ login }) => {
    const { page: sp } = await login(STUDENT, "estudiante");
    const me = await sp.evaluate(async () => (await fetch("/api/auth/me")).json());

    step("docente: arma un ítem y le carga 7,5 al estudiante");
    const { page } = await login(TEACHER, "docente");
    const category = await apiPost(page, "/api/grades/categories", {
      course_id: COURSE,
      kind: "parcial",
      name: "Parciales",
      equal_items: true,
      total_points: 10,
    });
    const item = await apiPost(page, "/api/grades/components", { category_id: category.id, name: "Primer parcial", max_points: 10 });
    await apiPost(page, "/api/grades/scores", { component_id: item.id, student_id: me.user.id, raw_points: 7.5 });

    step("docente: baja libreta y entregas desde la ficha del curso");
    await page.click('.tab[data-view="courses"]:visible');
    await page.click(`[data-course-open][data-course-id="${COURSE}"]`);
    await page.waitForSelector("#course-export button");
    const libreta = await download(page, () => page.click('#course-export button:has-text("Descargar libreta (CSV)")'));
    assert(/^libreta-.*\.csv$/.test(libreta.name), `nombre inesperado: ${libreta.name}`);
    for (const column of ["Cédula", "Nombre", "Email", "Grupos", "Parciales · Primer parcial (/10)", "Total (pts)", "Nota", "Estado"]) {
      assert(libreta.header.includes(column), `la libreta debía tener la columna «${column}»: ${libreta.header.join(" | ")}`);
    }
    const row = libreta.rows.find((cells) => cells.includes(STUDENT.email));
    assert(row, "la libreta debía listar al estudiante");
    assert(row[libreta.header.indexOf("Parciales · Primer parcial (/10)")] === "7,5", `nota esperada 7,5: ${row.join(";")}`);

    const entregas = await download(page, () => page.click('#course-export button:has-text("Descargar entregas (CSV)")'));
    assert(/^entregas-.*\.csv$/.test(entregas.name), `nombre inesperado: ${entregas.name}`);
    for (const column of ["Práctica", "Grupo", "Subgrupo", "Integrantes", "Estado", "Puntos"]) {
      assert(entregas.header.includes(column), `las entregas debían tener la columna «${column}»: ${entregas.header.join(" | ")}`);
    }
    assert(
      entregas.rows.some((cells) => cells[entregas.header.indexOf("Integrantes")].split(", ").includes(me.user.display_name)),
      `las entregas debían nombrar al estudiante: ${JSON.stringify(entregas.rows)}`,
    );

    step("docente: baja la libreta desde «Cargar notas»");
    await page.click('.tab[data-view="gradebook"]:visible');
    await page.selectOption("#gradebook-course-filter", COURSE);
    await page.waitForSelector("#gradebook-export:not(.hidden)");
    const fromGrades = await download(page, () => page.click("#gradebook-export"));
    assert(fromGrades.name === libreta.name, `«Cargar notas» debía bajar ${libreta.name}, bajó ${fromGrades.name}`);
    assert(fromGrades.rows.some((cells) => cells.includes(STUDENT.email)), "la libreta de «Cargar notas» debía listar al estudiante");

    step("estudiante: no ve los botones y el GET directo da 403");
    await sp.reload();
    await coursesLoaded(sp);
    await sp.click('.tab[data-view="grades"]:visible');
    await sp.waitForSelector("#student-grades .grade-course");
    assert((await sp.locator("#course-export, #gradebook-export:visible").count()) === 0, "el estudiante no debía ver botones de exportar");
    const statuses = await sp.evaluate(
      async (urls) => Promise.all(urls.map(async (url) => (await fetch(url)).status)),
      [LIBRETA, ENTREGAS],
    );
    assert(statuses.every((s) => s === 403), `el estudiante debía recibir 403: ${statuses}`);
  });
} finally {
  rmSync(downloads, { recursive: true, force: true });
}
