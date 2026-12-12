import { STUDENT, TEACHER, assert, cancelDemoSubmission, step, withE2E } from "./lib.mjs";

const COURSE = "fisica-experimental-i-2026";
const PRACTICE = "p1-estadistica";

await withE2E({ port: process.env.E2E_PORT ?? "8208", dbName: "quantify-expresion-resultado.db" }, async ({ login }) => {
  step("estudiante: entrega la práctica con mediciones");
  const { page: sPage } = await login(STUDENT, "estudiante");
  await cancelDemoSubmission(sPage, PRACTICE);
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
      const count = def.parts?.find((p) => p.determinations)?.determinations.count;
      const measurements = def.quantities.map((q) => {
        const base = q.default_value ?? 1.234;
        const series = q.is_given ? [base] : [base * 0.97, base, base * 1.04, base * 1.01];
        return {
          quantity_id: q.id,
          instrument_id: null,
          scale_id: null,
          values: q.per_determination ? [] : series,
          operator_replicas: q.per_determination ? Array.from({ length: count }, () => series) : null,
          given_u: q.is_given && q.has_uncertainty ? base / 100 : null,
        };
      });
      const response = await fetch("/api/submissions/form", {
        method: "POST",
        headers,
        body: JSON.stringify({ course_id: course.id, group_id: course.groups[0].id, practice_id: practiceId, subgroup_number: 1, measurements }),
      });
      return response.ok ? { id: (await response.json()).id } : { error: await response.text() };
    },
    { courseId: COURSE, practiceId: PRACTICE },
  );
  assert(!created.error, `no se pudo crear la entrega: ${created.error}`);
  await sPage.context().close();

  step("docente: elige 1 cifra y notación científica en Datos del curso");
  const { page } = await login(TEACHER, "docente");
  await page.click('.tab[data-view="courses"]:visible');
  await page.click(`[data-course-open][data-course-id="${COURSE}"]`);
  const form = page.locator("#course-profile-form");
  assert((await form.locator('[name="u_sig_figs"]').inputValue()) === "auto", "las cifras de U debían empezar en auto");
  assert((await form.locator('[name="notation"]').inputValue()) === "auto", "la notación debía empezar en auto");
  await form.locator('[name="u_sig_figs"]').selectOption("1");
  await form.locator('[name="notation"]').selectOption("cientifica");
  await Promise.all([
    page.waitForResponse((r) => r.url().endsWith(`/api/academic/courses/${COURSE}`) && r.request().method() === "POST"),
    form.locator('button[type="submit"]').click(),
  ]);

  step("docente: al recargar ve los valores guardados");
  await page.reload();
  await page.waitForSelector("#app-shell:not(.hidden)");
  await page.click('.tab[data-view="courses"]:visible');
  await page.click(`[data-course-open][data-course-id="${COURSE}"]`);
  assert((await form.locator('[name="u_sig_figs"]').inputValue()) === "1", "las cifras de U debían quedar en 1");
  assert((await form.locator('[name="notation"]').inputValue()) === "cientifica", "la notación debía quedar en científica");

  step("docente: la entrega muestra la media y U con la regla del curso");
  await page.click('.tab.teacher-only[data-view="submissions"]');
  await page.click(`.submission-item[data-id="${created.id}"]`);
  const row = page.locator('#submission-detail-body table:has(th:text-is("u_A")) tbody tr').first();
  await row.waitFor();
  const cells = await row.locator("td").allTextContents();
  const [mean, s, uA, uB, uC, U] = cells.slice(2);
  assert(mean.includes("× 10") && U.includes("× 10"), `media y U debían ir en científica (vi: ${mean} | ${U})`);
  const uDigits = U.replace(/× 10\S*/, "").replace(/[^0-9]/g, "").replace(/^0+/, "");
  assert(/^[1-9]$/.test(uDigits), `U debía tener una cifra significativa (vi: ${U})`);
  for (const cell of [s, uA, uB, uC]) assert(!cell.includes("× 10"), `s, u_A, u_B y u_c no cambian (vi: ${cell})`);
});
