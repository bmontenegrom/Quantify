import { state } from "./state.js";
import { adminStatus, userStatus } from "./dom.js";
import { fetchJson, fetchList } from "./api.js";
import { keepTyped, teacherView } from "./lib.js";
import { showError, toastIfAway, viewActive } from "./toast.js";
import { loadGrades, renderGradeCourseOptions } from "./gradebook.js";
import { renderStudentsPage } from "./students.js";
import { renderGroupsPage } from "./groups.js";
import { renderCoursesPage, renderCourseDirectory } from "./courses.js";
import { renderUsers } from "./users.js";

const rounds = { teach: { requested: 0, applied: 0 }, take: { requested: 0, applied: 0 } };

export async function loadAcademic(side = state.side, { typed = false } = {}) {
  const parked = side !== state.side;
  const round = rounds[side];
  const request = ++round.requested;
  const saves = state.academicSaves;
  const [academic, { renderStudentSelectors }, { renderPracticeNav }, { renderInstrumentCourseOptions }, { refreshDefaultGroupSelect }, { redrawPracticeCatalog }] = await Promise.all([
    fetchList("/api/academic/context", side).catch((error) => {
      if ((parked || side === state.side) && request > round.applied) throw error;
    }),
    import("./forms.js"),
    import("./navigation.js"),
    import("./instruments.js"),
    import("./auth.js"),
    import("./practices-admin.js"),
  ]);
  if (!academic || request < round.applied) return;
  if (saves !== state.academicSaves) return loadAcademic(side, { typed });
  round.applied = request;
  document.documentElement.toggleAttribute("data-can-manage", Boolean(academic.can_manage));
  if (side === "teach") state.practices = academic.practices;
  if (side !== state.side) {
    state.parked.academic = academic;
    if (side === "take") renderPracticeNav();
    return;
  }
  state.academic = academic;
  renderStudentSelectors();
  renderPracticeNav();
  if (!teacherView(state)) {
    refreshDefaultGroupSelect();
    return;
  }
  const draw = () => {
    renderAdmin();
    renderStudentsPage();
    renderGroupsPage();
    renderCoursesPage();
    renderGradeCourseOptions();
    renderInstrumentCourseOptions();
  };
  if (typed) keepTyped(document.querySelector("main"), draw);
  else draw();
  if (viewActive("practices")) redrawPracticeCatalog();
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
  await loadAcademic("teach", { typed: true });
  adminStatus.textContent = message;
  userStatus.textContent = message;
  window.setTimeout(() => {
    adminStatus.textContent = "";
    userStatus.textContent = "";
  }, 2500);
}

export async function refreshEnrollment(message) {
  const [grades] = await Promise.allSettled([loadGrades("teach")]);
  await refreshAcademic(message);
  if (grades.status === "rejected") throw grades.reason;
}

export async function refreshSession() {
  const { takes } = state.user;
  const [{ user }, { replaceUser }] = await Promise.all([fetchJson("/api/auth/me"), import("./navigation.js")]);
  await replaceUser(user);
  if (takes && user.takes) await loadAcademic("take");
}

export async function withAdminError(action) {
  try {
    adminStatus.textContent = "";
    userStatus.textContent = "";
    await action();
  } catch (error) {
    adminStatus.textContent = error.message;
    userStatus.textContent = error.message;
    toastIfAway("users", error.message);
  }
}

export function renderAdmin() {
  renderCourseDirectory(state.academic.courses);
  renderUsers();
}
