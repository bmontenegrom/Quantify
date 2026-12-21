import { downloadBlob, whileDisabled } from "./lib.js";

const VENDOR = new URL("./vendor/pdfmake/", import.meta.url);
const TEXT = 3;
const ELEMENT = 1;
const SKIPPED = new Set(["button", "form", "input", "select", "textarea", "script", "style", "template"]);
const INLINE = new Set(["a", "abbr", "b", "br", "code", "em", "i", "label", "mark", "s", "small", "span", "strong", "sub", "sup", "time", "u"]);
const TITLES = new Set(["h2", "h3", "h4"]);
const LABELS = ["metric-label", "teacher-comment-head"];
const MISSING_GLYPHS = { "✓": "√", "✗": "×", "★": "*" };
const SVG_STYLES = ["fill", "stroke", "stroke-width", "stroke-dasharray", "opacity", "font-size", "text-anchor"];

let loading = null;

function loadScript(file) {
  return new Promise((resolve, reject) => {
    const script = document.createElement("script");
    script.src = new URL(file, VENDOR).href;
    script.onload = resolve;
    script.onerror = () => {
      script.remove();
      reject(new Error(file));
    };
    document.head.append(script);
  });
}

async function loadScripts() {
  await loadScript("pdfmake.min.js");
  await loadScript("vfs_fonts.js");
  window.pdfMake.setUrlAccessPolicy(() => false);
  return window.pdfMake;
}

export function loadPdfMake() {
  loading ??= loadScripts().catch(() => {
    loading = null;
    throw new Error("No se pudo cargar el generador de PDF.");
  });
  return loading;
}

function uruguayDateTime(date) {
  const [day, time] = new Date(date.getTime() - 3 * 3_600_000).toISOString().split("T");
  return `${day.split("-").reverse().join("/")} ${time.slice(0, 5)}`;
}

export function pdfDocument({ title, header, orientation = "portrait", content, now = new Date() }) {
  const band = (left, right, margin) => ({
    columns: [{ text: String(left), width: "*" }, { text: right, width: "auto", alignment: "right" }],
    columnGap: 12,
    margin,
    fontSize: 8,
    color: "#5f6b7e",
  });
  const generated = `Generado ${uruguayDateTime(now)}`;
  return {
    pageSize: "A4",
    pageOrientation: orientation,
    pageMargins: [40, 52, 40, 48],
    info: { title: String(title) },
    defaultStyle: { font: "Roboto", fontSize: 9 },
    styles: {
      h2: { fontSize: 15, bold: true, margin: [0, 4, 0, 6] },
      h3: { fontSize: 12, bold: true, margin: [0, 8, 0, 4] },
      h4: { fontSize: 10, bold: true, margin: [0, 6, 0, 3] },
    },
    header: () => band(header, "Quantify", [40, 24, 40, 0]),
    footer: (page, pages) => band(generated, `Página ${page} de ${pages}`, [40, 16, 40, 0]),
    content,
  };
}

export function pdfFileName(...parts) {
  const name = parts.map((part) => String(part ?? "").trim()).filter(Boolean).join("-");
  return `${name.replace(/[<>:"/\\|?*\u0000-\u001f\u007f]/g, "-")}.pdf`;
}

const tagOf = (node) => (node.nodeType === ELEMENT ? node.tagName.toLowerCase() : "");
const children = (node) => [...(node.childNodes ?? [])].filter((child) => !isSkipped(child));

function isSkipped(node) {
  if (node.nodeType === TEXT) return false;
  if (node.nodeType !== ELEMENT) return true;
  return SKIPPED.has(tagOf(node)) || node.hasAttribute("hidden") || node.hasAttribute("data-pdf-skip") || node.classList.contains("hidden");
}

const isInline = (node) => node.nodeType === TEXT || (INLINE.has(tagOf(node)) && children(node).every(isInline));

function textRuns(node, style = {}, pre = false) {
  if (node.nodeType === TEXT) {
    const text = node.textContent.replace(/[✓✗★]/g, (glyph) => MISSING_GLYPHS[glyph]);
    return [{ text: pre ? text : text.replace(/\s+/g, " "), ...style }];
  }
  const tag = tagOf(node);
  if (tag === "br") return [{ text: "\n" }];
  if (tag === "svg") return [];
  const own = tag === "sub" || tag === "sup" ? { [tag]: true } : style;
  const keep = pre || node.classList.contains("teacher-comment-body");
  const runs = children(node).flatMap((child) => textRuns(child, own, keep));
  return INLINE.has(tag) || tag === "td" || tag === "th" ? runs : [{ text: "\n" }, ...runs, { text: "\n" }];
}

function joinRuns(runs) {
  const merged = [];
  for (const run of runs) {
    const last = merged.at(-1);
    if (last && last.sub === run.sub && last.sup === run.sup) last.text += run.text;
    else merged.push({ ...run });
  }
  for (const run of merged) run.text = run.text.replace(/ {2,}/g, " ").replace(/ *\n */g, "\n");
  if (merged.length) {
    merged[0].text = merged[0].text.trimStart();
    merged.at(-1).text = merged.at(-1).text.trimEnd();
  }
  const filled = merged.filter((run) => run.text);
  return filled.some((run) => run.sub || run.sup) ? filled : (filled[0]?.text ?? "");
}

const textOf = (...nodes) => joinRuns(nodes.flatMap((node) => textRuns(node)));

function tableRows(table) {
  const head = [];
  const body = [];
  for (const child of children(table)) {
    const tag = tagOf(child);
    if (tag === "tr") body.push(child);
    if (["thead", "tbody", "tfoot"].includes(tag)) {
      (tag === "thead" ? head : body).push(...children(child).filter((row) => tagOf(row) === "tr"));
    }
  }
  return { rows: [...head, ...body], headerRows: head.length };
}

function tableNode(table) {
  const { rows, headerRows } = tableRows(table);
  const body = rows.map(() => []);
  const span = (cell, name) => Math.max(1, Number(cell.getAttribute(name)) || 1);
  rows.forEach((row, r) => {
    let c = 0;
    for (const cell of children(row).filter((node) => ["td", "th"].includes(tagOf(node)))) {
      while (body[r][c]) c++;
      const colSpan = span(cell, "colspan");
      const rowSpan = Math.min(span(cell, "rowspan"), (r < headerRows ? headerRows : rows.length) - r);
      for (let i = 0; i < rowSpan; i++) for (let j = 0; j < colSpan; j++) body[r + i][c + j] = { text: "" };
      body[r][c] = {
        text: textOf(cell),
        ...(tagOf(cell) === "th" && { bold: true }),
        ...(colSpan > 1 && { colSpan }),
        ...(rowSpan > 1 && { rowSpan }),
      };
      c += colSpan;
    }
  });
  const columns = Math.max(0, ...body.map((row) => row.length));
  if (!columns) return null;
  for (const row of body) for (let c = 0; c < columns; c++) row[c] ??= { text: "" };
  return {
    table: { headerRows, dontBreakRows: true, widths: Array(columns).fill("auto"), body },
    layout: "lightHorizontalLines",
    margin: [0, 4, 0, 8],
    ...(columns > 7 && { fontSize: 7 }),
  };
}

export function inlineSvg(svg) {
  const clone = svg.cloneNode(true);
  const targets = [clone, ...clone.querySelectorAll("*")];
  const root = document.documentElement;
  const theme = root.getAttribute("data-theme");
  root.setAttribute("data-theme", "light");
  try {
    [svg, ...svg.querySelectorAll("*")].forEach((source, i) => {
      const computed = getComputedStyle(source);
      const target = targets[i];
      for (const name of SVG_STYLES) {
        const value = computed.getPropertyValue(name);
        if (value) target.setAttribute(name, value.replace(/currentcolor/gi, computed.color));
      }
      if (target.tagName.toLowerCase() === "text") target.setAttribute("font-family", "Roboto");
      target.removeAttribute("class");
      target.removeAttribute("style");
    });
  } finally {
    if (theme === null) root.removeAttribute("data-theme");
    else root.setAttribute("data-theme", theme);
  }
  return new XMLSerializer().serializeToString(clone);
}

function svgNode(svg) {
  const width = Number((svg.getAttribute("viewBox") ?? "").trim().split(/[\s,]+/)[2]) || 320;
  return { svg: inlineSvg(svg), width: Math.min(width, 480), margin: [0, 6, 0, 6] };
}

function blockNodes(node) {
  const tag = tagOf(node);
  if (tag === "svg") return [svgNode(node)];
  if (tag === "table") return [tableNode(node)].filter(Boolean);
  if (TITLES.has(tag)) {
    const text = textOf(node);
    return text.length ? [{ text, style: tag }] : [];
  }
  return domToPdf(node);
}

export function domToPdf(root) {
  if (isSkipped(root)) return [];
  if (["svg", "table"].includes(tagOf(root))) return blockNodes(root);
  const nodes = [];
  const pre = root.classList.contains("teacher-comment-body");
  const eachOnItsLine = root.classList.contains("warnings");
  const isLabel = LABELS.some((name) => root.classList.contains(name));
  let line = [];
  const flush = () => {
    const text = joinRuns(line);
    if (text.length) nodes.push({ text, margin: [0, 0, 0, 3], ...(isLabel && { bold: true }) });
    line = [];
  };
  for (const child of children(root)) {
    if (!isInline(child)) {
      flush();
      nodes.push(...blockNodes(child));
      continue;
    }
    line.push(...textRuns(child, {}, pre));
    if (eachOnItsLine) flush();
  }
  flush();
  return nodes;
}

export function downloadPdf(button, build, fileName) {
  return whileDisabled(button, async () => {
    const definition = build();
    const pdfMake = await loadPdfMake();
    downloadBlob(await pdfMake.createPdf(definition).getBlob(), fileName);
  });
}
