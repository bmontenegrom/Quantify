import { state } from "./state.js";
import { adminStatus, userStatus } from "./dom.js";
import { fetchJson } from "./api.js";
import { listUrl, teacherView } from "./lib.js";
import { showError } from "./toast.js";
import { loadGrades, renderGradeCourseOptions } from "./gradebook.js";
import { renderStudentsPage } from "./students.js";
import { renderGroupsPage } from "./groups.js";
import { renderCoursesPage, renderCourseDirectory } from "./courses.js";
import { renderUsers } from "./users.js";

const rounds = { teach: { requested: 0, applied: 0 }, take: { requested: 0, applied: 0 } };

export async function loadAcademic() {
  const { side } = state;
  const round = rounds[side];
  const request = ++round.requested;
  const saves = state.academicSaves;
  const [academic, { renderStudentSelectors }, { renderPracticeNav }, { renderInstrumentCourseOptions }, { refreshDefaultGroupSelect }] = await Promise.all([
    fetchJson(listUrl("/api/academic/context", state)).catch((error) => {
      if (side === state.side && request > round.applied) throw error;
    }),
    import("./forms.js"),
    import("./navigation.js"),
    import("./instruments.js"),
    import("./auth.js"),
  ]);
  if (side !== state.side || request < round.applied) return;
  if (saves !== state.academicSaves) return loadAcademic();
  round.applied = request;
  state.academic = academic;
  document.documentElement.toggleAttribute("data-can-manage", Boolean(state.academic.can_manage));
  renderStudentSelectors();
  renderPracticeNav();
  if (!teacherView(state)) {
    refreshDefaultGroupSelect();
    return;
  }
  state.practices = academic.practices;
  renderAdmin();
  renderStudentsPage();
  renderGroupsPage();
  renderCoursesPage();
  renderGradeCourseOptions();
  renderInstrumentCourseOptions();
}

export async function loadTakenCourses() {
  const academic = await fetchJson(listUrl("/api/academic/context", { user: state.user, side: "take" }));
  if (state.side === "take" || state.parked.academic) return;
  state.parked.academic = academic;
  const { renderPracticeNav } = await import("./navigation.js");
  renderPracticeNav();
}

const pendingLoads = {};

export async function academicReady() {
  if (state.academic) return true;
  const { side } = state;
  pendingLoads[side] ??= loadAcademic()
    .then(() => true, (error) => {
      showError(error);
      return false;
    })
    .finally(() => {
      delete pendingLoads[side];
    });
  const loaded = await pendingLoads[side];
  return loaded && side === state.side && Boolean(state.academic);
}

export async function refreshAcademic(message) {
  await loadAcademic();
  adminStatus.textContent = message;
  userStatus.textContent = message;
  window.setTimeout(() => {
    adminStatus.textContent = "";
    userStatus.textContent = "";
  }, 2500);
}

export async function refreshEnrollment(message) {
  const [grades] = await Promise.allSettled([loadGrades()]);
  await refreshAcademic(message);
  if (grades.status === "rejected") throw grades.reason;
}

export async function withAdminError(action) {
  try {
    adminStatus.textContent = "";
    userStatus.textContent = "";
    await action();
  } catch (error) {
    adminStatus.textContent = error.message;
    userStatus.textContent = error.message;
  }
}

export function renderAdmin() {
  renderCourseDirectory(state.academic.courses);
  renderUsers();
}
