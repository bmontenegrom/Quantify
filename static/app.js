import { showError } from "./toast.js";
import { state } from "./state.js";
import { loginScreen, appShell } from "./dom.js";
import { fetchJson, setCsrfToken } from "./api.js";
import { canReview } from "./lib.js";
import { renderSessionUser, renderAccount, renderDefaultGroupSelect, setupAuth, showFirstLogin } from "./auth.js";
import { selectView } from "./navigation.js";
import { academicReady } from "./academic.js";
import { loadSubmissions } from "./submissions.js";
import { loadInvitations } from "./invitations.js";

import "./gradebook.js";
import "./attendance.js";
import "./users.js";
import "./students.js";
import "./groups.js";
import "./courses.js";
import "./analysis.js";
import "./forms.js";
import "./instruments.js";
import "./practices-admin.js";
import "./theme.js";

async function init() {
  try {
    const body = await fetchJson("/api/auth/me");
    state.user = body.user;
    setCsrfToken(body.csrf_token);
  } catch {
    loginScreen.classList.remove("hidden");
    appShell.classList.add("hidden");
    return;
  }
  await startApp();
}

async function startApp() {
  if (state.user?.must_change_password) {
    showFirstLogin(startApp);
    return;
  }
  loginScreen.classList.add("hidden");
  appShell.classList.remove("hidden");
  renderSessionUser();
  renderAccount();

  document.documentElement.toggleAttribute("data-is-admin", state.user?.role === "admin");
  document.querySelectorAll(".teacher-only").forEach((el) => {
    el.classList.toggle("hidden", !canReview(state.user));
  });
  document.querySelectorAll(".student-only").forEach((el) => {
    el.classList.toggle("hidden", canReview(state.user));
  });

  selectView("submissions");
  if (!(await academicReady())) return;
  if (!canReview(state.user)) renderDefaultGroupSelect();
  await loadSubmissions();
  await loadInvitations();
}

window.addEventListener("unhandledrejection", (event) => showError(event.reason));
setupAuth(startApp);
init().catch(showError);
