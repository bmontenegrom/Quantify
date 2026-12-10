import { test } from "node:test";
import assert from "node:assert/strict";
import { applyConstant, ensureConstants } from "../static/constants.js";

test("elegir una constante vuelve el k de la U dada a 2", async () => {
  globalThis.document = { querySelectorAll: () => [] };
  globalThis.fetch = async () => new Response(JSON.stringify([{ symbol: "g", name: "Gravedad", unit: "m/s2", value: 9.8, u: 0.1, source: "x" }]));
  await ensureConstants();
  const elements = Object.fromEntries(
    ["role", "display_symbol", "slot_count", "optional", "per_determination", "symbol", "name", "unit", "quantity", "default_value", "default_u", "given_k", "fixed"].map(
      (name) => [name, { value: "", dispatchEvent() {} }],
    ),
  );
  elements.given_k.value = "3";
  applyConstant({ elements }, "0");
  assert.equal(elements.given_k.value, "");
  assert.equal(elements.default_u.value, "0.1");
});
