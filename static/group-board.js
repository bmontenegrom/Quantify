import { sideData, state } from "./state.js";
import { fetchJson, postJson } from "./api.js";
import { showToast } from "./toast.js";
import { escapeHtml, subgroupLabel, distribute, listUrl } from "./lib.js";

const freshBoard = (groupId) => ({ groupId, practiceId: "", moves: new Map(), selected: new Set(), status: "" });
let board = freshBoard(null);

function boardFor(group) {
  if (board.groupId !== group.id) board = freshBoard(group.id);
  const isMember = (id) => group.members.some((m) => m.id === id);
  const count = group.subgroup_count ?? 0;
  for (const [id, n] of [...board.moves]) if (!isMember(id) || n > count) board.moves.delete(id);
  for (const id of [...board.selected]) if (!isMember(id)) board.selected.delete(id);
  const practices = sourceGroup(group).course?.practices;
  if (board.practiceId && practices && !practices.some((p) => p.id === board.practiceId)) {
    board.practiceId = "";
    board.moves.clear();
    board.status = "La práctica ya no está habilitada en el curso; se volvió al subgrupo habitual.";
  }
  return board;
}

const hasUnsavedMoves = () => board.moves.size > 0 && Boolean(sourceGroup({ id: board.groupId }).course);

window.addEventListener("beforeunload", (event) => {
  if (!hasUnsavedMoves()) return;
  event.preventDefault();
  event.returnValue = "";
});

const DISCARD = "Hay cambios sin guardar en el tablero de subgrupos. ¿Descartarlos?";
const STILL_SAVING = "Todavía se están guardando los cambios del tablero de subgrupos. Si salís y el guardado falla, se pierden. ¿Salir igual?";

export function canLeaveBoard(groupId) {
  if (board.groupId === groupId) return true;
  if (hasUnsavedMoves() && !window.confirm(board.saving ? STILL_SAVING : DISCARD)) return false;
  board = freshBoard(null);
  return true;
}

function courseOf(group) {
  return (state.academic?.courses ?? []).find((course) => course.id === group.courseId);
}

function exceptionOf(course, group, practiceId, userId) {
  if (!practiceId) return null;
  return (
    (course?.subgroup_assignments ?? []).find(
      (a) => a.group_id === group.id && a.practice_id === practiceId && a.user_id === userId,
    )?.subgroup_number ?? null
  );
}

function savedSubgroup(course, group, practiceId, userId) {
  const usual = group.member_subgroups?.[userId] ?? null;
  return exceptionOf(course, group, practiceId, userId) ?? usual;
}

function currentSubgroup(course, group, userId) {
  const b = boardFor(group);
  return b.moves.has(userId) ? b.moves.get(userId) : savedSubgroup(course, group, b.practiceId, userId);
}

export function renderGroupBoard(group) {
  const b = boardFor(group);
  const course = courseOf(group);
  const frozen = course?.active === false;
  const count = group.subgroup_count ?? 0;
  const names = group.subgroup_names ?? {};
  const practices = course?.practices ?? [];
  const columns = [null, ...Array.from({ length: count }, (_, i) => i + 1)];
  const outside = (course?.members ?? []).filter((m) => !group.members.some((g) => g.id === m.id));

  const card = (member) => {
    const usual = group.member_subgroups?.[member.id] ?? null;
    const now = currentSubgroup(course, group, member.id);
    const isException = b.practiceId && now != null && now !== usual;
    const pending = b.moves.has(member.id);
    return `
      <article class="board-card${pending ? " pending" : ""}" draggable="${!b.saving && !frozen}" data-board-user="${escapeHtml(member.id)}">
        <label>
          <input type="checkbox" class="open-only" data-board-select="${escapeHtml(member.id)}" ${b.selected.has(member.id) ? "checked" : ""} />
          ${escapeHtml(member.display_name)}
        </label>
        ${isException ? `<span class="chip">excepción</span>` : ""}
        ${pending ? `<span class="chip">sin guardar</span>` : ""}
      </article>`;
  };

  const column = (n) => {
    const members = group.members.filter((m) => currentSubgroup(course, group, m.id) === n);
    const title = n == null ? "Sin asignar" : subgroupLabel(n, names[n]);
    return `
      <section class="board-column" data-board-column="${n ?? ""}">
        <header>
          <strong>${title}</strong>
          <span class="submission-meta">${members.length}</span>
          <button type="button" class="open-only" data-board-target="${n ?? ""}" ${b.saving ? "disabled" : ""}>Mover acá</button>
        </header>
        ${members.map(card).join("") || `<p class="submission-meta">—</p>`}
      </section>`;
  };

  return `
    <h3>Asignación a subgrupos</h3>
    <div class="board-toolbar">
      <label>
        Ver
        <select data-board-practice ${b.saving ? "disabled" : ""}>
          <option value="">Subgrupo habitual</option>
          ${practices
            .map((p) => `<option value="${escapeHtml(p.id)}" ${p.id === b.practiceId ? "selected" : ""}>Excepciones: ${escapeHtml(p.name)}</option>`)
            .join("")}
        </select>
      </label>
      <button type="button" class="open-only" data-board-distribute ${b.practiceId || b.saving ? "disabled" : ""}>Repartir</button>
      <button type="button" class="open-only" data-board-save ${b.moves.size && !b.saving ? "" : "disabled"}>Guardar cambios</button>
      <button type="button" class="open-only" data-board-discard ${b.moves.size && !b.saving ? "" : "disabled"}>Descartar</button>
      <span class="submission-meta" data-board-status>${escapeHtml(b.status)}</span>
    </div>
    <p class="submission-meta open-only">Marcá estudiantes y apretá "Mover acá" en el subgrupo de destino, o arrastralos.${
      b.practiceId ? " En esta práctica, llevar a alguien a su subgrupo habitual o a «Sin asignar» quita la excepción." : ""
    }</p>
    <div class="board-columns">${columns.map(column).join("")}</div>
    ${
      outside.length
        ? `<div class="board-add open-only">
            <label>
              Agregar estudiantes del curso
              <select multiple size="${Math.min(6, outside.length)}" data-board-add-select>
                ${outside.map((m) => `<option value="${escapeHtml(m.id)}">${escapeHtml(m.display_name)}</option>`).join("")}
              </select>
            </label>
            <button type="button" data-board-add>Agregar al grupo</button>
          </div>`
        : ""
    }
  `;
}

function moveTo(course, group, userIds, target) {
  const b = boardFor(group);
  if (b.saving) return;
  for (const id of userIds) {
    const to = b.practiceId && target == null ? (group.member_subgroups?.[id] ?? null) : target;
    if (to === savedSubgroup(course, group, b.practiceId, id)) b.moves.delete(id);
    else b.moves.set(id, to);
    b.selected.delete(id);
  }
}

function rememberSaved(course, group, practiceId, assignments) {
  group.member_subgroups ??= {};
  for (const { user_id, subgroup_number } of assignments) {
    if (!practiceId) {
      if (subgroup_number == null) delete group.member_subgroups[user_id];
      else group.member_subgroups[user_id] = subgroup_number;
      course.subgroup_assignments = (course.subgroup_assignments ?? []).filter(
        (a) => !(a.group_id === group.id && a.user_id === user_id && a.subgroup_number === subgroup_number),
      );
      continue;
    }
    const list = (course.subgroup_assignments ??= []);
    const index = list.findIndex((a) => a.group_id === group.id && a.practice_id === practiceId && a.user_id === user_id);
    if (index >= 0) list.splice(index, 1);
    if (subgroup_number != null) {
      list.push({ course_id: course.id, practice_id: practiceId, group_id: group.id, user_id, subgroup_number });
    }
  }
}

function sourceGroup(group) {
  for (const course of sideData("teach").academic?.courses ?? []) {
    const found = course.groups.find((g) => g.id === group.id);
    if (found) return { course, stored: found };
  }
  return { course: null, stored: group };
}

export function wireGroupBoard(container, group, rerender, rerenderMembers) {
  const b = boardFor(group);
  const { course, stored } = sourceGroup(group);
  const usualOf = (id) => stored.member_subgroups?.[id] ?? null;
  const isMember = (id) => stored.members.some((m) => m.id === id);

  container.querySelector("[data-board-practice]")?.addEventListener("change", (event) => {
    if (b.moves.size && !window.confirm(DISCARD)) {
      event.target.value = b.practiceId;
      return;
    }
    b.practiceId = event.target.value;
    b.moves.clear();
    b.selected.clear();
    b.status = "";
    rerender();
  });
  container.querySelectorAll("[data-board-select]").forEach((input) => {
    input.addEventListener("change", () => {
      if (input.checked) b.selected.add(input.dataset.boardSelect);
      else b.selected.delete(input.dataset.boardSelect);
    });
  });
  const clearDropTargets = () =>
    container.querySelectorAll(".drop-target").forEach((el) => el.classList.remove("drop-target"));
  const target = (value) => (value === "" ? null : Number(value));
  container.querySelectorAll("[data-board-target]").forEach((button) => {
    button.addEventListener("click", () => {
      if (!b.selected.size) {
        b.status = "Marcá primero los estudiantes que querés mover.";
        return rerender();
      }
      moveTo(course, stored, [...b.selected], target(button.dataset.boardTarget));
      b.status = "";
      rerender();
    });
  });
  container.querySelectorAll("[data-board-user]").forEach((cardEl) => {
    cardEl.addEventListener("dragstart", (event) => {
      const id = cardEl.dataset.boardUser;
      const ids = b.selected.has(id) ? [...b.selected] : [id];
      event.dataTransfer.setData("text/plain", JSON.stringify(ids));
      event.dataTransfer.effectAllowed = "move";
    });
    cardEl.addEventListener("dragend", clearDropTargets);
  });
  container.querySelectorAll("[data-board-column]").forEach((columnEl) => {
    columnEl.addEventListener("dragover", (event) => {
      event.preventDefault();
      columnEl.classList.add("drop-target");
    });
    columnEl.addEventListener("dragleave", (event) => {
      if (!columnEl.contains(event.relatedTarget)) columnEl.classList.remove("drop-target");
    });
    columnEl.addEventListener("drop", (event) => {
      event.preventDefault();
      clearDropTargets();
      let ids = [];
      try {
        ids = JSON.parse(event.dataTransfer.getData("text/plain"));
      } catch {
        return;
      }
      if (!Array.isArray(ids) || !ids.every(isMember)) return;
      moveTo(course, stored, ids, target(columnEl.dataset.boardColumn));
      b.status = "";
      rerender();
    });
  });
  container.querySelector("[data-board-distribute]")?.addEventListener("click", () => {
    const moves = distribute(stored.members, stored.subgroup_count ?? 0, (id) => currentSubgroup(course, stored, id));
    if (!moves.size) {
      b.status = "No hay estudiantes sin asignar.";
    } else {
      for (const [id, n] of moves) b.moves.set(id, n);
      b.status = "";
    }
    rerender();
  });
  container.querySelector("[data-board-discard]")?.addEventListener("click", () => {
    b.moves.clear();
    b.selected.clear();
    b.status = "";
    rerender();
  });
  container.querySelector("[data-board-save]")?.addEventListener("click", async () => {
    if (b.saving) return;
    b.saving = true;
    rerender();
    const practiceId = b.practiceId;
    const sent = new Map(b.moves);
    const assignments = [...sent].map(([user_id, n]) => ({
      user_id,
      subgroup_number: practiceId && (n == null || n === usualOf(user_id)) ? null : n,
    }));
    try {
      await postJson(`/api/academic/groups/${encodeURIComponent(group.id)}/subgroups`, {
        practice_id: practiceId || null,
        assignments,
      });
    } catch (error) {
      b.saving = false;
      b.status = error.message;
      if (b !== board) return showToast(`No se guardaron los cambios del tablero de subgrupos: ${error.message}`, "error");
      return rerender();
    }
    b.saving = false;
    state.academicSaves += 1;
    const current = sourceGroup(group);
    if (current.course) rememberSaved(current.course, current.stored, practiceId, assignments);
    else rememberSaved(course, stored, practiceId, assignments);
    for (const [id, n] of sent) if (b.moves.has(id) && b.moves.get(id) === n) b.moves.delete(id);
    b.status = "Cambios guardados";
    if (b === board) rerender();
    try {
      if (!practiceId && current.course) {
        const { courses } = await fetchJson(listUrl("/api/academic/context", { user: state.user, side: "teach" }));
        const live = sourceGroup(group).course;
        const fresh = courses.find((c) => c.id === live?.id);
        if (fresh) live.subgroup_assignments = fresh.subgroup_assignments;
        if (b === board) rerender();
      }
      const { refreshSubmissionLabels } = await import("./submissions.js");
      await refreshSubmissionLabels();
    } catch {
      showToast("Se guardó el tablero, pero no se pudo actualizar la lista de entregas. Recargá la página.", "error");
    }
  });
  container.querySelector("[data-board-add]")?.addEventListener("click", async () => {
    const select = container.querySelector("[data-board-add-select]");
    const ids = [...select.selectedOptions].map((option) => option.value);
    if (!ids.length) {
      b.status = "Elegí al menos un estudiante para agregar.";
      return rerender();
    }
    const added = [];
    try {
      for (const id of ids) {
        await postJson(`/api/academic/groups/${encodeURIComponent(group.id)}/members`, { user_id: id });
        added.push(id);
      }
      b.status = `${added.length === 1 ? "Estudiante agregado" : "Estudiantes agregados"} al grupo`;
    } catch (error) {
      b.status = error.message;
      if (b !== board) showToast(`No se pudo terminar de agregar estudiantes a ${group.name}: ${error.message}`, "error");
    }
    if (added.length) state.academicSaves += 1;
    const { course, stored } = sourceGroup(group);
    for (const id of added) {
      const member = course?.members.find((m) => m.id === id);
      if (member && !stored.members.some((m) => m.id === id)) stored.members.push(member);
    }
    stored.members.sort((x, y) => x.display_name.localeCompare(y.display_name, "es"));
    if (state.activeGroupId === group.id) state.groupMemberStatus = "";
    rerenderMembers();
  });
}
