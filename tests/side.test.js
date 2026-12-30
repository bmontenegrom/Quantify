import test from "node:test";
import assert from "node:assert/strict";
import { hasBothSides, initialSide, listUrl, teacherView } from "../static/lib.js";
import { startSession, state, swapSide } from "../static/state.js";

const USERS = {
  estudiante: { role: "estudiante", teaches: false, takes: true },
  admin: { role: "admin", teaches: true, takes: false },
  enseña: { role: "docente", teaches: true, takes: false },
  cursa: { role: "docente", teaches: false, takes: true },
  ambos: { role: "docente", teaches: true, takes: true },
};

test("cada persona arranca del lado que le toca y solo quien tiene los dos ve las secciones", () => {
  const expected = { estudiante: "take", admin: "teach", enseña: "teach", cursa: "take", ambos: "teach" };
  for (const [kind, user] of Object.entries(USERS)) {
    assert.equal(initialSide(user), expected[kind], kind);
    assert.equal(hasBothSides(user), kind === "ambos", kind);
  }
});

test("teacherView: la versión docente se dibuja solo del lado donde enseña", () => {
  const expected = { estudiante: false, admin: true, enseña: true, cursa: false, ambos: true };
  for (const [kind, user] of Object.entries(USERS)) {
    assert.equal(teacherView({ user, side: initialSide(user) }), expected[kind], kind);
  }
  assert.equal(teacherView({ user: USERS.ambos, side: "take" }), false);
  assert.equal(teacherView({ user: null, side: "teach" }), false);
});

test("listUrl: solo una cuenta docente del lado donde cursa pide como estudiante", () => {
  const url = "/api/submissions";
  const expected = { estudiante: url, admin: url, enseña: url, cursa: `${url}?as=student`, ambos: url };
  for (const [kind, user] of Object.entries(USERS)) {
    assert.equal(listUrl(url, { user, side: initialSide(user) }), expected[kind], kind);
  }
  assert.equal(listUrl(url, { user: USERS.ambos, side: "take" }), `${url}?as=student`);
});

test("swapSide: lo de un lado no aparece en el otro y vuelve intacto", () => {
  startSession(USERS.ambos);
  const taught = {
    academic: { courses: [{ id: "enseña" }] },
    submissions: [{ id: "e1" }],
    gradebooks: [{ course: { id: "enseña" } }],
    activeSubmissionId: "e1",
    activeSubmission: { id: "e1" },
    submissionFilters: { groupId: "g", subgroupNumber: "2", query: "ana" },
  };
  Object.assign(state, taught);
  assert.equal(swapSide("teach"), false);
  assert.equal(swapSide("take"), true);
  assert.equal(state.side, "take");
  assert.equal(state.academic, null);
  assert.deepEqual([state.submissions, state.gradebooks], [[], []]);
  assert.deepEqual([state.activeSubmissionId, state.activeSubmission], [null, null]);
  assert.deepEqual(state.submissionFilters, { groupId: "", subgroupNumber: "", query: "" });
  state.submissions = [{ id: "c1" }];
  swapSide("teach");
  for (const [key, value] of Object.entries(taught)) assert.equal(state[key], value, key);
  swapSide("take");
  assert.deepEqual(state.submissions, [{ id: "c1" }]);
});

test("startSession borra lo de la sesión anterior, de los dos lados", () => {
  startSession(USERS.ambos);
  state.submissions = [{ id: "e1" }];
  swapSide("take");
  state.submissions = [{ id: "c1" }];
  state.activeCourseId = "x";
  const { folds } = state;
  folds.abierto = true;
  startSession(USERS.estudiante);
  assert.equal(state.user, USERS.estudiante);
  assert.equal(state.side, "take");
  assert.deepEqual([state.submissions, state.parked.submissions, state.activeCourseId], [[], [], null]);
  assert.equal(state.folds, folds);
  assert.deepEqual(folds, {});
});
