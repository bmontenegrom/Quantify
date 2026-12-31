import { showError, viewActive } from "./toast.js";
import { sideState, state, swapSide } from "./state.js";
import { sidebar, navToggle, practiceNavChildren, courseSelect, practiceSelect, studentGrades } from "./dom.js";
import { escapeHtml, hasBothSides, teacherView } from "./lib.js";
import { renderAccount, renderSessionUser } from "./auth.js";
import { loadGrades, redrawGradebookAdmin, renderStudentGrades } from "./gradebook.js";
import { renderStudentsPage, refreshStudentGrades } from "./students.js";
import { renderGroupsPage } from "./groups.js";
import { renderCoursesPage } from "./courses.js";
import { closeStudentWorkspace } from "./students.js";
import { closeGroupWorkspace } from "./groups.js";
import { canLeaveBoard } from "./group-board.js";
import { closeCourseWorkspace } from "./courses.js";
import { academicReady, loadAcademic } from "./academic.js";

const ACADEMIC_VIEWS = new Set(["gradebook", "attendance", "students", "groups", "courses"]);

export function drawSide() {
  const { teaches, takes } = state.user;
  const both = hasBothSides(state.user);
  const show = (selector, visible) =>
    document.querySelectorAll(selector).forEach((el) => el.classList.toggle("hidden", !visible));
  show(".nav .teacher-only", teaches);
  show(".nav .student-only", takes);
  show(".nav-side-title", both);
  document.querySelectorAll(".nav-side").forEach((el) => {
    if (both) {
      el.setAttribute("role", "group");
      el.setAttribute("aria-labelledby", el.querySelector(".nav-side-title").id);
    } else {
      el.removeAttribute("role");
      el.removeAttribute("aria-labelledby");
    }
  });
  show("main .teacher-only", state.side === "teach");
  show("main .student-only", takes);
}

async function redrawTeacherView() {
  if (!teacherView(state) || !state.academic) return;
  if (viewActive("submissions")) (await import("./submissions.js")).renderSubmissionsPage();
  if (viewActive("practices")) (await import("./practices-admin.js")).redrawPracticesPage();
  if (viewActive("instruments")) await (await import("./instruments.js")).refreshInstruments();
  if (viewActive("gradebook") && state.gradebooks.length) redrawGradebookAdmin();
  if (viewActive("attendance") && state.gradebooks.length) (await import("./attendance.js")).renderAttendance();
}

export async function selectSide(side) {
  if (!canLeaveBoard(null)) return false;
  if (side !== state.side) await changeSide(side);
  return true;
}

async function changeSide(side) {
  const [{ exitEditMode, leaveForm, renderStudentSelectors }, { drawSideSubmissions }] = await Promise.all([
    import("./forms.js"),
    import("./submissions.js"),
  ]);
  exitEditMode();
  leaveForm();
  if (!swapSide(side)) return;
  drawSide();
  renderStudentSelectors();
  renderAccount();
  drawSideSubmissions();
  studentGrades.innerHTML = "";
  if (side === "take" && state.gradebooks.length) renderStudentGrades();
  (state.academic ? loadAcademic(side, { typed: true }) : academicReady()).then(redrawTeacherView).catch(showError);
  if (side === "teach" && state.user.takes && !state.parked.academic) loadAcademic("take").catch(showError);
}

const SIDE_FLAG = { teach: "teaches", take: "takes" };

export async function replaceUser(user) {
  const { teaches, takes } = state.user;
  state.user = user;
  renderSessionUser();
  if (user.teaches === teaches && user.takes === takes) return;
  const onAccount = viewActive("account");
  const wanted = onAccount && user.takes ? "take" : state.side;
  const side = user[SIDE_FLAG[wanted]] ? wanted : wanted === "teach" ? "take" : "teach";
  const moved = side !== state.side;
  if (moved) await changeSide(side);
  else drawSide();
  const other = side === "teach" ? "take" : "teach";
  if (!user[SIDE_FLAG[other]]) state.parked = sideState();
  else if (!state.parked.academic) loadAcademic(other).catch(showError);
  renderPracticeNav();
  import("./invitations.js").then(({ loadInvitations }) => loadInvitations()).catch(showError);
  if (!moved) return;
  if (!onAccount) (await import("./submissions.js")).closeSubmissionWorkspace();
  selectView(onAccount ? "account" : "submissions");
}

export function selectView(view) {
  if (view !== "groups" && !canLeaveBoard(null)) return;
  document.querySelectorAll(".tab").forEach((item) =>
    item.classList.toggle("active", item.dataset.view === view && (item.dataset.side ?? state.side) === state.side),
  );
  document.querySelectorAll(".view").forEach((item) => item.classList.remove("active"));
  const section = document.querySelector(`#${view}-view`);
  section.classList.add("active");
  if (ACADEMIC_VIEWS.has(view) && !state.academic) {
    academicReady().then((ready) => ready && section.classList.contains("active") && drawView(view)).catch(showError);
    return;
  }
  drawView(view);
}

function drawView(view) {
  if (view === "submissions") import("./submissions.js").then(({ loadSubmissions }) => loadSubmissions()).catch(showError);
  if (view === "gradebook") loadGrades().then(() => redrawGradebookAdmin()).catch(showError);
  if (view === "attendance") Promise.all([loadGrades(), import("./attendance.js")]).then(([, { renderAttendance }]) => renderAttendance()).catch(showError);
  if (view === "grades") loadGrades().then(() => renderStudentGrades()).catch(showError);
  if (view === "students") {
    loadGrades().then(() => refreshStudentGrades()).catch(showError);
    renderStudentsPage();
  }
  if (view === "groups") renderGroupsPage();
  if (view === "courses") renderCoursesPage();
  if (view === "instruments") import("./instruments.js").then(({ redrawInstruments, refreshInstruments }) => { redrawInstruments(); return refreshInstruments(); }).catch(showError);
  if (view === "practices") import("./practices-admin.js").then(({ renderPracticesPage }) => renderPracticesPage()).catch(showError);
  if (view === "practica") highlightPracticeNav();
  if (view === "account") renderAccount();
}

export function closeSidebarOnMobile() {
  sidebar?.classList.remove("sidebar-open");
  navToggle?.setAttribute("aria-expanded", "false");
}

let drawnPractices = "";

function practiceNavHtml() {
  const taken = state.side === "take" ? state.academic : state.parked.academic;
  if (!state.user?.takes || !taken) return "";
  const seen = new Map();
  for (const course of taken.courses) {
    for (const practice of course.practices ?? []) {
      if (!seen.has(practice.id)) seen.set(practice.id, practice);
    }
  }
  const items = [...seen.values()];

  return items.length
    ? items
        .map(
          (p) =>
            `<button class="tab nav-child" data-side="take" data-view="practica" data-practice-id="${escapeHtml(p.id)}">${escapeHtml(p.name)}</button>`
        )
        .join("")
    : `<p class="nav-empty submission-meta">Sin practicas habilitadas</p>`;
}

export function renderPracticeNav() {
  if (!practiceNavChildren) return;
  const html = practiceNavHtml();
  if (html === drawnPractices) return;
  drawnPractices = html;
  const focused = practiceNavChildren.contains(document.activeElement) ? document.activeElement.dataset.practiceId : null;
  practiceNavChildren.innerHTML = html;
  if (focused) practiceNavChildren.querySelector(`[data-practice-id="${CSS.escape(focused)}"]`)?.focus();

  if (viewActive("practica")) highlightPracticeNav();

  practiceNavChildren.querySelectorAll(".nav-child").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (!canLeaveBoard(null)) return;
      if (state.side !== "take" && !(await selectSide("take"))) return;
      closeSidebarOnMobile();
      import("./forms.js")
        .then(({ exitEditMode }) => {
          exitEditMode();
          return selectPracticeFromNav(btn.dataset.practiceId);
        })
        .catch(showError);
    });
  });
}

export async function selectPracticeFromNav(practiceId, courseId = null) {
  if (!canLeaveBoard(null)) return;
  const withPractice = (state.academic?.courses ?? []).filter((c) =>
    (c.practices ?? []).some((p) => p.id === practiceId)
  );
  const course =
    withPractice.find((c) => c.id === courseId) ??
    withPractice.find((c) => c.id === courseSelect.value) ??
    withPractice[0];
  if (course && (course.id !== courseSelect.value || ![...practiceSelect.options].some((o) => o.value === practiceId))) {
    const { selectCourse } = await import("./forms.js");
    selectCourse(course.id);
  }
  practiceSelect.value = practiceId;
  practiceSelect.dispatchEvent(new Event("change", { bubbles: true }));
  selectView("practica");
}

export function highlightPracticeNav() {
  if (!practiceNavChildren) return;
  const current = practiceSelect.value;
  practiceNavChildren.querySelectorAll(".nav-child").forEach((btn) => {
    btn.classList.toggle("active", state.side === "take" && btn.dataset.practiceId === current);
  });
}

document.querySelectorAll(".tab").forEach((tab) => {
  tab.addEventListener("click", async () => {
    if (!canLeaveBoard(null)) return;
    const side = tab.dataset.side ?? (state.user?.takes ? "take" : state.side);
    if (side !== state.side && !(await selectSide(side))) return;
    closeSidebarOnMobile();
    import("./forms.js").then(({ exitEditMode }) => exitEditMode()).catch(showError);
    if (tab.dataset.view === "students" && state.activeStudentId) {
      closeStudentWorkspace();
      selectView("students");
      return;
    }
    if (tab.dataset.view === "groups" && state.activeGroupId) {
      closeGroupWorkspace();
      selectView("groups");
      return;
    }
    if (tab.dataset.view === "courses" && state.activeCourseId) {
      closeCourseWorkspace();
      selectView("courses");
      return;
    }
    if (tab.dataset.view === "instruments" && state.activeInstrumentId) {
      import("./instruments.js").then(({ closeInstrumentWorkspace }) => closeInstrumentWorkspace()).catch(showError);
      selectView("instruments");
      return;
    }
    if (tab.dataset.view === "practices" && state.activePracticeId) {
      const onPractices = document.querySelector("#practices-view").classList.contains("active");
      import("./practices-admin.js").then(({ resetPracticeWorkspace, confirmDiscardForms }) => {
        if (onPractices && confirmDiscardForms()) resetPracticeWorkspace();
        selectView("practices");
      }).catch(showError);
      return;
    }
    if (tab.dataset.view === "submissions" && state.activeSubmissionId) {
      import("./submissions.js").then(({ closeSubmissionWorkspace }) => closeSubmissionWorkspace()).catch(showError);
      selectView("submissions");
      return;
    }
    selectView(tab.dataset.view);
  });
});

navToggle?.addEventListener("click", () => {
  const open = sidebar?.classList.toggle("sidebar-open");
  navToggle.setAttribute("aria-expanded", String(!!open));
});
