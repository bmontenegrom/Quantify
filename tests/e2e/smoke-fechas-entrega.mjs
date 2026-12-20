import { TEACHER, STUDENT, assert, revealFolds, step, withE2E } from "./lib.mjs";
import { dueLabel } from "../../static/lib.js";

const PORT = process.env.E2E_PORT ?? "8231";
const GROUP = "fisica-exp-i-grupo-1";
const PRACTICE = "p1-estadistica";

const DAY = 86_400_000;
const iso = (ms) => new Date(ms).toISOString().slice(0, 10);
const addDays = (date, days) => iso(Date.parse(`${date}T00:00:00Z`) + days * DAY);
const monday = (date) => addDays(date, -((new Date(`${date}T00:00:00Z`).getUTCDay() + 6) % 7));
const ddmm = (date) => date.slice(8, 10) + "/" + date.slice(5, 7);
const ddmmyyyy = (date) => `${ddmm(date)}/${date.slice(0, 4)}`;

const today = iso(Date.now() - 3 * 3600_000);
const picked = addDays(today, -30);
const session = addDays(monday(picked), 1);
const due = addDays(session, 7);
const moved = addDays(session, 2);
const future = addDays(today, 10);

await withE2E({ port: PORT, dbName: "quantify-fechas-entrega.db" }, async ({ login }) => {
  step("docente: pone el grupo los martes");
  const { page } = await login(TEACHER, "docente");
  await page.click('.tab[data-view="groups"]:visible');
  await page.click(`[data-group-open][data-group-id="${GROUP}"]`);
  await page.selectOption('#group-profile-form select[name="weekday"]', "2");
  await page.click('#group-profile-form button[type="submit"]');
  await page.waitForFunction(() => document.querySelector("#group-profile-form")?.textContent.includes("Cambios guardados"));

  step("docente: elige la semana de la práctica en la ficha del curso");
  await page.click('.tab[data-view="courses"]:visible');
  await page.click("[data-course-open]");
  const week = `[data-practice-week][data-practice-id="${PRACTICE}"]`;
  await revealFolds(page, week);
  await page.fill(week, picked);
  await page.locator(week).blur();
  await page.waitForFunction(
    ({ week, text }) => document.querySelector(week)?.closest("label")?.textContent.includes(text),
    { week, text: `Semana del lunes ${ddmm(monday(picked))}` },
  );
  assert((await page.inputValue(week)) === monday(picked), "la semana debía guardarse como su lunes");

  step("docente: ve la clase y el vencimiento calculados en el grupo");
  await page.click('.tab[data-view="groups"]:visible');
  await page.click(`[data-group-open][data-group-id="${GROUP}"]`);
  const row = `[data-group-dates] tr[data-practice-id="${PRACTICE}"]`;
  await revealFolds(page, "[data-group-dates]");
  await page.waitForSelector(row);
  const values = async () => ({
    session: await page.inputValue(`${row} [data-date-field="session_date"]`),
    due: await page.inputValue(`${row} [data-date-field="due_date"]`),
    changed: await page.locator(`${row} .chip`).count(),
  });
  const expectRow = async (expected, what) => {
    await page.waitForFunction(
      ({ row, expected }) =>
        document.querySelector(`${row} [data-date-field="session_date"]`)?.value === expected.session &&
        document.querySelector(`${row} [data-date-field="due_date"]`)?.value === expected.due &&
        document.querySelectorAll(`${row} .chip`).length === expected.changed,
      { row, expected },
      { timeout: 10_000 },
    ).catch(async () => {
      throw new Error(`${what}: esperaba ${JSON.stringify(expected)}, vi ${JSON.stringify(await values())}`);
    });
  };
  await expectRow({ session, due, changed: 0 }, "fechas calculadas");

  step("docente: mueve la clase (recuperación) y el vencimiento se corre");
  await page.fill(`${row} [data-date-field="session_date"]`, moved);
  await page.focus(`${row} [data-date-field="due_date"]`);
  await expectRow({ session: moved, due: addDays(moved, 7), changed: 1 }, "clase movida");
  await page.waitForFunction(
    (row) => document.activeElement === document.querySelector(`${row} [data-date-field="due_date"]`),
    row,
  );

  step("docente: tipea una clase en otra práctica y restablece esta: se guardan las dos cosas");
  const otherId = await page.locator("[data-group-dates] tr[data-practice-id]").evaluateAll(
    (rows, practice) => rows.map((r) => r.dataset.practiceId).find((id) => id !== practice),
    PRACTICE,
  );
  const otherRow = `[data-group-dates] tr[data-practice-id="${otherId}"]`;
  await page.fill(`${otherRow} [data-date-field="session_date"]`, moved);
  await page.click(`${row} [data-reset-dates]`);
  await expectRow({ session, due, changed: 0 }, "restablecido");
  await page.waitForFunction(
    ({ otherRow, moved }) =>
      document.querySelector(`${otherRow} [data-date-field="session_date"]`)?.value === moved &&
      document.querySelectorAll(`${otherRow} .chip`).length === 1,
    { otherRow, moved },
  );
  await page.click(`${otherRow} [data-reset-dates]`);
  await page.waitForFunction((otherRow) => document.querySelectorAll(`${otherRow} .chip`).length === 0, otherRow);

  step("estudiante: ve el plazo vencido y no puede entregar");
  const { page: sp } = await login(STUDENT, "estudiante");
  await sp.click('#practice-nav-children .nav-child:has-text("Tratamiento estad")');
  await sp.selectOption("#group-select", GROUP);
  const option = () => sp.locator(`#practice-select option[value="${PRACTICE}"]`).textContent();
  assert((await option()).includes("Plazo vencido"), `la práctica debía decir «Plazo vencido» (vi: ${await option()})`);
  await sp.waitForFunction(() => {
    const button = document.querySelector("#submit-button");
    return button?.disabled && button.textContent === "Plazo vencido";
  });

  step("estudiante: con un informe ya existente en el subgrupo también ve el plazo vencido");
  await sp.route("**/api/submissions/existing?*", (route) =>
    route.fulfill({ contentType: "application/json", body: JSON.stringify({ submission_id: "x", is_member: true, can_accept: false }) }),
  );
  if (!(await sp.isDisabled("#subgroup-select"))) await sp.selectOption("#subgroup-select", "1");
  const other = await sp.locator("#practice-select option").evaluateAll(
    (options, practice) => options.map((o) => o.value).find((v) => v && v !== practice),
    PRACTICE,
  );
  const banner = () => document.querySelector("#measurement-fields")?.textContent.includes("Ya sos miembro");
  const pick = (id) =>
    sp.evaluate((id) => {
      const select = document.querySelector("#practice-select");
      select.value = id;
      select.dispatchEvent(new Event("change", { bubbles: true }));
    }, id);
  const buttonIs = ({ disabled, text }) => {
    const button = document.querySelector("#submit-button");
    return button?.disabled === disabled && button.textContent === text;
  };
  await pick(other);
  await sp.waitForFunction(banner);
  await sp.waitForFunction(buttonIs, { disabled: false, text: "Entregar" });
  await pick(PRACTICE);
  await sp.waitForFunction(banner);
  await sp.waitForFunction(buttonIs, { disabled: true, text: "Plazo vencido" });
  await sp.unroute("**/api/submissions/existing?*");

  step("estudiante: la API rechaza la entrega con el mensaje");
  const rejected = await sp.evaluate(
    async ({ group, practice }) => {
      const me = await (await fetch("/api/auth/me")).json();
      const response = await fetch("/api/submissions/form", {
        method: "POST",
        headers: { "content-type": "application/json", "x-csrf-token": me.csrf_token },
        body: JSON.stringify({ course_id: "fisica-experimental-i-2026", group_id: group, practice_id: practice, measurements: [] }),
      });
      return { status: response.status, text: await response.text() };
    },
    { group: GROUP, practice: PRACTICE },
  );
  const message = `El plazo de entrega de esta práctica venció el ${ddmmyyyy(due)}.`;
  assert(rejected.status === 400 && rejected.text.includes(message), `esperaba 400 con «${message}» (vi: ${rejected.status} ${rejected.text})`);

  step("docente: extiende el plazo y el estudiante vuelve a poder entregar");
  await page.fill(`${row} [data-date-field="due_date"]`, future);
  await page.locator(`${row} [data-date-field="due_date"]`).press("Enter");
  await expectRow({ session, due: future, changed: 1 }, "plazo extendido");
  await pick(other);
  await pick(PRACTICE);
  const expected = dueLabel(future, today);
  await sp.waitForFunction(
    ({ practice, expected }) => document.querySelector(`#practice-select option[value="${practice}"]`)?.textContent.includes(expected),
    { practice: PRACTICE, expected },
  );
  await sp.waitForFunction(() => {
    const button = document.querySelector("#submit-button");
    return button && !button.disabled && button.textContent === "Entregar";
  });

  step("docente: vacía la fecha de entrega y vuelve a la calculada");
  await page.fill(`${row} [data-date-field="due_date"]`, "");
  await page.locator(`${row} [data-date-field="due_date"]`).press("Enter");
  await expectRow({ session, due, changed: 0 }, "entrega vaciada");

  step("docente: vacía la semana de la práctica y se queda sin semana");
  await page.click('.tab[data-view="courses"]:visible');
  await page.click("[data-course-open]");
  await revealFolds(page, week);
  await page.fill(week, "");
  await page.locator(week).press("Enter");
  await page.waitForFunction(
    (week) => !document.querySelector(week)?.value && !document.querySelector(`[data-clear-week][data-practice-id="${document.querySelector(week)?.dataset.practiceId}"]`),
    week,
  );
});
