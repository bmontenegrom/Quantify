import { STUDENT, TEACHER, apiPost, assert, cancelDemoSubmission, step, withE2E } from "./lib.mjs";

const PORT = process.env.E2E_PORT ?? "8233";
const COURSE = "fisica-experimental-i-2026";
const GROUP = "fisica-exp-i-grupo-1";
const PRACTICE = "p1-estadistica";
const ABSENT = { email: "ausente@quantify.local", password: "clave-segura" };

const yesterday = new Date(Date.now() - 27 * 3600_000).toISOString().slice(0, 10);

await withE2E({ port: PORT, dbName: "quantify-asistencia.db" }, async ({ login }) => {
  step("estudiante: cancela su entrega de demo para que solo cuente la pregunta");
  const { page: sp } = await login(STUDENT, "estudiante");
  await cancelDemoSubmission(sp, PRACTICE);

  step("docente: inscribe a un alumno sin entregas y vence la práctica para el grupo");
  const { page } = await login(TEACHER, "docente");
  const user = await apiPost(page, "/api/users", { ...ABSENT, display_name: "Ana Ausente", role: "estudiante" });
  await apiPost(page, `/api/academic/courses/${COURSE}/members`, { user_id: user.id });
  await apiPost(page, `/api/academic/groups/${GROUP}/members`, { user_id: user.id });
  await apiPost(page, `/api/academic/groups/${GROUP}/practices/${PRACTICE}/dates`, { due_date: yesterday });
  await page.reload();
  await page.waitForSelector("#app-shell:not(.hidden)");

  step("docente: crea una pregunta vinculada a la práctica");
  await page.click('.tab[data-view="gradebook"]:visible');
  await page.selectOption("#gradebook-course-filter", COURSE);
  await page.selectOption('#grade-category-form select[name="kind"]', "pregunta");
  await page.fill('#grade-category-form input[name="name"]', "Preguntas en clase");
  await page.check('#grade-category-form input[name="equal_items"]');
  await page.fill('#grade-category-form input[name="total_points"]', "10");
  await page.click('#grade-category-form button[type="submit"]');
  await page.waitForFunction(() => document.querySelector("#grade-status")?.textContent === "Categoría creada");
  const create = page.locator("[data-item-create]").first();
  await create.locator('input[name="name"]').fill("Pregunta P1");
  await create.locator('input[name="max_points"]').fill("10");
  await create.locator('select[name="practice_id"]').selectOption(PRACTICE);
  await create.locator('button[type="submit"]').click();
  await page.waitForSelector('[data-item-edit] input[value="Pregunta P1"]');
  assert(
    (await page.locator('[data-item-edit] select[name="practice_id"]').first().inputValue()) === PRACTICE,
    "la pregunta debía quedar vinculada a la práctica",
  );

  const presentOf = (email) =>
    page.evaluate(
      async ({ course, email, practice }) => {
        const book = (await (await fetch("/api/grades")).json()).find((b) => b.course.id === course);
        return book.students.find((s) => s.student.email === email).attendance.find((c) => c.practice_id === practice).present;
      },
      { course: COURSE, email, practice: PRACTICE },
    );
  assert((await presentOf(STUDENT.email)) === false, "sin entrega ni nota el estudiante debía figurar con falta");

  step("docente: carga la nota de la pregunta al estudiante");
  const card = page.locator("#teacher-gradebook tr[data-grade-card]").filter({ hasText: STUDENT.email });
  await card.locator(".grade-input").first().fill("6");
  await card.locator(".grade-input").first().blur();
  await page.waitForFunction(() => document.querySelector("#grade-status")?.textContent === "Nota guardada");

  step("docente: en Asistencia ve ✓ al estudiante y ✗ al que no entregó");
  await page.click('.tab[data-view="attendance"]:visible');
  await page.selectOption("#attendance-course", COURSE);
  const cellOf = (email) => page.locator("#attendance-grid tr").filter({ hasText: email }).locator(`button[data-practice-id="${PRACTICE}"]`);
  const expectCell = async (email, text, corrected) => {
    await page.waitForFunction(
      ({ email, practice, text, corrected }) => {
        const row = [...document.querySelectorAll("#attendance-grid tr")].find((tr) => tr.textContent.includes(email));
        const button = row?.querySelector(`button[data-practice-id="${practice}"]`);
        return button && !button.disabled && button.firstChild?.textContent === text && !!button.querySelector("small") === corrected;
      },
      { email, practice: PRACTICE, text, corrected },
      { timeout: 10_000 },
    ).catch(async () => {
      throw new Error(`${email}: esperaba «${text}»${corrected ? " corregida" : ""}, vi «${await cellOf(email).textContent()}»`);
    });
  };
  await expectCell(STUDENT.email, "✓", false);
  await expectCell(ABSENT.email, "✗", false);

  step("docente: corrige la falta y queda «corregida»");
  await cellOf(ABSENT.email).click();
  await expectCell(ABSENT.email, "✓", true);

  step("docente: vuelve a hacer clic y regresa al registro sin marca");
  await cellOf(ABSENT.email).click();
  await expectCell(ABSENT.email, "✗", false);

  step("docente: «Faltó a alguna» deja solo al que faltó");
  await page.check("#attendance-missed-any");
  await page.waitForFunction((email) => !document.querySelector("#attendance-grid").textContent.includes(email), STUDENT.email);
  assert(await cellOf(ABSENT.email).count(), "el que faltó debía seguir en la grilla");

  step("estudiante: ve «Asistió» en sus notas");
  const studentRow = async (who) => {
    await who.reload();
    await who.waitForSelector("#app-shell:not(.hidden)");
    await who.click('.tab[data-view="grades"]:visible');
    await who.waitForSelector("#student-grades .student-attendance");
    return who.locator("#student-grades .student-attendance tr").filter({ hasText: "Tratamiento estad" }).textContent();
  };
  const own = await studentRow(sp);
  assert(own.includes("Asistió"), `el estudiante debía ver «Asistió»: ${own}`);

  step("alumno sin entrega: ve «Faltó»");
  const { page: ap } = await login(ABSENT, "ausente");
  const absent = await studentRow(ap);
  assert(absent.includes("Faltó"), `el alumno debía ver «Faltó»: ${absent}`);
});
