import { state } from "./state.js";
import { postJson } from "./api.js";
import { toastIfAway } from "./toast.js";
import { escapeHtml, formatDate, studentAccounts, subgroupLabel } from "./lib.js";
import { reopenAfterSaving, trackWorkspaceTask } from "./submissions.js";

export function membersEditorMarkup(submission) {
  const members = submission.members ?? [];
  if (!members.length) return "";
  const course = state.academic?.courses.find((c) => c.id === submission.course_id);
  const group = course?.groups.find((g) => g.id === submission.group_id);
  const students = group?.members ?? course?.members ?? studentAccounts(state.academic);
  const archived = submission.course_active === false;
  const memberIds = new Set(members.map((m) => m.user_id));
  const available = students.filter((s) => !memberIds.has(s.id));
  const rows = members
    .map(
      (m) => `
      <tr>
        <td class="directory-primary">${escapeHtml(m.display_name)}</td>
        <td>${m.role === "owner" ? "★ owner" : "miembro"}</td>
        <td><span class="status ${escapeHtml(m.status)}">${escapeHtml(m.status)}</span></td>
        <td class="submission-meta">${m.accepted_at ? escapeHtml(formatDate(m.accepted_at)) : "—"}</td>
        <td>${archived ? "" : `<button type="button" class="remove-member-btn" data-user-id="${escapeHtml(m.user_id)}">Quitar</button>`}</td>
      </tr>`,
    )
    .join("");
  const addOptions = available.length
    ? available.map((s) => `<option value="${escapeHtml(s.id)}">${escapeHtml(s.display_name)}</option>`).join("")
    : `<option value="" disabled>Sin alumnos disponibles</option>`;
  return `
    <section class="panel members-editor" data-pdf-skip>
      <h4>Integrantes del informe</h4>
      <div class="data-table-wrap">
        <table class="data-table">
          <thead><tr><th>Nombre</th><th>Rol</th><th>Estado</th><th>Aceptado</th><th></th></tr></thead>
          <tbody>${rows}</tbody>
        </table>
      </div>
      ${archived
        ? `<p class="submission-meta">El curso fue archivado: los integrantes y el subgrupo del informe ya no se pueden cambiar.</p>`
        : `<div class="members-add-row">
        <select class="add-member-select">
          <option value="">— Agregar alumno —</option>
          ${addOptions}
        </select>
        <button type="button" class="add-member-btn">Agregar</button>
        <span class="members-status submission-meta"></span>
      </div>
      ${moveMarkup(submission, course)}`}
    </section>
  `;
}

function subgroupOptions(group, selected) {
  const numbers = Array.from({ length: group?.subgroup_count ?? 0 }, (_, i) => i + 1);
  const placeholder = numbers.includes(selected) ? "" : `<option value="" selected>— Elegí subgrupo —</option>`;
  return placeholder + numbers
    .map((n) => `<option value="${n}" ${n === selected ? "selected" : ""}>${subgroupLabel(n, group.subgroup_names?.[n])}</option>`)
    .join("");
}

function moveMarkup(submission, course) {
  if (!course?.groups.length) return "";
  const current = course.groups.find((g) => g.id === submission.group_id);
  return `
      <div class="members-add-row report-move">
        <select class="move-group-select" aria-label="Grupo de destino">
          ${current ? "" : `<option value="" selected>— Elegí un grupo —</option>`}
          ${course.groups.map((g) => `<option value="${escapeHtml(g.id)}" ${g.id === current?.id ? "selected" : ""}>${escapeHtml(g.name)}</option>`).join("")}
        </select>
        <select class="move-subgroup-select" aria-label="Subgrupo de destino">${subgroupOptions(current, submission.subgroup_number)}</select>
        <button type="button" class="move-report-btn">Mover informe</button>
      </div>`;
}

export function wireMembersEditor(target, submissionId) {
  const editor = target.querySelector(".members-editor");
  if (!editor) return;
  const { side } = state;
  const statusEl = editor.querySelector(".members-status");
  const setStatus = (msg) => { if (statusEl) statusEl.textContent = msg; };
  const failed = (msg) => {
    setStatus(msg);
    toastIfAway("submissions", msg);
  };
  const groupSelect = editor.querySelector(".move-group-select");
  const subgroupSelect = editor.querySelector(".move-subgroup-select");
  const groupOf = (id) => state.academic?.courses.flatMap((c) => c.groups).find((g) => g.id === id);

  groupSelect?.addEventListener("change", () => {
    subgroupSelect.innerHTML = subgroupOptions(groupOf(groupSelect.value), Number(subgroupSelect.value));
  });
  editor.querySelector(".move-report-btn")?.addEventListener("click", async (event) => {
    const button = event.currentTarget;
    if (!groupSelect.value) return setStatus("Elegí un grupo.");
    if (!subgroupSelect.value) return setStatus("Elegí un subgrupo.");
    button.disabled = true;
    setStatus("Moviendo...");
    const target = { group_id: groupSelect.value, subgroup_number: Number(subgroupSelect.value) };
    await trackWorkspaceTask(submissionId, (async () => {
      try {
        await postJson(`/api/submissions/${submissionId}/report`, target);
      } catch (error) {
        failed(error.message);
        button.disabled = false;
        return;
      }
      try {
        const [{ loadAcademic }, { loadSubmissions }] = await Promise.all([import("./academic.js"), import("./submissions.js")]);
        await Promise.all([loadAcademic(state.side, { typed: true }), loadSubmissions()]);
      } catch {
        failed("Se movió el informe; recargá la página para ver los cambios.");
        return;
      }
      await reopenAfterSaving(submissionId, side, "Informe movido");
    })());
  });

  editor.querySelectorAll(".remove-member-btn").forEach((btn) => {
    btn.addEventListener("click", async () => {
      btn.disabled = true;
      setStatus("Quitando...");
      await trackWorkspaceTask(submissionId, (async () => {
        try {
          await postJson(`/api/submissions/${submissionId}/members/remove`, { user_id: btn.dataset.userId });
        } catch (error) {
          failed(error.message);
          btn.disabled = false;
          return;
        }
        await reopenAfterSaving(submissionId, side, "Integrante quitado del informe");
      })());
    });
  });

  editor.querySelector(".add-member-btn")?.addEventListener("click", async () => {
    const select = editor.querySelector(".add-member-select");
    const userId = select?.value;
    if (!userId) { setStatus("Seleccioná un alumno."); return; }
    setStatus("Agregando...");
    await trackWorkspaceTask(submissionId, (async () => {
      try {
        await postJson(`/api/submissions/${submissionId}/members`, { user_id: userId, force_accept: true });
      } catch (error) {
        failed(error.message);
        return;
      }
      await reopenAfterSaving(submissionId, side, "Integrante agregado al informe");
    })());
  });
}
