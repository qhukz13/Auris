// Hash routes:
//   #/home  #/explore  #/library/<section>  #/search?q=..&p=..  #/browse/<id>?p=..
export interface Route {
  name:
    | "account"
    | "settings"
    | "shortcuts"
    | "queue"
    | "now"
    | "home"
    | "explore"
    | "library"
    | "search"
    | "browse";
  arg?: string;
  query: URLSearchParams;
}

export function current(): Route {
  const raw = location.hash.replace(/^#\/?/, "") || "home";
  const [path, qs] = raw.split("?", 2);
  const [name, ...rest] = path.split("/");
  const known = [
    "settings",
    "shortcuts",
    "queue",
    "now",
    "account",
    "home",
    "explore",
    "library",
    "search",
    "browse",
  ];
  return {
    name: (known.includes(name) ? name : "home") as Route["name"],
    arg: rest.length ? decodeURIComponent(rest.join("/")) : undefined,
    query: new URLSearchParams(qs ?? ""),
  };
}

export function go(path: string) {
  if (location.hash !== "#" + path) location.hash = path;
}

export function browsePath(id: string, params?: string): string {
  return `/browse/${encodeURIComponent(id)}${params ? "?p=" + encodeURIComponent(params) : ""}`;
}

export function searchPath(q: string, params?: string): string {
  return `/search?q=${encodeURIComponent(q)}${params ? "&p=" + encodeURIComponent(params) : ""}`;
}
