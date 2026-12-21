import { state } from "./state.js";
import { format } from "./lib.js";
import { gradePct, gradeSavesSettled, loadGrades, missingText, outcomeText, scaleText } from "./gradebook.js";
import { downloadPdf, pdfDocument, pdfFileName, pdfText } from "./pdf.js";

const cell = (value, extra = {}) => ({ text: pdfText(value), ...extra });
const judged = (text, summary, withMissing) => [text, withMissing && missingText(summary)].filter(Boolean).join("\n");

export function gradebookPdfContent(book, groups = []) {
  const categories = book.categories.filter((category) => category.items.length > 0);
  const withOutcome = book.outcomes.length > 0;
  const named = groups.filter((group) => group.name !== "General").toSorted((a, b) => a.name.localeCompare(b.name));
  const head = ["Alumno", "Grupos", ...categories.map((category) => category.name), "Total", "Nota", ...(withOutcome ? ["Estado"] : []), "Faltas"];
  const rows = book.students.map((summary) => {
    const id = summary.student.id;
    const totals = categories.map((category) => {
      const total = summary.totals_by_category.find((entry) => entry.category_id === category.id);
      return total ? `${format(total.points)} / ${format(total.possible)}` : "-";
    });
    return [
      summary.student.display_name,
      named.filter((group) => group.members.some((member) => member.id === id)).map((group) => group.name).join(", "),
      ...totals,
      summary.total_pct == null ? "-" : gradePct(summary.total_pct),
      judged(scaleText(summary), summary, !withOutcome),
      ...(withOutcome ? [judged(outcomeText(summary), summary, true)] : []),
      String(summary.attendance.filter((entry) => entry.present === false).length),
    ].map((value) => cell(value));
  });
  return [
    { text: "Libreta", style: "h2" },
    {
      table: { headerRows: 1, dontBreakRows: true, widths: Array(head.length).fill("auto"), body: [head.map((name) => cell(name, { bold: true })), ...rows] },
      layout: "lightHorizontalLines",
      margin: [0, 4, 0, 8],
    },
  ];
}

export function downloadGradebookPdf(button, course) {
  const build = async () => {
    await gradeSavesSettled();
    if (!state.gradebooks.some((book) => book.course.id === course.id)) await loadGrades();
    const book = state.gradebooks.find((item) => item.course.id === course.id);
    return pdfDocument({
      title: "Libreta",
      header: `${course.name} (${course.term})`,
      orientation: "landscape",
      content: gradebookPdfContent(book, course.groups),
    });
  };
  return downloadPdf(button, build, pdfFileName("libreta", pdfText(course.name), pdfText(course.term)));
}
