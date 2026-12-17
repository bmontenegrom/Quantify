import { STUDENT, TEACHER, apiPost, assert, step, withE2E } from "./lib.mjs";

const COURSE = "fisica-experimental-i-2026";
const ID = "valor-de-referencia";
const NAME = "Valor de referencia";

const getJson = (page, url) => page.evaluate(async (u) => (await fetch(u)).json(), url);
const refTable = "#submission-detail-body table.reference-compare";

async function openCourse(page) {
  await page.click('.tab.teacher-only[data-view="courses"]');
  await page.click(`[data-course-open][data-course-id="${COURSE}"]`);
}

async function openStudentSubmission(page, id) {
  await page.click('.tab.student-only[data-view="submissions"]');
  await page.click(`.submission-item[data-id="${id}"]`);
  await page.locator("#submission-detail-body h2, #submission-detail-body h3").first().waitFor();
}

await withE2E({ port: process.env.E2E_PORT ?? "8214", dbName: "quantify-valor-referencia.db" }, async ({ login }) => {
  step("docente: crea y habilita una práctica con un resultado final");
  const { page, context } = await login(TEACHER, "docente");
  const base = `/api/practices/${ID}`;
  await apiPost(page, "/api/practices", { name: NAME, analysis_kind: "estadistico" });
  await apiPost(page, `${base}/quantities`, { symbol: "a", name: "Lado", unit: "m", repeated: true, quantity: "longitud" });
  await apiPost(page, `${base}/results`, { symbol: "L", name: "Largo", unit: "m", formula: "2*a", is_final: true });
  await apiPost(page, `${base}/status`, { status: "publicada" });
  await page.reload();
  await page.waitForSelector("#app-shell:not(.hidden)");
  await openCourse(page);
  await page.selectOption('#course-practice-form select[name="practice_id"]', ID);
  await page.click('#course-practice-form button[type="submit"]');
  await page.waitForSelector(`[data-disable-practice][data-practice-id="${ID}"]`);

  step("docente: carga la referencia del curso y la del subgrupo 1 del grupo del estudiante");
  const panel = page.locator(`[data-references][data-practice-id="${ID}"]`);
  await page.click(`[data-references-toggle][data-practice-id="${ID}"]`);
  const rows = panel.locator("tr[data-ref-row]");
  await rows.first().waitFor();
  const courseRow = rows.nth(0);
  await courseRow.locator('input[name="value"]').fill("2.1");
  await courseRow.locator('input[name="u_expanded"]').fill("0.04");
  await courseRow.locator("[data-ref-save]").click();
  await panel.locator("[data-ref-delete]").first().waitFor();
  const { courses } = await getJson(page, "/api/academic/context");
  const group = courses.find((c) => c.id === COURSE).groups.find((g) => g.members.some((m) => m.email === STUDENT.email));
  assert(group, "no se encontró el grupo del estudiante");
  const subRow = panel.locator(`tr[data-ref-row][data-group-id="${group.id}"][data-subgroup="1"]`);
  const placeholder = await subRow.locator('input[name="value"]').getAttribute("placeholder");
  assert(placeholder === "2.1", `el subgrupo debía heredar 2.1 como placeholder: ${placeholder}`);
  const groupRow = panel.locator(`tr[data-ref-row][data-group-id="${group.id}"][data-subgroup=""]`);
  await groupRow.locator('input[name="value"]').fill("9");
  await subRow.locator('input[name="value"]').fill("2.02");
  const typedU = await subRow.locator('input[name="u_expanded"]').getAttribute("placeholder");
  assert(typedU === "exacta", `con valor propio, U vacía debía decir «exacta»: ${typedU}`);
  await subRow.locator('input[name="u_expanded"]').fill("0.02");
  await subRow.locator("[data-ref-save]").click();
  await panel.locator("[data-ref-delete]").nth(1).waitFor();
  const kept = await groupRow.locator('input[name="value"]').inputValue();
  assert(kept === "9", `lo tipeado sin guardar en otra fila debía conservarse: ${kept}`);
  const savedK = await subRow.locator('input[name="k"]').inputValue();
  assert(savedK === "2", `la fila guardada debía mostrar k = 2: ${savedK}`);
  const saved = await getJson(page, `/api/academic/courses/${COURSE}/practices/${ID}/references`);
  assert(saved.references.length === 2 && saved.references.some((r) => r.subgroup_number === 1 && r.value === 2.02), `referencias inesperadas: ${JSON.stringify(saved)}`);

  step("docente: lo tipeado sin guardar sobrevive a cerrar el panel y redibujar el curso");
  await page.click(`[data-references-toggle][data-practice-id="${ID}"]`);
  await page.click('#course-profile-form button[type="submit"]');
  await page.waitForSelector('#course-profile-form .submission-meta:has-text("Cambios guardados")');
  await page.click(`[data-references-toggle][data-practice-id="${ID}"]`);
  await groupRow.locator('input[name="value"]').waitFor();
  const redrawn = await groupRow.locator('input[name="value"]').inputValue();
  assert(redrawn === "9", `lo tipeado debía seguir tras cerrar y redibujar: ${redrawn}`);
  await context.close();

  step("estudiante del subgrupo 1: entrega con su resultado");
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
      const measurements = def.quantities.map((q) => ({ quantity_id: q.id, instrument_id: null, scale_id: null, values: [1.0, 1.01, 0.99, 1.0], given_u: null }));
      const response = await fetch("/api/submissions/form", {
        method: "POST",
        headers,
        body: JSON.stringify({
          course_id: course.id,
          group_id: course.groups[0].id,
          practice_id: practiceId,
          subgroup_number: 1,
          measurements,
          student_results: [{ symbol: "L", value: 2.0, u_expanded: 0.02 }],
        }),
      });
      return response.ok ? { id: (await response.json()).id } : { error: await response.text() };
    },
    { courseId: COURSE, practiceId: ID },
  );
  assert(!created.error, `no se pudo crear la entrega: ${created.error}`);
  await sPage.context().close();

  step("docente: ve la tabla con la referencia del subgrupo y habilita los resultados");
  const { page: tPage, context: tContext } = await login(TEACHER, "docente");
  await tPage.click('.tab.teacher-only[data-view="submissions"]');
  await tPage.click(`.submission-item[data-id="${created.id}"]`);
  const table = tPage.locator(refTable);
  await table.waitFor();
  const text = (await table.textContent()) ?? "";
  assert(text.includes("2,02 ± 0,02") && text.includes("subgrupo"), `debía usar la referencia del subgrupo: ${text}`);
  assert((await table.locator("td.verdict-pass, td.verdict-fail").count()) === 2, "debía haber veredicto para la app y el alumno");
  await apiPost(tPage, `/api/submissions/${created.id}/review`, { status: "aprobada", score: 9, teacher_comment: "", results_visible: true });
  await tContext.close();

  step("estudiante: con show_reference apagado no ve la referencia");
  const { page: s2, context: s2Context } = await login(STUDENT, "estudiante");
  const hidden = await getJson(s2, `/api/submissions/${created.id}`);
  assert(Object.keys(hidden.references ?? {}).length === 0, `no debía recibir referencias: ${JSON.stringify(hidden.references)}`);
  await openStudentSubmission(s2, created.id);
  assert((await s2.locator(refTable).count()) === 0, "el alumno no debía ver la tabla");
  await s2Context.close();

  step("docente: activa «Mostrar al alumno»");
  const { page: t2, context: t2Context } = await login(TEACHER, "docente");
  await openCourse(t2);
  const panel2 = t2.locator(`[data-references][data-practice-id="${ID}"]`);
  await t2.click(`[data-references-toggle][data-practice-id="${ID}"]`);
  const toggle = panel2.locator("[data-show-reference]");
  await toggle.waitFor();
  await toggle.check();
  await t2.waitForFunction(
    async ({ c, p }) => (await (await fetch(`/api/academic/courses/${c}/practices/${p}/references`)).json()).show_reference,
    { c: COURSE, p: ID },
  );
  await t2Context.close();

  step("estudiante: ve la tabla con su resultado y el de la app");
  const { page: s3 } = await login(STUDENT, "estudiante");
  await openStudentSubmission(s3, created.id);
  const sTable = s3.locator(refTable);
  await sTable.waitFor();
  assert((await sTable.locator("td.verdict-pass, td.verdict-fail").count()) === 2, "el alumno debía ver ambos veredictos");
});
