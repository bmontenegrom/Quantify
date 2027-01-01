import { sideData, state } from "./state.js";
import { canLeaveBoard } from "./group-board.js";
import {
  loginScreen, appShell, loginForm, loginStatus,
  sessionUser, accountProfileForm, accountDisplayName,
  accountEmail, accountRole, accountStatus,
  passwordForm, passwordStatus, logoutButton, subgroupSelect,
} from "./dom.js";
import { send, readJson, postJson, setCsrfToken, errorText } from "./api.js";
import { escapeHtml, subgroupLabel } from "./lib.js";
import { showToast, showError } from "./toast.js";

const ownAcademic = () => sideData(state.user.takes ? "take" : "teach").academic;
const accountDefaultGroup = () => document.querySelector("#account-default-group");
const accountDefaultSubgroup = () => document.querySelector("#account-default-subgroup");
const accountSubgroupName = () => document.querySelector("#account-subgroup-name");

export function renderSessionUser() {
  sessionUser.textContent = `${state.user.display_name} (${state.user.role})`;
  document.documentElement.toggleAttribute("data-is-admin", state.user.role === "admin");
}

export function renderAccount() {
  if (!state.user) return;
  accountDisplayName.value = state.user.display_name;
  accountEmail.value = state.user.email ?? "";
  accountRole.value = state.user.role;
  const nameEl = accountSubgroupName();
  if (nameEl && nameEl.dataset.userId !== state.user.id) {
    nameEl.value = "";
    nameEl.dataset.original = "";
    nameEl.dataset.userId = state.user.id;
  }

  if (state.user.takes) {
    renderDefaultGroupSelect();
  }
}

export function refreshDefaultGroupSelect() {
  const nameEl = accountSubgroupName();
  if (!state.user.takes || accountDefaultGroup()?.dataset.touched) return;
  if (nameEl && nameEl.value !== (nameEl.dataset.original ?? "")) return;
  renderDefaultGroupSelect();
}

export function renderDefaultGroupSelect() {
  const groupEl = accountDefaultGroup();
  const subgroupEl = accountDefaultSubgroup();
  if (!groupEl || !subgroupEl) return;

  const groups = (state.academic?.courses ?? []).flatMap((c) =>
    c.groups
      .filter((g) => g.members?.some((m) => m.id === state.user.id))
      .map((g) => ({
        id: g.id,
        label: `${g.name} (${c.name})`,
        subgroupCount: g.subgroup_count ?? 0,
        names: g.subgroup_names ?? {},
      })),
  );

  const currentGroupId = state.user.default_group_id ?? "";
  groupEl.innerHTML =
    `<option value="">— sin grupo —</option>` +
    groups
      .map(
        (g) =>
          `<option value="${escapeHtml(g.id)}" ${g.id === currentGroupId ? "selected" : ""}>${escapeHtml(g.label)}</option>`,
      )
      .join("");

  renderDefaultSubgroupSelect(groups);

  groupEl.dataset.touched = "";
  groupEl.onchange = () => {
    groupEl.dataset.touched = "1";
    renderDefaultSubgroupSelect(groups);
  };
  subgroupEl.onchange = () => {
    groupEl.dataset.touched = "1";
    renderSubgroupNameInput(groups);
  };
}

async function refreshAfterSubgroupName() {
  const { updateSubgroupSelector } = await import("./forms.js");
  const chosen = subgroupSelect?.value;
  updateSubgroupSelector();
  if (chosen && subgroupSelect.querySelector(`option[value="${chosen}"]`)) subgroupSelect.value = chosen;
  const { refreshSubmissionLabels } = await import("./submissions.js");
  await refreshSubmissionLabels();
}

function rememberSubgroupName(groupId, number, name) {
  for (const course of ownAcademic()?.courses ?? []) {
    const group = course.groups.find((g) => g.id === groupId);
    if (!group) continue;
    group.subgroup_names ??= {};
    if (name) group.subgroup_names[number] = name;
    else delete group.subgroup_names[number];
  }
}

function renderSubgroupNameInput(groups) {
  const nameEl = accountSubgroupName();
  if (!nameEl) return;
  const group = groups.find((g) => g.id === accountDefaultGroup()?.value);
  const number = Number(accountDefaultSubgroup()?.value);
  nameEl.value = (group && number && group.names[number]) || "";
  nameEl.dataset.original = nameEl.value;
  const own = Boolean(group && number && state.user.subgroups?.[group.id] === number);
  nameEl.disabled = !own;
  nameEl.title = own ? "" : "Guardá primero este grupo y subgrupo como tuyos para ponerle nombre.";
}

function renderDefaultSubgroupSelect(groups) {
  const groupEl = accountDefaultGroup();
  const subgroupEl = accountDefaultSubgroup();
  if (!groupEl || !subgroupEl) return;

  const selectedGroup = groups.find((g) => g.id === groupEl.value);
  const subgroupCount = selectedGroup?.subgroupCount ?? 0;
  const currentSubgroup = state.user.subgroups?.[groupEl.value] ?? null;
  subgroupEl.innerHTML =
    `<option value="">— sin subgrupo —</option>` +
    (subgroupCount
      ? Array.from({ length: subgroupCount }, (_, i) => {
          const n = i + 1;
          return `<option value="${n}" ${n === currentSubgroup ? "selected" : ""}>${subgroupLabel(n, selectedGroup.names[n])}</option>`;
        }).join("")
      : "");
  const locked = currentSubgroup != null;
  subgroupEl.disabled = !subgroupCount || locked;
  subgroupEl.title = locked ? "Ya elegiste tu subgrupo en este grupo. Para cambiarlo, pedile al docente." : "";
  renderSubgroupNameInput(groups);
}

export function showFirstLogin(onDone) {
  const form = document.querySelector("#first-login-form");
  const status = document.querySelector("#first-login-status");
  loginScreen.classList.remove("hidden");
  appShell.classList.add("hidden");
  loginForm.classList.add("hidden");
  form.classList.remove("hidden");
  form.querySelector("#first-login-logout").onclick = async () => {
    try {
      await send("/api/auth/logout", { method: "POST" });
      location.reload();
    } catch (error) {
      status.textContent = error.message;
    }
  };
  form.onsubmit = async (event) => {
    event.preventDefault();
    const data = Object.fromEntries(new FormData(form).entries());
    if (data.new_password !== data.repeat) {
      status.textContent = "Las claves no coinciden.";
      return;
    }
    try {
      status.textContent = "Guardando...";
      state.user = await postJson("/api/auth/first-login", { email: data.email, new_password: data.new_password });
      form.reset();
      status.textContent = "";
      form.classList.add("hidden");
      loginForm.classList.remove("hidden");
      await onDone();
    } catch (error) {
      status.textContent = error.message;
    }
  };
}

export function setupAuth(onLogin) {
  loginForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    loginStatus.textContent = "Entrando...";
    try {
      const payload = Object.fromEntries(new FormData(loginForm).entries());
      const response = await send("/api/auth/login", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(payload),
      });
      if (!response.ok) throw new Error(await errorText(response));
      const body = await readJson(response);
      state.user = body.user;
      setCsrfToken(body.csrf_token);
      loginForm.reset();
      loginStatus.textContent = "";
      await onLogin();
    } catch (error) {
      loginStatus.textContent = error.message;
      showError(error);
    }
  });

  logoutButton.addEventListener("click", async () => {
    if (!canLeaveBoard(null)) return;
    try {
      await send("/api/auth/logout", { method: "POST" });
      location.reload();
    } catch (error) {
      showError(error);
    }
  });

  passwordForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    try {
      await postJson("/api/auth/password", Object.fromEntries(new FormData(passwordForm).entries()));
      passwordForm.reset();
      passwordStatus.textContent = "Contrasena actualizada. Volve a iniciar sesion.";
      showToast("Contrasena actualizada", "success");
    } catch (error) {
      passwordStatus.textContent = error.message;
      showError(error);
    }
  });

  accountProfileForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    try {
      accountStatus.textContent = "";
      const raw = Object.fromEntries(new FormData(accountProfileForm).entries());
      const payload = {
        display_name: raw.display_name,
        email: raw.email,
        role: state.user.role,
      };
      if (state.user.takes && accountDefaultGroup()?.dataset.touched) {
        payload.default_group_id = raw.default_group_id ?? "";
        payload.default_subgroup_number = Number(raw.default_subgroup_number) || null;
      }
      const nameEl = accountSubgroupName();
      const pendingName =
        state.user.takes && nameEl && !nameEl.disabled && nameEl.value.trim() !== nameEl.dataset.original
          ? { groupId: accountDefaultGroup().value, number: accountDefaultSubgroup().value, name: nameEl.value }
          : null;
      const { replaceUser } = await import("./navigation.js");
      await replaceUser(await postJson("/api/auth/profile", payload));
      state.academicSaves += 1;
      for (const group of (ownAcademic()?.courses ?? []).flatMap((course) => course.groups)) {
        const number = state.user.subgroups?.[group.id];
        group.member_subgroups ??= {};
        if (number == null) delete group.member_subgroups[state.user.id];
        else group.member_subgroups[state.user.id] = number;
      }
      import("./forms.js")
        .then(({ refreshOwnSubgroups, updateSubgroupSelector }) =>
          state.user.takes ? refreshOwnSubgroups() : updateSubgroupSelector(),
        )
        .catch(showError);
      renderAccount();
      if (pendingName) {
        try {
          await postJson(
            `/api/academic/groups/${encodeURIComponent(pendingName.groupId)}/subgroups/${pendingName.number}/name`,
            { name: pendingName.name },
          );
        } catch (error) {
          accountStatus.textContent = `Se guardó el perfil, pero no el nombre del subgrupo: ${error.message}`;
          const el = accountSubgroupName();
          if (el) el.value = pendingName.name;
          showError(error);
          return;
        }
        state.academicSaves += 1;
        rememberSubgroupName(pendingName.groupId, pendingName.number, pendingName.name.trim());
        renderAccount();
        refreshAfterSubgroupName().catch(() =>
          showToast("Se guardó el nombre, pero no se pudo actualizar la lista de entregas. Recargá la página.", "error"),
        );
      }
      accountStatus.textContent = "Cambios guardados";
      showToast("Cambios guardados", "success");
    } catch (error) {
      accountStatus.textContent = error.message;
      showError(error);
    }
  });
}
