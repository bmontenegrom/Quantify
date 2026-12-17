import { test } from "node:test";
import assert from "node:assert/strict";

import { groupByBaseName, matchingMembers, tableCount, tableView } from "../static/lib.js";

const people = [
  { name: "Física I", email: "a@x", points: 10 },
  { name: "álvaro Pérez", email: "alvaro@x", points: null },
  { name: "Beatriz", email: "bea@x", points: 2 },
  { name: "Química 10", email: "q@x", points: 30 },
  { name: "Química 9", email: "q9@x", points: "" },
];
const fields = (p) => [p.name, p.email];
const names = (view) => view.items.map((p) => p.name);

test("tableView busca sin tildes ni mayúsculas", () => {
  assert.deepEqual(names(tableView(people, { query: "fisica", fields })), ["Física I"]);
  assert.deepEqual(names(tableView(people, { query: "ALVARO", fields })), ["álvaro Pérez"]);
  assert.deepEqual(names(tableView(people, { query: "  ", fields })).length, 5);
});

test("tableView exige todas las palabras, en cualquier campo", () => {
  assert.deepEqual(names(tableView(people, { query: "perez alvaro@", fields })), ["álvaro Pérez"]);
  assert.deepEqual(names(tableView(people, { query: "quimica 10", fields })), ["Química 10"]);
  assert.equal(tableView(people, { query: "perez beatriz", fields }).total, 0);
});

test("tableView busca también en campos numéricos", () => {
  assert.deepEqual(names(tableView(people, { query: "30", fields: (p) => [p.name, p.points] })), ["Química 10"]);
});

test("tableView ordena texto con locale y números naturales", () => {
  const byName = (p) => p.name;
  assert.deepEqual(names(tableView(people, { sortKey: byName })), ["álvaro Pérez", "Beatriz", "Física I", "Química 9", "Química 10"]);
  assert.deepEqual(names(tableView(people, { sortKey: byName, sortDir: "desc" })), ["Química 10", "Química 9", "Física I", "Beatriz", "álvaro Pérez"]);
});

test("tableView ordena números como números y deja los vacíos al final en ambos sentidos", () => {
  const byPoints = (p) => p.points;
  assert.deepEqual(names(tableView(people, { sortKey: byPoints })), ["Beatriz", "Física I", "Química 10", "álvaro Pérez", "Química 9"]);
  assert.deepEqual(names(tableView(people, { sortKey: byPoints, sortDir: "desc" })), ["Química 10", "Física I", "Beatriz", "álvaro Pérez", "Química 9"]);
});

test("tableView pagina de a 25 y ajusta la página fuera de rango", () => {
  const items = Array.from({ length: 60 }, (_, i) => ({ n: i }));
  const first = tableView(items, {});
  assert.deepEqual([first.items.length, first.page, first.pages, first.total], [25, 1, 3, 60]);
  const last = tableView(items, { page: 3 });
  assert.deepEqual(last.items.map((i) => i.n), Array.from({ length: 10 }, (_, i) => 50 + i));
  assert.equal(tableView(items, { page: 9 }).page, 3);
  assert.equal(tableView(items, { page: 0 }).page, 1);
  const empty = tableView([], { page: 4 });
  assert.deepEqual([empty.items, empty.page, empty.pages, empty.total], [[], 1, 1, 0]);
});

test("tableView cuenta el total filtrado, no el de la página", () => {
  const items = Array.from({ length: 40 }, (_, i) => ({ name: i % 2 ? "par" : "impar" }));
  const view = tableView(items, { query: "impar", fields: (i) => i.name, pageSize: 5, page: 2 });
  assert.deepEqual([view.total, view.pages, view.items.length], [20, 4, 5]);
});

test("groupByBaseName junta instrumentos con el mismo nombre base y deja solos a los demás", () => {
  const items = [
    { id: "v", name: "Osciloscopio GW Instek GDS-1052-U (voltaje)" },
    { id: "r", name: "Regla milimetrada" },
    { id: "t", name: "Osciloscopio GW Instek GDS-1052-U (tiempo)" },
  ];
  const groups = groupByBaseName(items);
  assert.deepEqual(groups.map((g) => [g.base, g.members.map((m) => m.id)]), [
    ["Osciloscopio GW Instek GDS-1052-U", ["v", "t"]],
    ["Regla milimetrada", ["r"]],
  ]);
});

test("una búsqueda que coincide con un miembro devuelve el grupo entero", () => {
  const groups = groupByBaseName([{ name: "Tester (corriente)" }, { name: "Tester (tensión)" }, { name: "Regla" }]);
  const view = tableView(groups, { query: "tension", fields: (m) => m.name, members: (g) => g.members });
  assert.deepEqual(view.items.map((g) => g.members.length), [2]);
});

test("un grupo no coincide si las palabras están repartidas entre miembros distintos", () => {
  const groups = groupByBaseName([{ name: "Tester (corriente)" }, { name: "Tester (tension)" }]);
  const view = tableView(groups, { query: "corriente tension", fields: (m) => m.name, members: (g) => g.members });
  assert.equal(view.total, 0);
});

test("un instrumento llamado igual que el nombre base se suma al grupo de sus variantes", () => {
  const groups = groupByBaseName([{ name: "Balanza" }, { name: "Regla" }, { name: "Balanza (precisión)" }, { name: "Balanza (carga)" }]);
  assert.deepEqual(groups.map((g) => [g.base, g.members.map((m) => m.name)]), [
    ["Balanza", ["Balanza", "Balanza (precisión)", "Balanza (carga)"]],
    ["Regla", ["Regla"]],
  ]);
});

test("tableCount ignora el orden de la tabla y cuenta las filas de los grupos que coinciden", () => {
  const groups = groupByBaseName([{ name: "Tester (corriente)" }, { name: "Tester (tension)" }, { name: "Regla" }]);
  const t = { query: "", sortKey: "Nombre", sortDir: "desc", page: 1 };
  const opts = { fields: (m) => m.name, members: (g) => g.members };
  assert.deepEqual(tableCount(groups, { ...t, ...opts }), { shown: 3, all: 3 });
  assert.deepEqual(tableCount(groups, { ...t, ...opts, query: "tension" }), { shown: 2, all: 3 });
  assert.deepEqual(tableCount(people, { ...t, query: "fisica", fields: (p) => p.name }), { shown: 1, all: people.length });
});

test("un instrumento con sufijo y sin hermanos queda con su nombre completo como base", () => {
  const groups = groupByBaseName([{ name: "Termómetro (ambiente)" }, { name: "Regla" }]);
  assert.deepEqual(groups.map((g) => [g.base, g.members.length]), [["Termómetro (ambiente)", 1], ["Regla", 1]]);
});

test("matchingMembers lista los integrantes con alguna palabra que no explica el propio grupo", () => {
  const members = [{ display_name: "Ana Pérez" }, { display_name: "Ana Gómez" }, { display_name: "Luis Pérez" }];
  const name = (m) => m.display_name;
  assert.deepEqual(matchingMembers(members, ["Grupo 1"], "ana", name), [members[0], members[1]]);
  assert.deepEqual(matchingMembers(members, ["Grupo 1"], "gomez luis", name), [members[1], members[2]], "palabras repartidas entre integrantes");
  assert.deepEqual(matchingMembers(members, ["Grupo 1"], "grupo perez", name), [members[0], members[2]]);
  assert.deepEqual(matchingMembers(members, ["Grupo 1"], "grupo", name), []);
  assert.deepEqual(matchingMembers(members, ["Grupo 1"], "", name), []);
  const lara = [{ display_name: "Lara Díaz" }, { display_name: "Juan Gómez" }];
  assert.deepEqual(matchingMembers(lara, ["Regular"], "lar", name), [lara[0]], "«lar» está en Regular pero también en Lara");
});
