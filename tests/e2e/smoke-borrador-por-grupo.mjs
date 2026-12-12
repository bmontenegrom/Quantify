import { STUDENT, addStudentToSecondGroup, assert, step, withE2E } from "./lib.mjs";

const PORT = process.env.E2E_PORT ?? "8197";
const L_VALUE = '.measurement-row--given:has-text("Longitud") .measure-given-value';

await withE2E({ port: PORT, dbName: "quantify-borrador-por-grupo.db" }, async ({ login }) => {
  await addStudentToSecondGroup(login);
  const { page } = await login(STUDENT, "estudiante");
  const openForm = async () => {
    await page.click('#practice-nav-children .nav-child:has-text("Tratamiento estad")');
    await page.waitForSelector(L_VALUE);
  };
  const switchGroup = async (group) => {
    await page.selectOption("#group-select", group);
    await page.waitForTimeout(800);
    await page.waitForSelector(L_VALUE);
  };

  step("estudiante: está en dos grupos del curso");
  await openForm();
  const groups = await page.locator("#group-select option").evaluateAll((os) => os.map((o) => o.value).filter(Boolean));
  assert(groups.length >= 2, `el estudiante debía estar en dos grupos (vi: ${groups})`);
  const [a, b] = groups;

  step("estudiante: un borrador por grupo");
  await switchGroup(a);
  await page.fill(L_VALUE, "111");
  await page.waitForTimeout(600);
  await switchGroup(b);
  await page.fill(L_VALUE, "222");
  await page.waitForTimeout(600);

  step("estudiante: al volver al primer grupo aparece su borrador, no el del otro");
  await switchGroup(a);
  assert((await page.inputValue(L_VALUE)) === "111", `el borrador del grupo A debía ser 111 (vi: ${await page.inputValue(L_VALUE)})`);
  await switchGroup(b);
  assert((await page.inputValue(L_VALUE)) === "222", `el borrador del grupo B debía ser 222 (vi: ${await page.inputValue(L_VALUE)})`);
});
