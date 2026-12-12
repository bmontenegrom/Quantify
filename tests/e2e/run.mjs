
import { STUDENT, TEACHER, assert, cancelDemoSubmission, step, withE2E } from "./lib.mjs";

const PORT = process.env.E2E_PORT ?? "8123";
const REVIEW_COMMENT = "Muy buen trabajo (E2E)";
const STUDENT_COMMENT = "No pude tomar réplicas extra por falta de tiempo (E2E)";

async function studentSubmitsP1(page) {
  await cancelDemoSubmission(page, "p1-estadistica");
  step("estudiante: abre la práctica P1 (péndulo, tratamiento estadístico)");
  await page.click('#practice-nav-children .nav-child:has-text("Tratamiento estad")');
  await page.waitForSelector(".measurement-row--chrono");
  await page.selectOption("#subgroup-select", "1");

  step("estudiante: registra períodos del Operador 1 con el cronómetro");
  const chronoRow = page.locator('.measurement-row--chrono[data-operator-index="0"]');
  assert(await chronoRow.isVisible(), "el cronómetro del Operador 1 debía verse en su pestaña");
  await chronoRow.locator(".chrono-start").click();
  for (let i = 0; i < 6; i++) {
    await page.waitForTimeout(120);
    await chronoRow.locator(".chrono-mark").click();
  }
  await chronoRow.locator(".chrono-stop").click();
  const chronoCount = await chronoRow.locator(".chrono-count").textContent();
  assert(/3 lecturas/.test(chronoCount ?? ""), `el cronómetro debía producir 3 lecturas (vi: "${chronoCount}")`);

  step("estudiante: completa L (dato de cátedra) y t_med (sin incertidumbre, sin instrumento)");
  const lRow = page.locator('.measurement-row--given:has-text("Longitud")');
  const [lUnit, uUnit] = [lRow.locator(".unit-select").nth(0), lRow.locator(".unit-select").nth(1)];
  await lUnit.selectOption({ label: "cm" });
  await uUnit.selectOption({ label: "mm" });
  await lRow.locator(".measure-given-value").fill("100");
  await lRow.locator(".measure-given-u").fill("2");

  step("estudiante: al recargar, el borrador conserva la unidad elegida y lo tipeado");
  await page.waitForTimeout(600);
  await page.reload();
  await page.click('#practice-nav-children .nav-child:has-text("Tratamiento estad")');
  await page.waitForSelector(".measurement-row--chrono");
  await page.selectOption("#subgroup-select", "1");
  await lRow.locator(".measure-given-value").waitFor();
  const restored = await lRow.evaluate((row) => [...row.querySelectorAll(".replica-input-wrap")].map((w) =>
    `${w.querySelector("input").value} ${w.querySelector(".unit-select").selectedOptions[0].textContent}`));
  assert(restored.join(" / ") === "100 cm / 2 mm", `el borrador debía volver como 100 cm / 2 mm (vi: ${restored.join(" / ")})`);
  const tMedRow = page.locator('.measurement-row--given:has-text("semiamplitud")');
  await tMedRow.locator(".measure-given-value").fill("12.5");
  assert(
    (await tMedRow.locator(".measure-given-u").count()) === 0,
    "t_med no debía tener campo de incertidumbre U",
  );

  step("estudiante: agrega observaciones opcionales");
  await page.fill("#student-comment", STUDENT_COMMENT);

  step("estudiante: entrega el formulario");
  await page.click("#submit-button");
  await page.waitForSelector('#submit-status:has-text("Entrega guardada")', { timeout: 15_000 });

  step("estudiante: el cálculo automático sigue oculto (gating en el server)");
  const latest = await page.locator("#latest-result").textContent();
  assert(
    (latest ?? "").includes("El docente todavia no habilito"),
    "la entrega recién creada no debía mostrar el cálculo automático al estudiante",
  );
  assert(
    (latest ?? "").includes(STUDENT_COMMENT),
    "las observaciones del alumno debían verse aunque el análisis esté oculto",
  );
}

async function studentSavesOwnResults(page) {
  step("estudiante: abre la entrega y carga sus cálculos");
  await page.click('.tab.student-only[data-view="submissions"]');
  await page.click('.submission-item:has-text("Subgrupo 1")');
  await page.waitForSelector(".student-results-form");
  await page.fill('.student-value[data-symbol="g#1"]', "9.78");
  await page.fill('.student-u[data-symbol="g#1"]', "0.08");
  await page.$eval(".student-results-form", (form) => { form.dataset.e2ePrev = "1"; });
  await page.click('.student-results-form button[type="submit"]');
  await page.waitForSelector(".student-results-form:not([data-e2e-prev])");
}

async function teacherReviews(page) {
  step("docente: abre la entrega de Subgrupo 1");
  await page.click('.tab.teacher-only[data-view="submissions"]');
  const opened = page.locator(".submission-subgroup-group .submission-item").first();
  const submissionId = await opened.getAttribute("data-id");
  await opened.click();
  await page.waitForSelector(".review-form");

  step("docente: L cargada en cm y su U en mm se guardaron en metros");
  const { mean, u } = await page.evaluate(async (id) => {
    const detail = await (await fetch(`/api/submissions/${encodeURIComponent(id)}`)).json();
    const l = detail.analysis.quantities.find((q) => q.symbol === "L");
    return { mean: l.result.mean, u: l.result.u_expanded };
  }, submissionId);
  assert(Math.abs(mean - 1) < 1e-12 && Math.abs(u - 0.002) < 1e-12, `L debía quedar 1 ± 0,002 m (vi ${mean} ± ${u})`);

  step("docente: ve el análisis automático y la comparación del alumno");
  const detail = await page.locator("#submission-detail-body").textContent();
  assert((detail ?? "").includes("Mensurandos"), "el docente debía ver los mensurandos derivados");
  assert(
    (detail ?? "").includes("Comparación: tus cálculos vs automático"),
    "el docente debía ver la tabla de comparación",
  );
  assert(
    (detail ?? "").includes(STUDENT_COMMENT),
    "el docente debía ver las observaciones del alumno sin habilitar la visibilidad",
  );

  step("docente: guarda la corrección y habilita la visibilidad");
  await page.selectOption('.review-form select[name="status"]', "aprobada");
  await page.fill('.review-form input[name="score"]', "9");
  await page.fill('.review-form textarea[name="teacher_comment"]', REVIEW_COMMENT);
  await page.check('.review-form input[name="results_visible"]');
  await page.click('.review-form button[type="submit"]');
  await page.waitForSelector('.review-form:has-text("Revisada:")');
}

async function studentSeesResults(page) {
  step("estudiante: ahora ve análisis, comparación y comentario");
  await page.click('.tab.student-only[data-view="submissions"]');
  await page.click('.submission-item:has-text("Subgrupo 1")');
  await page.waitForSelector(".compare-table");
  const detail = await page.locator("#submission-detail-body").textContent();
  assert((detail ?? "").includes("u_A"), "el estudiante debía ver la tabla de incertidumbres");
  assert((detail ?? "").includes(REVIEW_COMMENT), "el estudiante debía ver el comentario del docente");
  assert(
    (detail ?? "").includes(STUDENT_COMMENT),
    "el estudiante debía seguir viendo sus propias observaciones",
  );
  assert(
    (detail ?? "").includes("quedó congelado"),
    "el formulario de cálculos propios debía quedar bloqueado",
  );
  const statusBadge = await page.locator("#submission-detail-body .status").first().textContent();
  assert((statusBadge ?? "").includes("aprobada"), `la entrega debía figurar aprobada (vi: "${statusBadge}")`);
}

await withE2E({ port: PORT, dbName: "quantify-e2e.db" }, async ({ login }) => {
  {
    const { context, page } = await login(STUDENT, "estudiante");
    await studentSubmitsP1(page);
    await studentSavesOwnResults(page);
    step("estudiante: cierra sesión");
    await page.click("#logout-button");
    await page.waitForSelector("#login-screen:not(.hidden)");
    await context.close();
  }

  {
    const { context, page } = await login(TEACHER, "docente");
    await teacherReviews(page);
    await context.close();
  }

  {
    const { context, page } = await login(STUDENT, "estudiante");
    await studentSeesResults(page);
    await context.close();
  }

  console.log("✓ entrega, revisión con visibilidad y comparación funcionan de punta a punta.");
});
