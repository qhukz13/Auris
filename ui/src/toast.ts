import { h } from "./dom";
import type { CmdError } from "./types";

let host: HTMLElement | null = null;

export function toast(message: string, kind: "info" | "error" = "info") {
  host ??= document.body.appendChild(
    h("div", { class: "toasts", attrs: { role: "status", "aria-live": "polite" } }),
  );
  const t = h("div", { class: `toast toast-${kind}`, text: message });
  const dialog = document.querySelector("dialog[open]");
  (dialog && kind === "error" ? dialog : host).appendChild(t);
  setTimeout(() => t.remove(), kind === "error" ? 6000 : 3000);
}

/** Show a failed ipc call to the user. */
export function showError(e: unknown) {
  const err = e as Partial<CmdError>;
  const msg =
    err?.kind === "sessionExpired"
      ? "Please sign in to YouTube Music."
      : err?.kind === "network"
        ? "Network problem — check your connection."
        : err?.kind === "premiumRequired"
          ? "Playback needs a YouTube Music Premium account."
          : (err?.message ?? String(e));
  toast(msg, "error");
}

/** Run an ipc call, reporting failures. */
export async function attempt<T>(p: Promise<T>, ok?: string): Promise<T | undefined> {
  try {
    const v = await p;
    if (ok) toast(ok);
    return v;
  } catch (e) {
    showError(e);
    return undefined;
  }
}
