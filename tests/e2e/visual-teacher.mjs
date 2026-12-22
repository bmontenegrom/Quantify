
import { join } from "node:path";
import { ARTIFACTS, STUDENT, TEACHER, assert, step, withE2E } from "./lib.mjs";

const PORT = process.env.E2E_PORT ?? "8161";
const WIDTHS = [1366, 900];

async function layoutProblems(page) {
  return page.evaluate(() => {
    const problems = [];
    const root = document.documentElement;
    if (root.scrollWidth > root.clientWidth + 1) {
      problems.push(`la página tiene scroll horizontal (${root.scrollWidth} > ${root.clientWidth})`);
    }
    const visible = (el) => el.offsetParent !== null;
    for (const panel of document.querySelectorAll("main .panel")) {
      if (!visible(panel)) continue;
      const parent = panel.parentElement.getBoundingClientRect();
      const box = panel.getBoundingClientRect();
      if (box.right > parent.right + 1) {
        const title = panel.querySelector("h2, h3")?.textContent?.trim() ?? panel.id;
        problems.push(`el panel "${title}" se sale de su contenedor (${Math.round(box.right - parent.right)}px)`);
      }
    }
    for (const head of document.querySelectorAll("main .list-head")) {
      if (visible(head) && head.scrollWidth > head.clientWidth + 1) {
        problems.push(`el encabezado "${head.querySelector("h3")?.textContent?.trim()}" se desborda (${head.scrollWidth} > ${head.clientWidth})`);
      }
    }
    for (const box of document.querySelectorAll('main input[type="checkbox"], main input[type="radio"]')) {
      if (!visible(box)) continue;
      const { width, height } = box.getBoundingClientRect();
      if (width > 24 || height > 24) {
        problems.push(`un checkbox mide ${Math.round(width)}x${Math.round(height)}px`);
        break;
      }
    }
    return problems;
  });
}

async function check(page, name, found, widths = WIDTHS) {
  for (const width of widths) {
    await page.setViewportSize({ width, height: 900 });
    await page.waitForTimeout(150);
    await page.screenshot({ path: join(ARTIFACTS, `teacher-${name}-${width}.png`), fullPage: true });
    for (const problem of await layoutProblems(page)) found.push(`${name} a ${width}px: ${problem}`);
    if (width === WIDTHS[0]) {
      await page.evaluate(() => (document.documentElement.dataset.theme = "dark"));
      await page.screenshot({ path: join(ARTIFACTS, `teacher-${name}-dark.png`), fullPage: true });
      await page.evaluate(() => (document.documentElement.dataset.theme = "light"));
    }
  }
  await page.setViewportSize({ width: WIDTHS[0], height: 900 });
}

await withE2E({ port: PORT, dbName: "quantify-visual-teacher.db" }, async ({ login }) => {
  step("estudiante: crea una entrega de Hidrostática por API, para tener un detalle que revisar");
  const { page: sPage } = await login(STUDENT, "estudiante");
  const error = await sPage.evaluate(async () => {
    const me = await (await fetch("/api/auth/me")).json();
    const { courses } = await (await fetch("/api/academic/context")).json();
    const course = courses[0];
    const table = await fetch(`/api/academic/groups/${course.groups[0].id}/practice-subgroup`, {
      method: "POST",
      headers: { "content-type": "application/json", "x-csrf-token": me.csrf_token },
      body: JSON.stringify({ practice_id: "hidrostatica", subgroup_number: 1 }),
    });
    if (!table.ok) return `practice-subgroup: ${await table.text()}`;
    const def = await (await fetch("/api/practices/hidrostatica/definition")).json();
    const count = def.parts.find((p) => p.determinations)?.determinations.count;
    const measurements = def.quantities.map((q) => ({
      quantity_id: q.id,
      instrument_id: null,
      scale_id: null,
      values: q.per_determination ? [] : [q.default_value ?? 1],
      operator_replicas: q.per_determination ? Array.from({ length: count }, () => [q.default_value ?? 1]) : null,
      given_u: q.is_given && q.has_uncertainty ? 0.1 : null,
    }));
    const response = await fetch("/api/submissions/form", {
      method: "POST",
      headers: { "content-type": "application/json", "x-csrf-token": me.csrf_token },
      body: JSON.stringify({
        course_id: course.id,
        group_id: course.groups[0].id,
        practice_id: "hidrostatica",
        subgroup_number: 1,
        measurements,
      }),
    });
    return response.ok ? null : await response.text();
  });
  assert(error === null, `no se pudo crear la entrega de prueba: ${error}`);
  await sPage.context().close();

  step("docente: login");
  const { page } = await login(TEACHER, "docente");
  const found = [];

  const views = ["submissions", "gradebook", "students", "groups", "courses", "users", "practices", "instruments", "account"];
  for (const view of views) {
    step(`docente: vista ${view}`);
    await page.click(`.tab[data-view="${view}"]:visible`);
    await page.waitForTimeout(300);
    await check(page, view, found, view === "submissions" ? [...WIDTHS, 375] : WIDTHS);
  }

  step("docente: detalle de una entrega (corrección)");
  await page.click('.tab[data-view="submissions"]:visible');
  await page.click('.submission-item:has-text("Hidrost")');
  await page.waitForSelector(".review-form");
  await check(page, "submission-detail", found);

  for (const practice of ["fluidos-2", "hidrostatica"]) {
    step(`docente: detalle de la práctica ${practice}`);
    await page.click('.tab[data-view="practices"]:visible');
    await page.click(`[data-practice-open][data-practice-id="${practice}"]`);
    await page.waitForSelector("#practice-workspace:not(.hidden) #new-quantity-form", { state: "attached" });
    await check(page, `practice-${practice}`, found);
    await page.$$eval("details[data-add-panel], details[data-fold]", (all) => all.forEach((d) => (d.open = true)));
    await check(page, `practice-${practice}-forms`, found);
  }

  assert(found.length === 0, `problemas de layout:\n  ${found.join("\n  ")}`);
});
