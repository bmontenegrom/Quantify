import { state } from "./state.js";
import { adminStatus, userStatus } from "./dom.js";
import { fetchJson } from "./api.js";
import { canReview } from "./lib.js";
import { showError } from "./toast.js";
import { loadGrades, renderGradeCourseOptions } from "./gradebook.js";
import { renderStudentsPage } from "./students.js";
import { renderGroupsPage } from "./groups.js";
import { renderCoursesPage, renderCourseDirectory } from "./courses.js";
import { renderUsers } from "./users.js";

let requested = 0;
let applied = 0;

export async function loadAcademic() {
  const request = ++requested;
  const saves = state.academicSaves;
  const academic = await fetchJson("/api/academic/context").catch((error) => {
    if (request > applied) throw error;
  });
  if (request < applied) return;
  if (saves !== state.academicSaves) return loadAcademic();
  applied = request;
  state.academic = academic;
  document.documentElement.toggleAttribute("data-can-manage", Boolean(state.academic.can_manage));
  state.practices = state.academic.practices;

  const { renderStudentSelectors } = await import("./forms.js");
  const { renderPracticeNav } = await import("./navigation.js");
  const { renderInstrumentCourseOptions } = await import("./instruments.js");

  renderStudentSelectors();
  renderPracticeNav();
  if (canReview(state.user)) {
    renderAdmin();
    renderStudentsPage();
    renderGroupsPage();
    renderCoursesPage();
  }
  if (canReview(state.user)) renderGradeCourseOptions();
  if (canReview(state.user)) renderInstrumentCourseOptions();
}

let pendingLoad = null;

export async function academicReady() {
  if (state.academic) return true;
  pendingLoad ??= loadAcademic()
    .then(() => true, (error) => {
      showError(error);
      return false;
    })
    .finally(() => {
      pendingLoad = null;
    });
  return pendingLoad;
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
