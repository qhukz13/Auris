import { api } from "../ipc";
import { h, icon } from "../dom";
import { I } from "../icons";
import { thumb } from "../format";
import { watch } from "../store";
import { attempt } from "../toast";
import type { LibrarySection } from "../types";

const LIBRARY: [LibrarySection, string][] = [
  ["liked", "Liked music"],
  ["playlists", "Playlists"],
  ["songs", "Songs"],
  ["albums", "Albums"],
  ["artists", "Artists"],
  ["history", "History"],
];

export function sidebar(): HTMLElement {
  const libNav = h("nav", { class: "nav" }, h("div", { class: "nav-label", text: "Library" }),
    LIBRARY.map(([id, label]) => h("a", { class: "nav-link", href: `#/library/${id}`, text: label })));
  const account = h("div", { class: "account" });
  const el = h("aside", { class: "sidebar" },
    h("div", { class: "brand", text: "Auris" }),
    h("nav", { class: "nav" },
      h("a", { class: "nav-link", href: "#/home" }, icon(I.home), "Home"),
      h("a", { class: "nav-link", href: "#/explore" }, icon(I.explore), "Explore"),
    ),
    libNav,
    account,
  );
  watch(["session"], ({ session }) => {
    libNav.hidden = session.status !== "signedIn";
    if (session.status === "signedIn") {
      const a = session.account;
      const photo = thumb(a?.photo, 32);
      account.replaceChildren(
        photo ? h("img", { class: "avatar", src: photo, alt: "" }) : "",
        h("div", { class: "account-text" },
          h("div", { text: a?.name ?? "Signed in" }),
          a ? h("div", { class: "muted small", text: a.premium ? "Premium" : "No Premium" }) : null,
        ),
        h("button", { class: "btn small", text: "Sign out", onclick: () => confirm("Sign out of YouTube Music?") && attempt(api.signOut()) }),
      );
    } else {
      account.replaceChildren(
        session.status === "expired" ? h("div", { class: "muted small", text: "Your session expired." }) : "",
        h("button", {
          class: "btn primary", disabled: session.status === "signingIn",
          text: session.status === "signingIn" ? "Signing in…" : "Sign in",
          onclick: () => attempt(api.signIn()),
        }),
      );
    }
  });
  return el;
}
