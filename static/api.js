import { downloadBlob, dispositionFilename } from "./lib.js";

let csrfToken = null;

export function setCsrfToken(token) {
  csrfToken = token ?? null;
}

export async function send(url, options) {
  try {
    return await fetch(url, options);
  } catch {
    throw new Error("No se pudo conectar con el servidor. Revisá tu conexión y reintentá.");
  }
}

export async function readJson(response) {
  try {
    return await response.json();
  } catch {
    throw new Error("No se pudo leer la respuesta del servidor. Reintentá.");
  }
}

export async function fetchJson(url, options) {
  const response = await send(url, options);
  if (!response.ok) throw Object.assign(new Error(await errorText(response)), { status: response.status });
  return readJson(response);
}

export function fetchList(path, side) {
  return fetchJson(path, side === "take" ? { headers: { "x-list-as": "student" } } : undefined);
}

const once = new Map();

export function fetchJsonOnce(url) {
  if (!once.has(url)) once.set(url, fetchJson(url).catch(() => null));
  return once.get(url);
}

export async function postJson(url, payload) {
  const headers = { "content-type": "application/json" };
  if (csrfToken) headers["x-csrf-token"] = csrfToken;
  const response = await send(url, {
    method: "POST",
    headers,
    body: JSON.stringify(payload),
  });
  if (!response.ok) throw Object.assign(new Error(await errorText(response)), { status: response.status });
  return readJson(response);
}

export async function putJson(url, payload) {
  const headers = { "content-type": "application/json" };
  if (csrfToken) headers["x-csrf-token"] = csrfToken;
  const response = await send(url, { method: "PUT", headers, body: JSON.stringify(payload) });
  if (!response.ok) throw new Error(await errorText(response));
  return readJson(response);
}

export async function postForm(url, formData) {
  const headers = {};
  if (csrfToken) headers["x-csrf-token"] = csrfToken;
  const response = await send(url, { method: "POST", headers, body: formData });
  if (!response.ok) throw new Error(await errorText(response));
  return readJson(response);
}

export async function deleteJson(url) {
  const headers = {};
  if (csrfToken) headers["x-csrf-token"] = csrfToken;
  const response = await send(url, { method: "DELETE", headers });
  if (!response.ok) throw new Error(await errorText(response));
  return readJson(response);
}

export async function errorText(response) {
  const body = await response.json().catch(() => null);
  if (body?.error) return body.error;
  const { status } = response;
  return status >= 500 || status === 408 || status === 429
    ? `El servidor respondió con un error (${status}). Probá de nuevo.`
    : `El servidor rechazó el pedido (${status}).`;
}

export async function downloadFile(url, filename) {
  const response = await send(url);
  if (!response.ok) throw new Error(await errorText(response));
  downloadBlob(await response.blob(), filename || dispositionFilename(response.headers.get("content-disposition"), url));
}

export function wireFileDownloads(root, onError) {
  root.querySelectorAll("a[data-file-download]").forEach((link) => {
    link.addEventListener("click", (event) => {
      event.preventDefault();
      downloadFile(link.href, link.getAttribute("download")).catch(onError);
    });
  });
}
