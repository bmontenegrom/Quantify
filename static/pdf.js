import { downloadBlob, whileDisabled } from "./lib.js";

const VENDOR = new URL("./vendor/pdfmake/", import.meta.url);
const TEXT = 3;
const ELEMENT = 1;
const SKIPPED = new Set(["button", "datalist", "script", "style", "template"]);
const FIELDS = new Set(["input", "select", "textarea"]);
const SILENT_INPUTS = new Set(["button", "file", "hidden", "image", "password", "reset", "submit"]);
const INLINE = new Set(["a", "abbr", "b", "br", "code", "em", "i", "label", "mark", "s", "small", "span", "strong", "sub", "sup", "time", "u"]);
const TITLES = new Set(["h2", "h3", "h4"]);
const LABELS = ["metric-label", "teacher-comment-head"];
const BREAK = "\u0000";
const GLYPHS = {
  "✓": "√", "✔": "√", "✗": "×", "✘": "×", "✕": "×", "★": "*", "☆": "*",
  "←": "<-", "→": "->", "↔": "<->", "⇐": "<=", "⇒": "=>", "⇔": "<=>", "↑": "^", "↓": "v",
  "≪": "<<", "≫": ">>", "≃": "≈", "≅": "≈", "∓": "-/+", "⋅": "·", "∙": "·", "∘": "°", "℃": "°C", "℧": "Ω⁻¹",
  "∇": "grad ", "‴": "′′′", "ⁱ": "^i", "ϕ": "φ", "ϵ": "ε", "⅓": "1/3", "⟨": "<", "⟩": ">", "\u202f": "\u00a0",
  "ȳ": "y", "ẋ": "x", "ẏ": "y", "\u0302": "", "\u0304": "", "\u0305": "", "\u0307": "", "\u20d7": "",
};
const SUBSCRIPTS = {
  "ₐ": "a", "ₑ": "e", "ₒ": "o", "ₓ": "x", "ₔ": "ə", "ₕ": "h", "ₖ": "k", "ₗ": "l", "ₘ": "m", "ₙ": "n",
  "ₚ": "p", "ₛ": "s", "ₜ": "t", "ᵢ": "i", "ⱼ": "j", "ᵣ": "r", "ᵤ": "u", "ᵥ": "v",
};
const GLYPH_PATTERN = new RegExp(`[${Object.keys(GLYPHS).join("")}]`, "gu");
const SUBSCRIPT_PATTERN = new RegExp(`[${Object.keys(SUBSCRIPTS).join("")}]+`, "gu");
const PAGE = { portrait: 595.28, landscape: 841.89 };
const MARGINS = [40, 52, 40, 48];
const TABLE_STEPS = [[9, 8], [8, 5], [7, 3], [6, 2]];
const CHAR_WIDTH = 0.6;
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

export function pdfText(value) {
  return String(value ?? "")
    .normalize("NFC")
    .replace(SUBSCRIPT_PATTERN, (letters) => `_${[...letters].map((letter) => SUBSCRIPTS[letter]).join("")}`)
    .replace(GLYPH_PATTERN, (glyph) => GLYPHS[glyph]);
}

const plainText = (text) => (Array.isArray(text) ? text.map((run) => run.text ?? run).join("") : String(text ?? ""));

function columnSizes(body, columns) {
  const longest = (parts) => Math.max(0, ...parts.map((part) => part.length));
  return Array.from({ length: columns }, (_, c) => {
    const size = { word: 1, line: 1 };
    for (const row of body) {
      const text = plainText(row[c]?.text ?? row[c]);
      const span = row[c]?.colSpan ?? 1;
      size.word = Math.max(size.word, longest(text.split(/\s+/)) / span);
      size.line = Math.max(size.line, longest(text.split("\n")) / span);
    }
    return size;
  });
}

function fitTable(node, usable) {
  const { widths, body, headerRows } = node.table;
  const columns = widths.length;
  const sizes = columnSizes(body, columns);
  const total = (key) => sizes.reduce((sum, size) => sum + size[key], 0);
  const room = ([fontSize, padding]) => (usable - 2 * padding * (columns - 1)) / (fontSize * CHAR_WIDTH);
  if (total("line") <= room(TABLE_STEPS[0])) return node;
  const step = TABLE_STEPS.find((candidate) => total("word") <= room(candidate)) ?? TABLE_STEPS.at(-1);
  const [fontSize, padding] = step;
  const available = Math.max(columns, room(step));
  const words = total("word");
  const spare = available - words;
  const slack = total("line") - words;
  const chars = sizes.map(({ word, line }) =>
    spare < 0 ? (word * available) / words : word + (slack ? (spare * (line - word)) / slack : spare / columns),
  );
  return {
    ...node,
    fontSize,
    table: { ...node.table, widths: chars.map((count) => count * fontSize * CHAR_WIDTH) },
    layout: {
      hLineWidth: (i) => (i === 0 || i === body.length ? 0 : i === headerRows ? 2 : 1),
      vLineWidth: () => 0,
      hLineColor: (i) => (i === headerRows ? "black" : "#aaa"),
      paddingLeft: (i) => (i === 0 ? 0 : padding),
      paddingRight: (i) => (i === columns - 1 ? 0 : padding),
    },
  };
}

function uruguayDateTime(date) {
  const [day, time] = new Date(date.getTime() - 3 * 3_600_000).toISOString().split("T");
  return `${day.split("-").reverse().join("/")} ${time.slice(0, 5)}`;
}

export function pdfDocument({ title, header, orientation = "portrait", content, now = new Date() }) {
  const band = (left, right, margin) => ({
    columns: [{ text: pdfText(left), width: "*" }, { text: right, width: "auto", alignment: "right" }],
    columnGap: 12,
    margin,
    fontSize: 8,
    color: "#5f6b7e",
  });
  const usable = PAGE[orientation] - MARGINS[0] - MARGINS[2];
  const generated = `Generado ${uruguayDateTime(now)}`;
  return {
    pageSize: "A4",
    pageOrientation: orientation,
    pageMargins: MARGINS,
    info: { title: pdfText(title) },
    defaultStyle: { font: "Roboto", fontSize: 9 },
    styles: {
      h2: { fontSize: 15, bold: true, margin: [0, 4, 0, 6] },
      h3: { fontSize: 12, bold: true, margin: [0, 8, 0, 4] },
      h4: { fontSize: 10, bold: true, margin: [0, 6, 0, 3] },
    },
    header: () => band(header, "Quantify", [40, 24, 40, 0]),
    footer: (page, pages) => band(generated, `Página ${page} de ${pages}`, [40, 16, 40, 0]),
    content: content.map((node) => (node.table?.widths.every((width) => width === "auto") ? fitTable(node, usable) : node)),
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
  return SKIPPED.has(tagOf(node)) || node.hasAttribute("hidden") || node.hasAttribute("data-pdf-skip") || node.classList.contains("hidden") || displayOf(node) === "none";
}

function displayOf(node) {
  return (typeof getComputedStyle === "function" ? getComputedStyle(node).display : node.style?.display) ?? "";
}

function fieldText(node) {
  const tag = tagOf(node);
  if (tag === "select") return [...node.selectedOptions].map((option) => option.textContent.trim()).join(", ");
  if (tag === "textarea") return node.value;
  const type = (node.getAttribute("type") ?? "text").toLowerCase();
  if (SILENT_INPUTS.has(type)) return "";
  if (type === "checkbox" || type === "radio") return node.checked ? "√" : "";
  return type === "number" ? node.value.replace(".", ",") : node.value;
}

const isInline = (node) => node.nodeType === TEXT || FIELDS.has(tagOf(node)) || (INLINE.has(tagOf(node)) && children(node).every(isInline));

function textRuns(node, style = {}, pre = false) {
  if (node.nodeType === TEXT) {
    const text = pre ? node.textContent : node.textContent.replace(/\s+/g, " ");
    return [{ text: pdfText(text), ...style }];
  }
  const tag = tagOf(node);
  if (tag === "br") return [{ text: "\n" }];
  if (FIELDS.has(tag)) return [{ text: ` ${pdfText(fieldText(node))} `, ...style }];
  if (tag === "svg") return [];
  const own = tag === "sub" || tag === "sup" ? { [tag]: true } : style;
  const keep = pre || node.classList.contains("teacher-comment-body");
  const runs = children(node).flatMap((child) => textRuns(child, own, keep));
  const inline = tag === "td" || tag === "th" || (INLINE.has(tag) && !/^(block|flex|grid|list-item)$/.test(displayOf(node)));
  return inline ? runs : [{ text: BREAK }, ...runs, { text: BREAK }];
}

function joinRuns(runs) {
  const merged = [];
  for (const run of runs) {
    const last = merged.at(-1);
    if (last && last.sub === run.sub && last.sup === run.sup) last.text += run.text;
    else merged.push({ ...run });
  }
  for (const run of merged) run.text = run.text.replace(/ {2,}/g, " ").replace(/[ \u0000]*\u0000[ \u0000]*/g, "\n").replace(/ *\n */g, "\n");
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
      for (const child of target.childNodes) if (child.nodeType === TEXT) child.textContent = pdfText(child.textContent);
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
