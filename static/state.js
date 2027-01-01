import { initialSide } from "./lib.js";

export const sideState = () => ({
  academic: null,
  submissions: [],
  gradebooks: [],
  activeSubmissionId: null,
  activeSubmission: null,
  submissionFilters: { groupId: "", subgroupNumber: "", query: "" },
});

const initialState = () => ({
  ...sideState(),
  side: "teach",
  parked: sideState(),
  user: null,
  academicSaves: 0,
  practices: [],
  activeStudentId: null,
  studentDetailSection: "overview",
  studentActionStatus: "",
  editingUserId: null,
  userActionStatus: "",
  activeGroupId: null,
  groupActionStatus: "",
  subgroupNameStatus: "",
  groupMemberStatus: "",
  activeCourseId: null,
  courseActionStatus: "",
  courseDuplicate: null,
  courseDuplicatePending: null,
  showArchivedCourses: false,
  courseStaffStatus: "",
  highlightedStudentId: null,
  highlightedCourseId: null,
  instruments: [],
  activeInstrumentId: null,
  instrumentActionStatus: "",
  instrumentCourseId: null,
  editingScaleId: null,
  activePracticeId: null,
  practiceDefinition: null,
  practiceActionStatus: "",
  practiceInstituteId: null,
  instituteStatus: "",
  openInstituteId: null,
  importReport: null,
  editing: { kind: null, id: null },
  practiceGuide: null,
  practiceGuideLastStep: null,
  practiceForm: null,
  chronometers: new Map(),
  seriesDebug: new Map(),
  chronoModes: new Map(),
  editingSubmissionId: null,
  editingPracticeId: null,
  editingGroupId: null,
  editingLate: null,
  prefillCourseId: null,
  draftPreviewPracticeId: null,
  editPrefill: null,
  invitations: [],
  tables: {},
  folds: {},
  seenProblems: new Map(),
});

export const state = initialState();

export function startSession(user) {
  const { folds } = state;
  for (const key of Object.keys(folds)) delete folds[key];
  Object.assign(state, initialState(), { folds, user, side: initialSide(user) });
}

export const sideData = (side) => (side === state.side ? state : state.parked);

export function swapSide(side) {
  if (side === state.side) return false;
  const left = Object.fromEntries(Object.keys(state.parked).map((key) => [key, state[key]]));
  Object.assign(state, state.parked, { side, parked: left });
  return true;
}

export function courseResultFormat(courseId) {
  const course = state.academic?.courses?.find((c) => c.id === courseId);
  return { u_sig_figs: course?.u_sig_figs ?? "auto", notation: course?.notation ?? "auto" };
}
