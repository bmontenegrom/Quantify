import { STUDENT, TEACHER, assert, cancelDemoSubmission, revealFolds, step, withE2E } from "./lib.mjs";

const COURSE = "fisica-experimental-i-2026";
const PRACTICE = "p1-estadistica";

await withE2E({ port: process.env.E2E_PORT ?? "8209", dbName: "quantify-k-configurable.db" }, async ({ login }) => {
  step("docente: pone k = 3 en la práctica desde el editor y publica la versión nueva");
  const { page } = await login(TEACHER, "docente");
  page.on("dialog", (dialog) => dialog.accept());
  await page.click('.tab.teacher-only[data-view="practices"]');
  await page.click(`[data-practice-open][data-practice-id="${PRACTICE}"]`);
  const kForm = page.locator("#practice-workspace form[data-expansion-form]:not([data-part-id])");
  await revealFolds(page, "#practice-workspace form[data-expansion-form]:not([data-part-id])");
  await kForm.locator('[name="k"]').fill("3");
  await kForm.locator('button[type="submit"]').click();
  await page.waitForFunction(() =>
    (document.querySelector("#practice-workspace .practice-status")?.textContent ?? "").includes("Factor de cobertura guardado"),
  );
  await page.click("[data-practice-publish-version]");
  await page.waitForFunction(() => !document.querySelector("#practice-workspace .draft-changes"));
  const def = await page.evaluate(async (id) => (await fetch(`/api/practices/${id}/definition`)).json(), PRACTICE);
  assert(def.expansion?.k === 3, `la definición publicada debía tener k = 3, tiene ${JSON.stringify(def.expansion)}`);

  step("estudiante: entrega con la versión nueva");
  const { page: sPage } = await login(STUDENT, "estudiante");
  await cancelDemoSubmission(sPage, PRACTICE);
  const created = await sPage.evaluate(
    async ({ courseId, practiceId }) => {
      const me = await (await fetch("/api/auth/me")).json();
      const { courses } = await (await fetch("/api/academic/context")).json();
      const course = courses.find((c) => c.id === courseId);
      const headers = { "content-type": "application/json", "x-csrf-token": me.csrf_token };
      await fetch(`/api/academic/groups/${course.groups[0].id}/practice-subgroup`, {
        method: "POST",
        headers,
        body: JSON.stringify({ practice_id: practiceId, subgroup_number: 1 }),
      });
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
  const detail = await page.evaluate(async (id) => (await fetch(`/api/submissions/${id}`)).json(), created.id);
  assert(detail.analysis?.k === 3, `el análisis debía traer k = 3, trae ${detail.analysis?.k}`);

  step("docente: la entrega muestra U (k = 3) y ningún k = 2");
  await page.click('.tab.teacher-only[data-view="submissions"]');
  await page.click(`.submission-item[data-id="${created.id}"]`);
  const body = page.locator("#submission-detail-body");
  await body.locator("text=U (k = 3)").first().waitFor();
  const text = (await body.textContent()) ?? "";
  assert(!text.includes("U (k = 2)"), "la entrega no debía mostrar k = 2");
});
