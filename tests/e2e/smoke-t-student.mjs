import { STUDENT, TEACHER, apiPost, assert, cancelDemoSubmission, step, withE2E } from "./lib.mjs";

const COURSE = "fisica-experimental-i-2026";
const PRACTICE = "p1-estadistica";

await withE2E({ port: process.env.E2E_PORT ?? "8212", dbName: "quantify-t-student.db" }, async ({ login }) => {
  step("docente: pone la práctica en t al 95 % por API y publica");
  const { page: tPage, context: tContext } = await login(TEACHER, "docente");
  await apiPost(tPage, `/api/practices/${PRACTICE}/expansion`, { expansion: { mode: "t", confidence: 95 } });
  await apiPost(tPage, `/api/practices/${PRACTICE}/versions`, {});
  const def = await tPage.evaluate(async (id) => (await fetch(`/api/practices/${id}/definition`)).json(), PRACTICE);
  assert(def.expansion?.mode === "t" && def.expansion.confidence === 95, `la definición publicada debía estar en t al 95 %, tiene ${JSON.stringify(def.expansion)}`);
  await tContext.close();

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
      const count = def.determinations?.count ?? def.parts?.find((p) => p.determinations)?.determinations.count;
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

  step("docente: ve U (t, 95 %) y ν en la entrega y habilita los resultados");
  const { page, context } = await login(TEACHER, "docente");
  await page.click('.tab.teacher-only[data-view="submissions"]');
  await page.click(`.submission-item[data-id="${created.id}"]`);
  await page.locator('#submission-detail-body table:has(th:text-is("u_A"))').first().waitFor();
  const teacherText = (await page.locator("#submission-detail-body").textContent()) ?? "";
  assert(teacherText.includes("U (t, 95 %)"), "el docente debía ver U (t, 95 %)");
  assert(/ν = (\d+|∞)/.test(teacherText), "el docente debía ver ν junto a algún resultado");
  assert(!teacherText.includes("U (k = 2)") && !teacherText.includes("undefined"), "no debía aparecer U (k = 2) ni undefined");
  await apiPost(page, `/api/submissions/${created.id}/review`, { status: "aprobada", score: 9, teacher_comment: "", results_visible: true });
  await context.close();

  step("estudiante: ve U (t, 95 %) y ν en sus resultados");
  const { page: s2 } = await login(STUDENT, "estudiante");
  await s2.click('.tab.student-only[data-view="submissions"]');
  await s2.click(`.submission-item[data-id="${created.id}"]`);
  await s2.locator('#submission-detail-body table:has(th:text-is("u_A"))').first().waitFor();
  const studentText = (await s2.locator("#submission-detail-body").textContent()) ?? "";
  assert(studentText.includes("U (t, 95 %)"), "el alumno debía ver U (t, 95 %)");
  assert(/ν = (\d+|∞)/.test(studentText), "el alumno debía ver ν junto a algún resultado");
  assert(!studentText.includes("ν_eff"), "el alumno no debía ver ν_eff");
  const studentHeaders = await s2.locator('#submission-detail-body table:has(th:text-is("u_A")) th').allTextContents();
  assert(studentHeaders.includes("ν"), "el alumno debía ver la columna ν en modo t");
});
