import { state } from "./state.js";
import { courseSelect, groupSelect, measurementFields, practiceSelect, studentComment } from "./dom.js";
import { collectMeasurements, collectFinalResults } from "./forms.js";
import { Chronometer, CHRONO_MODES } from "./chronometer.js";
import { chronoKeyFor, chronoHelperKey } from "./forms-chrono.js";
import { unitChoices } from "./forms-shared.js";

export function draftKey() {
  const uid = state.user?.id ?? "anon";
  const groupId = measurementFields.dataset.groupId ?? groupSelect.value;
  return `quantify-draft:${uid}:${courseSelect.value}:${groupId}:${practiceSelect.value}`;
}

function canSaveDraft() {
  if (state.draftPreviewPracticeId || state.editingSubmissionId || state.restoringCancelledSubmission || !state.practiceForm) return false;
  if (measurementFields.dataset.groupId === undefined) return false;
  return state.practiceForm.definition.practice_id === practiceSelect.value;
}

export function saveDraft() {
  if (canSaveDraft()) writeDraft(draftKey());
}

function writeDraft(key) {
  const draft = {
    measurements: collectMeasurements({ incomplete: true }),
    finalResults: collectFinalResults({ incomplete: true }),
    comment: studentComment?.value ?? "",
    chrono: chronoDraft(),
    units: unitChoices(measurementFields),
    savedAt: Date.now(),
  };
  try {
    localStorage.setItem(key, JSON.stringify(draft));
  } catch {
  }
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

export function restoreChronoDraft(chrono) {
  state.chronometers.clear();
  state.seriesDebug.clear();
  state.chronoModes.clear();
  for (const [key, saved] of Object.entries(chrono && typeof chrono === "object" ? chrono : {})) {
    if (!saved || typeof saved !== "object") continue;
    const restored = Chronometer.fromJSON(saved);
    if (restored.count) state.chronometers.set(key, restored);
    if (CHRONO_MODES.includes(saved.mode)) state.chronoModes.set(key, saved.mode);
    const discarded = Array.isArray(saved.discarded) ? saved.discarded.filter(Number.isInteger) : [];
    const bins = Number.isInteger(saved.bins) && saved.bins > 0 ? saved.bins : 0;
    if (restored.count && (discarded.length || bins)) {
      state.seriesDebug.set(key, { discarded: new Set(discarded), bins });
    }
  }
}

export function loadDraft() {
  try {
    const raw = localStorage.getItem(draftKey());
    return raw ? JSON.parse(raw) : null;
  } catch {
    return null;
  }
}

export function clearDraft(key) {
  if (pendingDraftKey === key) pendingDraftKey = null;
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
