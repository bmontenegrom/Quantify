import { state } from "./state.js";
import { userList, userStatus, userForm, adminStatus } from "./dom.js";
import { postJson } from "./api.js";
import { toastIfAway } from "./toast.js";
import { escapeHtml, format, studentCourses, studentGroups, studentTotals, mountTable, resetTableSearch, tableQuery } from "./lib.js";
import { refreshAcademic, withAdminError } from "./academic.js";
import { renderStudentDirectory } from "./students.js";

export function renderUsers() {
  if (state.side === "take") return;
  const roleSelect = userForm.querySelector('select[name="role"]');
  const roles = state.user?.role === "admin" ? ["estudiante", "docente", "admin"] : ["estudiante"];
  const chosen = roles.includes(roleSelect.value) ? roleSelect.value : "estudiante";
  roleSelect.innerHTML = roles.map((role) => `<option value="${role}">${role}</option>`).join("");
  roleSelect.value = chosen;
  const users = state.academic.users.map((user) => ({
    user,
    courses: studentCourses(state.academic, user.id),
    groups: studentGroups(state.academic, user.id),
    totals: studentTotals(state.gradebooks, user.id),
  }));
  const row = ({ user, courses, groups, totals }) => {
    const baseRow = `
      <tr>
        <td class="directory-primary">
          <strong>${escapeHtml(user.display_name)}</strong>
          <div class="submission-meta">${escapeHtml(user.email)}</div>
        </td>
        <td><span class="status-chip">${escapeHtml(user.role)}</span></td>
        <td>
          <strong>${courses.length}</strong>
          <div class="submission-meta">${courses.map((course) => escapeHtml(course.name)).join(", ") || "-"}</div>
        </td>
        <td>
          <strong>${groups.length}</strong>
          <div class="submission-meta">${groups.map((group) => escapeHtml(group.name)).join(", ") || "-"}</div>
        </td>
        <td>
          <strong>${totals ? `${format(totals.points)} / ${format(totals.possible)}` : "-"}</strong>
          <div class="submission-meta">Puntos acumulados</div>
        </td>
        <td class="directory-actions">
          <button type="button" class="admin-only" data-user-action="reset" data-user-id="${escapeHtml(user.id)}">Reset password</button>
        </td>
      </tr>`;
    const detailRow =
      state.editingUserId === user.id
        ? `
            <tr class="directory-detail-row">
              <td class="directory-detail-cell" colspan="6">
                ${renderUserDetail(user)}
              </td>
            </tr>
          `
        : "";
    return baseRow + detailRow;
  };

  mountTable(userList, state.tables, "users", users, {
    columns: [
      { label: "Usuario", sort: (u) => u.user.display_name },
      { label: "Rol", sort: (u) => u.user.role },
      { label: "Cursos", sort: (u) => u.courses.length },
      { label: "Grupos", sort: (u) => u.groups.length },
      { label: "Puntos", sort: (u) => u.totals?.points },
      { label: "Acciones" },
    ],
    fields: (u) => [u.user.display_name, u.user.email, u.user.role, u.courses.length, ...u.courses.map((c) => c.name), u.groups.length, ...u.groups.map((g) => g.name), u.totals ? `${format(u.totals.points)} / ${format(u.totals.possible)}` : ""],
    row,
    id: (u) => u.user.id,
    noun: ["usuario", "usuarios"],
    empty: "No hay usuarios cargados.",
    wire: (box) => {
      box.querySelectorAll("[data-user-action]").forEach((button) => {
        button.addEventListener("click", () => toggleUserAction(button.dataset.userId));
      });
      box.querySelectorAll("[data-user-form='reset']").forEach((form) => {
        form.addEventListener("submit", saveUserReset);
      });
      box.querySelectorAll("[data-user-cancel]").forEach((button) => {
        button.addEventListener("click", clearUserAction);
      });
    },
  });
}

export function renderUserDetail(user) {
  return `
    <form class="detail-form compact" data-user-form="reset">
      <input name="id" type="hidden" value="${escapeHtml(user.id)}" />
      <label>
        Nueva contrasena
        <input name="password" type="password" required minlength="8" placeholder="Minimo 8 caracteres" />
      </label>
      <div class="detail-actions">
        <button type="submit">Guardar</button>
        <button type="button" data-user-cancel>Cancelar</button>
        <span class="submission-meta">${escapeHtml(state.userActionStatus)}</span>
      </div>
    </form>
  `;
}

export function toggleUserAction(userId) {
  state.userActionStatus = "";
  state.editingUserId = state.editingUserId === userId ? null : userId;
  renderUsers();
}

export function clearUserAction() {
  state.editingUserId = null;
  state.userActionStatus = "";
  renderUsers();
}

export async function saveUserReset(event) {
  event.preventDefault();
  const payload = Object.fromEntries(new FormData(event.currentTarget).entries());
  try {
    state.userActionStatus = "";
    await postJson(`/api/users/${payload.id}/password`, { password: payload.password });
  } catch (error) {
    state.userActionStatus = error.message;
    renderUsers();
    toastIfAway("users", error.message);
    return;
  }
  if (state.editingUserId === payload.id) state.editingUserId = null;
  try {
    await refreshAcademic("Contraseña reseteada");
  } catch (error) {
    reloadFailed("Contraseña reseteada", error);
    renderUsers();
  }
}

function reloadFailed(done, error) {
  const message = `${done}, pero no se pudo actualizar la lista: ${error.message}`;
  userStatus.textContent = message;
  adminStatus.textContent = message;
  toastIfAway("users", message);
}

userForm.addEventListener("submit", async (event) => {
  event.preventDefault();
  await withAdminError(async () => {
    const query = tableQuery(state.tables, "users");
    const studentQuery = tableQuery(state.tables, "students");
    const created = await postJson("/api/users", Object.fromEntries(new FormData(userForm).entries()));
    userForm.reset();
    try {
      await refreshAcademic("Usuario creado");
    } catch (error) {
      reloadFailed("Usuario creado", error);
      return;
    }
    resetTableSearch(state.tables, "users", created.id, query);
    renderUsers();
    if (created.role === "estudiante") {
      resetTableSearch(state.tables, "students", created.id, studentQuery);
      renderStudentDirectory();
    }
  });
});
