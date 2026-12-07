import { ADMIN, TEACHER, apiPost, assert, step, withE2E } from "./lib.mjs";

const COURSE = "fisica-experimental-i-2026";

await withE2E({ port: process.env.E2E_PORT ?? "8205", dbName: "quantify-baja-curso.db" }, async ({ login }) => {
  step("admin: inscribe por error a un alumno nuevo");
  const { page: admin, context } = await login(ADMIN, "admin");
  const user = await apiPost(admin, "/api/users", {
    email: "baja@quantify.local",
    display_name: "Alumno Equivocado",
    role: "estudiante",
    password: "clave-segura",
  });
  await apiPost(admin, `/api/academic/courses/${COURSE}/members`, { user_id: user.id });
  await context.close();

  step("docente: lo da de baja desde la ficha del alumno");
  const { page } = await login(TEACHER, "docente");
  page.on("dialog", (dialog) => dialog.accept());
  await page.click('.tab[data-view="students"]:visible');
  await page.click(`[data-student-open][data-student-id="${user.id}"]`);
  await page.click(`[data-unenroll][data-course-id="${COURSE}"]`);
  await page.waitForFunction(
    () => !document.querySelector("[data-unenroll]") && document.querySelector("#student-groups-panel")?.textContent.includes("Sin cursos"),
  );
  const enrolled = await page.evaluate(
    async ({ course, id }) => {
      const academic = await (await fetch("/api/academic/context")).json();
      return academic.courses.find((c) => c.id === course).members.some((m) => m.id === id);
    },
    { course: COURSE, id: user.id },
  );
  assert(!enrolled, "el alumno no debía seguir inscripto en el curso");
});
