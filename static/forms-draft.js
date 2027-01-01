import { state } from "./state.js";
import { courseSelect, groupSelect, measurementFields, practiceSelect, studentComment } from "./dom.js";
import { collectDraftMeasurements, collectFinalResults } from "./forms.js";
import { Chronometer, CHRONO_MODES } from "./chronometer.js";
import { chronoKeyFor, chronoHelperKey } from "./forms-chrono.js";
import { histogramBins } from "./lib.js";
import { definitionUnits, unitChoices, writtenUnits } from "./forms-shared.js";

export function draftKey({
  course_id = courseSelect.value,
  group_id = measurementFields.dataset.groupId ?? groupSelect.value,
  practice_id = practiceSelect.value,
} = {}) {
  return `quantify-draft:${state.user?.id ?? "anon"}:${course_id}:${group_id}:${practice_id}`;
}

const memoryDrafts = new Map();

export function storeDraft(key, draft) {
  const raw = JSON.stringify({ ...draft, savedAt: Date.now() });
  try {
    localStorage.setItem(key, raw);
    memoryDrafts.delete(key);
  } catch {
    memoryDrafts.set(key, raw);
  }
}

function canSaveDraft() {
  if (state.draftPreviewPracticeId || state.editingSubmissionId || !state.practiceForm) return false;
  if (measurementFields.dataset.groupId === undefined) return false;
  return state.practiceForm.definition.practice_id === practiceSelect.value;
}

export function saveDraft() {
  if (canSaveDraft()) writeDraft(draftKey());
}

function writeDraft(key) {
  storeDraft(key, formDraft());
}

export function formDraft() {
  return {
    measurements: collectDraftMeasurements({ incomplete: true }),
    finalResults: collectFinalResults({ incomplete: true }),
    comment: studentComment?.value ?? "",
    chrono: chronoDraft(),
    ...draftUnits(),
  };
}

function draftUnits() {
  return {
    units: unitChoices(measurementFields),
    writtenUnits: writtenUnits(measurementFields),
    inputUnits: definitionUnits(state.practiceForm.definition),
    notes: [...measurementFields.querySelectorAll("[data-note]")].map((p) => JSON.parse(p.dataset.note)),
  };
}

function renderedChronoKeys() {
  const rows = [...measurementFields.querySelectorAll('.measurement-row[data-is-chrono="1"]')].map(chronoKeyFor);
  const helpers = [...measurementFields.querySelectorAll(".chrono-helper")].map((_, i) => chronoHelperKey(i));
  return [...rows, ...helpers];
}

function chronoDraft() {
  const out = {};
  for (const key of renderedChronoKeys()) {
    const chrono = state.chronometers.get(key);
    const mode = state.chronoModes.get(key) ?? null;
    if (!chrono?.count) {
      if (mode) out[key] = { mode };
      continue;
    }
    const dbg = state.seriesDebug.get(key);
    out[key] = { ...chrono.toJSON(), mode, discarded: dbg ? [...dbg.discarded] : [], bins: dbg?.bins ?? 0 };
  }
  return out;
}

let chronoDraftKey = null;

export function forgetOtherChronos(key) {
  if (chronoDraftKey !== key) chronoDraftKey = null;
}

export function restoreChronoDraft(chrono, key = null) {
  const running = key && key === chronoDraftKey ? [...state.chronometers].filter(([, c]) => c.state === "running") : [];
  chronoDraftKey = key;
  state.chronometers.clear();
  state.seriesDebug.clear();
  state.chronoModes.clear();
  for (const [key, saved] of Object.entries(chrono && typeof chrono === "object" ? chrono : {})) {
    if (!saved || typeof saved !== "object") continue;
    const restored = Chronometer.fromJSON(saved);
    if (restored.count) state.chronometers.set(key, restored);
    if (CHRONO_MODES.includes(saved.mode)) state.chronoModes.set(key, saved.mode);
    const discarded = Array.isArray(saved.discarded) ? saved.discarded.filter(Number.isInteger) : [];
    const bins = histogramBins(saved.bins);
    if (restored.count && (discarded.length || bins)) {
      state.seriesDebug.set(key, { discarded: new Set(discarded), bins });
    }
  }
  for (const [key, live] of running) state.chronometers.set(key, live);
}

export function loadDraft(key = draftKey()) {
  try {
    const raw = memoryDrafts.get(key) ?? localStorage.getItem(key);
    return raw ? JSON.parse(raw) : null;
  } catch {
    return null;
  }
}

export function clearDraft(key) {
  if (pendingDraftKey === key) pendingDraftKey = null;
  if (chronoDraftKey === key) chronoDraftKey = null;
  memoryDrafts.delete(key);
  try {
    localStorage.removeItem(key);
  } catch {
  }
}

let draftSaveTimer = null;
let pendingDraftKey = null;
export function scheduleDraftSave() {
  clearTimeout(draftSaveTimer);
  pendingDraftKey = canSaveDraft() ? draftKey() : null;
  draftSaveTimer = setTimeout(flushDraftSave, 350);
}

export function flushDraftSave() {
  clearTimeout(draftSaveTimer);
  const key = pendingDraftKey;
  pendingDraftKey = null;
  if (key && state.practiceForm) writeDraft(key);
}
