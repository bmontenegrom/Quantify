import { test } from "node:test";
import assert from "node:assert/strict";

import { renderGroupSchedule, groupScheduleFields, groupSchedulePayload } from "../static/lib.js";

test("renderGroupSchedule muestra día y horario", () => {
  assert.equal(renderGroupSchedule({ weekday: 2, start_time: "08:00", end_time: "11:00" }), "Martes 8:00–11:00");
  assert.equal(renderGroupSchedule({ weekday: 7 }), "Domingo");
  assert.equal(renderGroupSchedule({ start_time: "14:30" }), "14:30");
  assert.equal(renderGroupSchedule({}), "");
});

test("groupScheduleFields marca el día elegido", () => {
  assert.match(groupScheduleFields({ weekday: 3 }), /value="3" selected>Miércoles/);
  assert.match(groupScheduleFields(), /value="" selected>Sin día/);
});

test("groupSchedulePayload manda null cuando falta", () => {
  assert.deepEqual(groupSchedulePayload({ weekday: "", start_time: "", end_time: "" }), { weekday: null, start_time: null, end_time: null });
  assert.deepEqual(groupSchedulePayload({ weekday: "5", start_time: "08:00", end_time: "09:00" }), { weekday: 5, start_time: "08:00", end_time: "09:00" });
});
