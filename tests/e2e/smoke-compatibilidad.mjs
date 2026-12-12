import { STUDENT, TEACHER, apiPost, assert, openPractice, step, withE2E } from "./lib.mjs";

const COURSE = "fisica-experimental-i-2026";
const ID = "compatibilidad";
const NAME = "Compatibilidad";

const getJson = (page, url) => page.evaluate(async (u) => (await fetch(u)).json(), url);
const detailText = async (page) => (await page.locator("#submission-detail-body").textContent()) ?? "";

await withE2E({ port: process.env.E2E_PORT ?? "8213", dbName: "quantify-compatibilidad.db" }, async ({ login }) => {
  step("docente: crea una práctica con medido vs teórico, fija α = 5 % y la tolerancia de U por API");
  const { page, context } = await login(TEACHER, "docente");
  const base = `/api/practices/${ID}`;
  await apiPost(page, "/api/practices", { name: NAME, analysis_kind: "estadistico" });
  await apiPost(page, `${base}/quantities`, { symbol: "a", name: "Lado", unit: "m", repeated: true, quantity: "longitud" });
  await apiPost(page, `${base}/quantities`, { symbol: "L", name: "Largo", unit: "m", repeated: true, quantity: "longitud" });
  const result = await apiPost(page, `${base}/results`, {
    symbol: "L_t", name: "Largo teórico", unit: "m", formula: "2*a", is_final: true, compare_with: "L", tails: "dos",
  });
  await apiPost(page, `${base}/compatibility`, { compatibility: { alpha: 5 } });
  const def = await getJson(page, `${base}/definition`);
  const rid = result.id ?? def.results.find((r) => r.symbol === "L_t").id;
  await apiPost(page, `${base}/results/${rid}/tolerance`, { tolerance: 1000, tolerance_u: 1000 });
  const saved = await getJson(page, `${base}/definition`);
  const r = saved.results.find((x) => x.symbol === "L_t");
  assert(saved.compatibility?.alpha === 5, `α debía quedar en 5: ${JSON.stringify(saved.compatibility)}`);
  assert(r.tolerance_u === 1000 && r.tails === "dos", `resultado inesperado: ${JSON.stringify(r)}`);

  await openPractice(page, ID);
  const alpha = await page.locator('[data-compatibility-form] select[name="alpha"]').inputValue();
  assert(alpha === "5", `el editor debía mostrar α = 5 %, muestra ${alpha}`);

  await apiPost(page, `${base}/status`, { status: "publicada" });
  await page.reload();
  await page.waitForSelector("#app-shell:not(.hidden)");
  await page.click('.tab.teacher-only[data-view="courses"]');
  await page.click("[data-course-open]");
  await page.selectOption('#course-practice-form select[name="practice_id"]', ID);
  await page.click('#course-practice-form button[type="submit"]');
  await page.waitForSelector(`[data-disable-practice][data-practice-id="${ID}"]`);
  await context.close();

  step("estudiante: entrega mediciones y su resultado con U");
  const { page: sPage } = await login(STUDENT, "estudiante");
  const created = await sPage.evaluate(
    async ({ courseId, practiceId }) => {
      const me = await (await fetch("/api/auth/me")).json();
      const { courses } = await (await fetch("/api/academic/context")).json();
      const course = courses.find((c) => c.id === courseId);
      const headers = { "content-type": "application/json", "x-csrf-token": me.csrf_token };
      const table = await fetch(`/api/academic/groups/${course.groups[0].id}/practice-subgroup`, {
        method: "POST",
        headers,
        body: JSON.stringify({ practice_id: practiceId, subgroup_number: 1 }),
      });
      if (!table.ok) return { error: `practice-subgroup: ${await table.text()}` };
      const def = await (await fetch(`/api/practices/${practiceId}/definition`)).json();
      const series = { a: [1.0, 1.01, 0.99, 1.0], L: [2.02, 2.0, 2.04, 2.01] };
      const measurements = def.quantities.map((q) => ({ quantity_id: q.id, instrument_id: null, scale_id: null, values: series[q.symbol], given_u: null }));
      const response = await fetch("/api/submissions/form", {
        method: "POST",
        headers,
        body: JSON.stringify({
          course_id: course.id,
          group_id: course.groups[0].id,
          practice_id: practiceId,
          subgroup_number: 1,
          measurements,
          student_results: [{ symbol: "L_t", value: 2.0, u_expanded: 0.02 }],
        }),
      });
      return response.ok ? { id: (await response.json()).id } : { error: await response.text() };
    },
    { courseId: COURSE, practiceId: ID },
  );
  assert(!created.error, `no se pudo crear la entrega: ${created.error}`);
  await sPage.context().close();

  step("docente: ve el veredicto en «Medido vs teórico» y el veredicto de U en la autocomparación");
  const { page: tPage, context: tContext } = await login(TEACHER, "docente");
  await tPage.click('.tab.teacher-only[data-view="submissions"]');
  await tPage.click(`.submission-item[data-id="${created.id}"]`);
  const mvt = tPage.locator("#submission-detail-body table.measured-vs-theoretical").first();
  await mvt.waitFor();
  const mvtHeaders = await mvt.locator("th").allTextContents();
  assert(mvtHeaders.includes("Veredicto") && mvtHeaders.includes("t / crítico"), `faltan columnas de compatibilidad: ${mvtHeaders}`);
  assert((await mvt.locator("td.verdict-pass, td.verdict-fail").count()) === 1, "debía haber un veredicto de compatibilidad");
  const teacherText = await detailText(tPage);
  assert(teacherText.includes("α = 5 %, dos colas"), "debía estar la nota con α y colas");
  const compareHeaders = await tPage.locator('#submission-detail-body table.compare-table:not(.measured-vs-theoretical)').first().locator("th").allTextContents();
  assert(compareHeaders.includes("Veredicto U"), `faltaba el veredicto de U: ${compareHeaders}`);
  await apiPost(tPage, `/api/submissions/${created.id}/review`, { status: "aprobada", score: 9, teacher_comment: "", results_visible: true });
  await tContext.close();

  step("estudiante: ve la tabla sin el veredicto de compatibilidad");
  const { page: s2 } = await login(STUDENT, "estudiante");
  const detail = await getJson(s2, `/api/submissions/${created.id}`);
  assert(detail.analysis && !("compatibility" in detail.analysis), "el alumno no debía recibir compatibility");
  await s2.click('.tab.student-only[data-view="submissions"]');
  await s2.click(`.submission-item[data-id="${created.id}"]`);
  const sMvt = s2.locator("#submission-detail-body table.measured-vs-theoretical").first();
  await sMvt.waitFor();
  const studentHeaders = await sMvt.locator("th").allTextContents();
  assert(!studentHeaders.includes("Veredicto") && !studentHeaders.includes("t / crítico"), `el alumno no debía ver el veredicto: ${studentHeaders}`);
  assert(!(await detailText(s2)).includes("α ="), "el alumno no debía ver la nota de la prueba");
});
