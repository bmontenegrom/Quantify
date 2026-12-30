import { showError } from "./toast.js";
import { state, startSession } from "./state.js";
import { loginScreen, appShell } from "./dom.js";
import { fetchJson, setCsrfToken } from "./api.js";
import { hasBothSides } from "./lib.js";
import { renderSessionUser, renderAccount, setupAuth, showFirstLogin } from "./auth.js";
import { drawSide, selectView } from "./navigation.js";
import { academicReady, loadTakenCourses } from "./academic.js";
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
  startSession(state.user);
  loginScreen.classList.add("hidden");
  appShell.classList.remove("hidden");
  renderSessionUser();
  renderAccount();

  document.documentElement.toggleAttribute("data-is-admin", state.user?.role === "admin");
  drawSide();

  const both = hasBothSides(state.user);
  selectView("submissions");
  if (both) {
    loadTakenCourses().catch(showError);
    loadInvitations();
  }
  if (!(await academicReady())) return;
  await loadSubmissions();
  if (!both) await loadInvitations();
}

window.addEventListener("unhandledrejection", (event) => showError(event.reason));
setupAuth(startApp);
init().catch(showError);
