let region = null;

function getRegion() {
  if (region && document.body.contains(region)) return region;
  region = document.createElement("div");
  region.className = "toast-region";
  region.setAttribute("role", "status");
  region.setAttribute("aria-live", "polite");
  document.body.appendChild(region);
  return region;
}

export const showError = (error) => showToast(error?.message || "Ocurrió un error inesperado.", "error");

export const viewActive = (view) => document.querySelector(`#${view}-view`).classList.contains("active");

const onScreen = (view, message) =>
  [...document.querySelectorAll(`#${view}-view *`)].some((el) => !el.childElementCount && el.textContent.trim() === message.trim() && el.checkVisibility());

export function toastIfAway(view, message) {
  if (!onScreen(view, message)) showToast(message, "error");
}

export const RELOAD_FAILED = "Se guardó, pero no se pudieron actualizar los datos. Recargá la página.";

export async function afterSaving(reload) {
  try {
    await reload;
  } catch {
    throw new Error(RELOAD_FAILED);
  }
}

export function trackPage(view, render) {
  let visit = 0;
  return {
    changeVisit() {
      visit += 1;
    },
    startAction(setStatus) {
      const started = visit;
      let saved = false;
      return {
        succeeded(message) {
          saved = true;
          if (started !== visit) return false;
          setStatus(message);
          return true;
        },
        failed(error) {
          const message = saved ? RELOAD_FAILED : error.message;
          const left = started !== visit;
          if (left || !viewActive(view)) showError({ message });
          if (left) return false;
          setStatus(message);
          render();
          return true;
        },
      };
    },
  };
}

export function showToast(message, kind = "info", duration = 4000) {
  const el = document.createElement("div");
  el.className = "toast";
  el.dataset.kind = kind;
  el.innerHTML = `<span></span><button type="button" class="toast-close" aria-label="Cerrar">✕</button>`;
  el.querySelector("span").textContent = message;

  const dismiss = () => {
    el.classList.remove("toast-visible");
    el.addEventListener("transitionend", () => el.remove(), { once: true });
    setTimeout(() => el.remove(), 300);
  };
  el.querySelector(".toast-close").addEventListener("click", dismiss);

  getRegion().appendChild(el);
  requestAnimationFrame(() => el.classList.add("toast-visible"));
  setTimeout(dismiss, duration);
}
