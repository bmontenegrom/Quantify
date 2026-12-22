import { downloadBlob, formatDate, whileDisabled } from "./lib.js";

const VENDOR = new URL("./vendor/", import.meta.url);
const FONT = "DejaVuSans";
const FACES = {
  normal: "DejaVuSans.ttf",
  bold: "DejaVuSans-Bold.ttf",
  italics: "DejaVuSans.ttf",
  bolditalics: "DejaVuSans-Bold.ttf",
};
const TEXT = 3;
const ELEMENT = 1;
const SKIPPED = new Set(["datalist", "script", "style", "template"]);
const FIELDS = new Set(["input", "select", "textarea"]);
const SILENT_INPUTS = new Set(["button", "file", "hidden", "image", "password", "reset", "submit"]);
const INLINE = new Set(["a", "abbr", "b", "br", "button", "code", "em", "i", "label", "mark", "s", "small", "span", "strong", "sub", "sup", "time", "u"]);
const TITLES = new Set(["h2", "h3", "h4"]);
const LABELS = ["metric-label", "teacher-comment-head"];
const BREAK = "\u0000";
const GLYPHS = { "✅": "✓", "❌": "✗", "⭐": "★" };
// ponytail: el SVG de pdfmake no dibuja glifos de ancho cero; se centra el signo suelto (0,5 em) sobre una letra de 0,59 em (x, v)
const SPACING_MARKS = { "\u0302": "ˆ", "\u0304": "¯", "\u0305": "¯", "\u0307": "˙" };
const PAGE = { portrait: 595.28, landscape: 841.89 };
const MARGINS = [40, 52, 40, 48];
const TABLE_STEPS = [[9, 8], [8, 5], [7, 3], [6, 2]];
const CHAR_WIDTH = 0.68;
// ponytail: «auto» solo si entra aun con el glifo más ancho de DejaVu Sans Bold (~1,1 em); si no, anchos fijos que suman la hoja y pdfmake corta las líneas
const WIDEST_CHAR = 1.1;
const SVG_STYLES = ["fill", "stroke", "stroke-width", "stroke-dasharray", "opacity", "font-size", "text-anchor"];

let loading = null;
const pending = new Map();

function once(key, load) {
  if (!pending.has(key)) pending.set(key, load().catch((error) => {
    pending.delete(key);
    throw error;
  }));
  return pending.get(key);
}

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

async function loadFont(file) {
  const response = await fetch(new URL(`fonts/${file}`, VENDOR));
  if (!response.ok) throw new Error(file);
  return [file, { data: new Uint8Array(await response.arrayBuffer()) }];
}

async function loadScripts() {
  const [fonts] = await Promise.all([
    Promise.all([...new Set(Object.values(FACES))].map((file) => once(file, () => loadFont(file)))),
    window.pdfMake ?? once("pdfmake", () => loadScript("pdfmake/pdfmake.min.js")),
  ]);
  window.pdfMake.addVirtualFileSystem(Object.fromEntries(fonts));
  window.pdfMake.setFonts({ [FONT]: FACES });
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
  return String(value ?? "").normalize("NFC").replace(/[✅❌⭐]/gu, (glyph) => GLYPHS[glyph]);
}

const plainText = (text) => (Array.isArray(text) ? text.map((run) => run.text ?? run).join("") : String(text ?? ""));

function columnSizes(body, columns) {
  const longest = (parts) => Math.max(0, ...parts.map((part) => part.length));
  const sizes = Array.from({ length: columns }, () => ({ word: 1, line: 1 }));
  for (const row of body) {
    row.forEach((cell, c) => {
      const text = plainText(cell?.text ?? cell);
      const span = cell?.colSpan ?? 1;
      for (const size of sizes.slice(c, c + span)) {
        size.word = Math.max(size.word, longest(text.split(/\s+/)) / span);
        size.line = Math.max(size.line, longest(text.split("\n")) / span);
      }
    });
  }
  return sizes;
}

function fitTable(node, usable) {
  const { widths, body, headerRows } = node.table;
  const columns = widths.length;
  const sizes = columnSizes(body, columns);
  const total = (key) => sizes.reduce((sum, size) => sum + size[key], 0);
  const room = ([fontSize, padding], charWidth = CHAR_WIDTH) => (usable - 2 * padding * (columns - 1)) / (fontSize * charWidth);
  if (total("line") <= room(TABLE_STEPS[0], WIDEST_CHAR)) return node;
  const step = TABLE_STEPS.find((candidate) => total("word") <= room(candidate)) ?? TABLE_STEPS.at(-1);
  const [fontSize, padding] = step;
  const available = room(step);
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

export function pdfDocument({ title, header, orientation = "portrait", content, now = new Date() }) {
  const band = (left, right, margin) => ({
    columns: [{ text: pdfText(left), width: "*" }, { text: right, width: "auto", alignment: "right" }],
    columnGap: 12,
    margin,
    fontSize: 8,
    color: "#5f6b7e",
  });
  const usable = PAGE[orientation] - MARGINS[0] - MARGINS[2];
  const generated = `Generado ${formatDate(now)}`;
  return {
    pageSize: "A4",
    pageOrientation: orientation,
    pageMargins: MARGINS,
    info: { title: pdfText(title) },
    pageBreakBefore: (node, { getFollowingNodesOnPage }) => TITLES.has(node.style) && !getFollowingNodesOnPage().length,
    defaultStyle: { font: FONT, fontSize: 9 },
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

export function insertAfterTitle(content, node) {
  const title = content.findIndex((item) => TITLES.has(item.style));
  if (title < 0) throw new Error("el documento no tiene título");
  return [...content.slice(0, title + 1), node, ...content.slice(title + 1)];
}

export function pdfFileName(...parts) {
  const name = parts.map((part) => String(part ?? "").trim()).filter(Boolean).join("-");
  return `${name.replace(/[<>:"/\\|?*\u0000-\u001f\u007f]/g, "-")}.pdf`;
}

const tagOf = (node) => (node.nodeType === ELEMENT ? node.tagName.toLowerCase() : "");
const isCell = (node) => ["td", "th"].includes(tagOf(node));
const children = (node, withButtons = false) =>
  [...(node.childNodes ?? [])].filter((child) => !isSkipped(child) && (withButtons || tagOf(child) !== "button"));

function isSkipped(node) {
  if (node.nodeType === TEXT) return false;
  if (node.nodeType !== ELEMENT) return true;
  return SKIPPED.has(tagOf(node)) || node.hasAttribute("hidden") || node.hasAttribute("data-pdf-skip") || node.classList.contains("hidden") || displayOf(node) === "none" || ["hidden", "collapse"].includes(styleOf(node, "visibility"));
}

function styleOf(node, name) {
  return (typeof getComputedStyle === "function" ? getComputedStyle(node) : node.style)?.[name] ?? "";
}

const displayOf = (node) => styleOf(node, "display");

function fieldText(node) {
  const tag = tagOf(node);
  if (tag === "select") {
    const options = [...node.options];
    const stored = options.filter((option) => option.defaultSelected);
    return (stored.length || node.multiple ? stored : options.slice(0, 1)).map((option) => option.textContent.trim()).join(", ");
  }
  if (tag === "textarea") return node.defaultValue;
  const type = (node.getAttribute("type") ?? "text").toLowerCase();
  if (SILENT_INPUTS.has(type)) return "";
  if (type === "checkbox" || type === "radio") return node.defaultChecked ? "☑" : "☐";
  const value = node.defaultValue;
  if (type === "date" || type === "datetime-local") {
    const [day, time] = value.split("T");
    return [day.split("-").reverse().join("/"), time?.slice(0, 5)].filter(Boolean).join(" ");
  }
  return type === "number" ? value.replace(".", ",") : value;
}

const isInline = (node) => node.nodeType === TEXT || FIELDS.has(tagOf(node)) || (INLINE.has(tagOf(node)) && children(node).every(isInline));

function spacedRun(text, whiteSpace, style) {
  const clean = pdfText(text).replace(/\r\n?/g, "\n");
  if (whiteSpace === "pre-line") return { text: clean.replace(/[ \t\f]+/g, " "), ...style };
  if (!/^(pre|pre-wrap|break-spaces)$/.test(whiteSpace)) return { text: clean.replace(/[ \t\n\f]+/g, " "), ...style };
  const kept = clean.replaceAll("\t", "    ");
  return { text: kept, ...style, ...(/(^|\n) | {2}/.test(kept) && { preserveLeadingSpaces: true }) };
}

function textRuns(node, { style = {}, whiteSpace = "", inCell = false } = {}) {
  if (node.nodeType === TEXT) return [spacedRun(node.textContent, whiteSpace, style)];
  const tag = tagOf(node);
  if (tag === "br") return [{ text: "\n" }];
  if (FIELDS.has(tag)) return [{ text: " " }, spacedRun(fieldText(node), tag === "textarea" ? "pre-wrap" : "", style), { text: " " }];
  if (tag === "svg") return [];
  const context = {
    style: tag === "sub" || tag === "sup" ? { [tag]: true } : style,
    whiteSpace: styleOf(node, "whiteSpace") || whiteSpace,
    inCell: inCell || isCell(node),
  };
  const inside = children(node, context.inCell).filter((child) => tag !== "button" || child.nodeType === TEXT || child.getAttribute("aria-hidden") !== "true");
  const firstCell = inside.find(isCell);
  const runs = inside.flatMap((child) => {
    const separator = tag === "tr" && isCell(child) && child !== firstCell ? [{ text: " | " }] : [];
    return [...separator, ...textRuns(child, context)];
  });
  const inline = isCell(node) || (INLINE.has(tag) && !/^(block|flex|grid|list-item)$/.test(displayOf(node)));
  return inline ? runs : [{ text: BREAK }, ...runs, { text: BREAK }];
}

function joinRuns(runs) {
  const merged = [];
  for (const run of runs) {
    const last = merged.at(-1);
    if (last && ["sub", "sup", "preserveLeadingSpaces"].every((key) => last[key] === run[key])) last.text += run.text;
    else merged.push({ ...run });
  }
  for (const run of merged.filter((item) => !item.preserveLeadingSpaces)) {
    run.text = run.text.replace(/ {2,}/g, " ").replace(/[ \u0000]*\u0000[ \u0000]*/g, "\n").replace(/ *\n */g, "\n");
  }
  const blank = (run) => run && !run.preserveLeadingSpaces && !run.text.trim();
  while (blank(merged[0])) merged.shift();
  while (blank(merged.at(-1))) merged.pop();
  if (merged.length) {
    const [first, last] = [merged[0], merged.at(-1)];
    if (!first.preserveLeadingSpaces) first.text = first.text.trimStart();
    last.text = last.text.trimEnd();
  }
  const filled = merged.filter((run) => run.text);
  return filled.some((run) => run.sub || run.sup || run.preserveLeadingSpaces) ? filled : (filled[0]?.text ?? "");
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
    for (const cell of children(row).filter(isCell)) {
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

export function svgLabel(text, fontSize) {
  let afterMark = false;
  let marked = false;
  const chars = [...pdfText(text)].map((char) => {
    const mark = SPACING_MARKS[char];
    const shift = mark ? -0.546 : afterMark ? 0.046 : 0;
    afterMark = Boolean(mark);
    marked ||= afterMark;
    return { char: mark ?? char, dx: (shift * fontSize).toFixed(2) };
  });
  return { text: chars.map(({ char }) => char).join(""), dx: marked ? chars.map(({ dx }) => dx).join(" ") : null };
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
      if (target.tagName.toLowerCase() === "text") {
        const { text, dx } = svgLabel(target.textContent, parseFloat(computed.fontSize));
        target.setAttribute("font-family", FONT);
        target.textContent = text;
        if (dx) target.setAttribute("dx", dx);
      }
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
  return treeNodes(node);
}

export function domToPdf(root) {
  if (root.isConnected === false || root.checkVisibility?.() === false) {
    throw new Error("domToPdf necesita un elemento visible en la página");
  }
  return treeNodes(root);
}

function treeNodes(root) {
  if (isSkipped(root)) return [];
  if (["svg", "table"].includes(tagOf(root))) return blockNodes(root);
  const nodes = [];
  const whiteSpace = styleOf(root, "whiteSpace");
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
    line.push(...textRuns(child, { whiteSpace }));
    if (eachOnItsLine) flush();
  }
  flush();
  return nodes;
}

async function generating(task) {
  try {
    return await task();
  } catch (error) {
    console.error(error);
    throw new Error("No se pudo generar el PDF.");
  }
}

export function downloadPdf(button, build, fileName) {
  return whileDisabled(button, async () => {
    const definition = await generating(build);
    const pdfMake = await loadPdfMake();
    downloadBlob(await generating(() => pdfMake.createPdf(definition).getBlob()), fileName);
  });
}
