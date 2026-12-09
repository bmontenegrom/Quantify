import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

import { measureParts, measureText, setResultFormat } from "../static/lib.js";

const cases = JSON.parse(readFileSync(new URL("./fixtures/formato.json", import.meta.url), "utf8"));

test("measureParts cumple el fixture de formato", () => {
  for (const c of cases) {
    const rule = { u_sig_figs: c.u_sig_figs, notation: c.notation };
    assert.deepEqual(
      measureParts(c.value, c.U, rule),
      { value: c.value_text, u: c.u_text, text: c.text },
      JSON.stringify(c),
    );
  }
});

test("measureText usa la regla vigente del curso", () => {
  assert.equal(measureText(9.81234, 0.0345), "9,81 ± 0,03");
  setResultFormat({ u_sig_figs: "2", notation: "cientifica" });
  assert.equal(measureText(9.81234, 0.0345), "(9,812 ± 0,035) × 10⁰");
  setResultFormat(undefined);
  assert.equal(measureText(9.81234, 0.0345), "9,81 ± 0,03");
});
