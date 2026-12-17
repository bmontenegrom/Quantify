import { STUDENT, TEACHER, apiPost, assert, cancelDemoSubmission, revealFolds, step, withE2E } from "./lib.mjs";

const PRACTICE = "fluidos-1";
const DATA = {
  h: { values: [0.3, 0.2, 0.1], given_u: 1e-3 },
  V: { point_replicas: [[1e-4, 1.1e-4], [1e-4, 1.1e-4], [1e-4, 1.1e-4]] },
  t: { point_replicas: [[10, 10.4], [15, 15.6], [30, 31]] },
  R: { values: [5e-4], given_u: 1e-6 },
  L: { values: [0.1], given_u: 1e-4 },
  g: { values: [9.8], given_u: 0.01 },
  rho: { values: [1000] },
  Temp: { values: [20] },
};

await withE2E({ port: process.env.E2E_PORT ?? "8215", dbName: "quantify-regresion-ponderada.db" }, async ({ login }) => {
  step("docente: elige el ajuste ponderado en el editor y publica la versión nueva");
  const { page } = await login(TEACHER, "docente");
  page.on("dialog", (dialog) => dialog.accept());
  await page.click('.tab.teacher-only[data-view="practices"]');
  await page.click(`[data-practice-open][data-practice-id="${PRACTICE}"]`);
  await revealFolds(page, "#practice-workspace [data-regression-fit]:not([data-part-id])");
  await page.selectOption("#practice-workspace [data-regression-fit]:not([data-part-id])", "ponderado");
  await page.waitForFunction(() =>
    (document.querySelector("#practice-workspace .practice-status")?.textContent ?? "").includes("Ajuste ponderado"),
  );
  await page.click("[data-practice-publish-version]");
  await page.waitForFunction(() => !document.querySelector("#practice-workspace .draft-changes"));
  const def = await page.evaluate(async (id) => (await fetch(`/api/practices/${id}/definition`)).json(), PRACTICE);
  assert(def.regression?.weighted === true, `la definición publicada debía ser ponderada: ${JSON.stringify(def.regression)}`);

  step("estudiante: entrega con la versión nueva");
  const { page: sPage } = await login(STUDENT, "estudiante");
  await cancelDemoSubmission(sPage, PRACTICE);
  const created = await sPage.evaluate(
    async ({ practiceId, data }) => {
      const me = await (await fetch("/api/auth/me")).json();
      const { courses } = await (await fetch("/api/academic/context")).json();
      const course = courses[0];
      const headers = { "content-type": "application/json", "x-csrf-token": me.csrf_token };
      await fetch(`/api/academic/groups/${course.groups[0].id}/practice-subgroup`, {
        method: "POST",
        headers,
        body: JSON.stringify({ practice_id: practiceId, subgroup_number: 1 }),
      });
      const def = await (await fetch(`/api/practices/${practiceId}/definition`)).json();
      const measurements = def.quantities.map((q) => ({
        quantity_id: q.id,
        instrument_id: null,
        scale_id: null,
        values: [],
        given_u: null,
        ...data[q.symbol],
      }));
      const response = await fetch("/api/submissions/form", {
        method: "POST",
        headers,
        body: JSON.stringify({ course_id: course.id, group_id: course.groups[0].id, practice_id: practiceId, subgroup_number: 1, measurements }),
      });
      return response.ok ? { id: (await response.json()).id } : { error: await response.text() };
    },
    { practiceId: PRACTICE, data: DATA },
  );
  assert(!created.error, `no se pudo crear la entrega: ${created.error}`);
  const detail = await page.evaluate(async (id) => (await fetch(`/api/submissions/${id}`)).json(), created.id);
  const reg = detail.analysis?.regression;
  assert(reg?.weighted === true && reg.chi_squared != null, `el ajuste debía ser ponderado con χ²: ${JSON.stringify(reg)}`);

  step("docente: la entrega rotula el ajuste ponderado con su χ²");
  await page.click('.tab.teacher-only[data-view="submissions"]');
  await page.click(`.submission-item[data-id="${created.id}"]`);
  const body = page.locator("#submission-detail-body");
  await body.locator("text=Ajuste ponderado (1/u_y²)").first().waitFor();
  assert(((await body.textContent()) ?? "").includes("χ² ="), "la entrega debía mostrar χ²");

  step("docente: con partes, la práctica sigue eligiendo el ajuste y la parte hereda o tiene el suyo");
  const part = await apiPost(page, `/api/practices/${PRACTICE}/parts`, { title: "Ajuste" });
  await page.reload();
  await page.waitForSelector("#app-shell:not(.hidden)");
  await page.click('.tab.teacher-only[data-view="practices"]');
  await page.click(`[data-practice-open][data-practice-id="${PRACTICE}"]`);
  await revealFolds(page, "#practice-workspace [data-regression-fit]:not([data-part-id])");
  const practiceFit = page.locator("#practice-workspace [data-regression-fit]:not([data-part-id])");
  const partFit = page.locator(`#practice-workspace [data-regression-fit][data-part-id="${part.id}"]`);
  assert((await practiceFit.inputValue()) === "ponderado", "la práctica con partes debía mostrar su ajuste");
  assert((await partFit.inputValue()) === "", "la parte nueva debía heredar el ajuste");
  assert(
    (await partFit.locator('option[value=""]').textContent()).includes("Ponderado"),
    "la opción de herencia debía nombrar el ajuste de la práctica",
  );
  const partRegression = async () =>
    (await page.evaluate(async (id) => (await fetch(`/api/practices/${id}/definition`)).json(), PRACTICE)).parts.find(
      (p) => p.id === part.id,
    ).regression ?? null;
  const choose = async (select, value, status) => {
    await select.selectOption(value);
    await page.waitForFunction(
      (text) => (document.querySelector("#practice-workspace .practice-status")?.textContent ?? "").includes(text),
      status,
    );
  };
  await choose(partFit, "comun", "Ajuste común guardado");
  assert((await partRegression())?.weighted === false, "la parte debía tener ajuste común propio");
  await page.waitForSelector("#practice-workspace [data-regression-override]");
  assert(
    (await page.textContent("#practice-workspace [data-regression-override]")).includes("La parte Ajuste tiene su propio ajuste"),
    "la práctica debía avisar que la parte reemplaza su ajuste",
  );
  await choose(partFit, "", "La parte hereda el ajuste de la práctica");
  assert((await partRegression()) === null, "la parte debía volver a heredar");
  await page.waitForSelector("#practice-workspace [data-regression-override]", { state: "detached" });
  await choose(practiceFit, "comun", "Ajuste común guardado");
  assert((await partFit.locator('option[value=""]').textContent()).includes("Común"), "la herencia debía seguir a la práctica");
});
