import { h } from "../dom";
import { I } from "../icons";
import { go } from "../router";
import { state, set, watch } from "../store";
import {
  applyTheme,
  defaults,
  defaultTheme,
  move,
  palettes,
  prefs,
  redrawShell,
  save,
  sections,
} from "../preferences";
import { art, button, tool, reorder, select } from "../components/controls";
import { toast } from "../toast";

const categories = {
  general: "General",
  appearance: "Appearance",
  layout: "Layout",
  playback: "Playback",
  lyrics: "Lyrics",
  shortcuts: "Shortcuts & keys",
  performance: "Performance",
  advanced: "Advanced",
  about: "About",
};
function line(label: string, ...nodes: Node[]) {
  return h("div", { class: "setting" }, h("strong", { class: "grow", text: label }), ...nodes);
}
function check(label: string, value: boolean, onChange: (v: boolean) => void) {
  const input = h("input", {
    type: "checkbox",
    title: label,
    checked: value,
    attrs: { "aria-label": label },
  });
  input.onchange = () => {
    onChange(input.checked);
    save();
  };
  return input;
}
function apply() {
  save();
  applyTheme();
}
function changeTheme(json: string) {
  const t = JSON.parse(json);
  if (
    !Object.hasOwn(palettes, t.preset) ||
    !["Inter", "system-ui", "monospace", "serif"].includes(t.font) ||
    ![13, 14, 15, 16].includes(t.size) ||
    ![0, 4, 8, 12, 16].includes(t.radius) ||
    ![128, 156, 184, 212].includes(t.art) ||
    ![44, 51, 60].includes(t.row) ||
    typeof t.motion !== "boolean"
  )
    throw Error();
  for (const [k, v] of Object.entries(t.colors))
    if (
      !["primary", "action", "bg", "surface", "tile", "fg", "muted"].includes(k) ||
      typeof v !== "string" ||
      !/^#[0-9a-f]{6}$/i.test(v)
    )
      throw Error();
  const { preset, colors, font, size, radius, row, art, motion } = t;
  prefs.theme = { preset, colors, font, size, radius, row, art, motion };
  apply();
}
function themes() {
  const t = prefs.theme;
  const colors = h("div", { class: "colors" });
  function draw() {
    colors.replaceChildren();
    for (const [k, name] of Object.entries({
      primary: "Emerald / accent",
      action: "Highlight",
      bg: "Background",
      surface: "Surface",
      tile: "Replay cards",
      fg: "Text",
      muted: "Secondary text",
    })) {
      const value = getComputedStyle(document.documentElement)
        .getPropertyValue("--" + k)
        .trim();
      const input = h("input", { type: "color", value, title: name }),
        hex = h("small", { text: value });
      input.oninput = () => {
        hex.textContent = input.value;
        t.colors[k] = input.value;
        applyTheme();
      };
      input.onchange = save;
      colors.append(line(name, hex, input));
    }
  }
  requestAnimationFrame(draw);
  const block = h("div", { class: "stack" });
  const reset = () => {
    prefs.theme = structuredClone(defaultTheme);
    apply();
    block.replaceWith(themes());
  };
  const presets = h(
    "div",
    { class: "flex wrap" },
    Object.entries(palettes).map(([k, v]) => {
      const b = button(k, () => {
        t.preset = k as typeof t.preset;
        t.colors = {};
        apply();
        draw();
      });
      b.prepend(h("span", { class: "swatch", style: "background:" + v[0] + ";border-color:" + v[1] }));
      return b;
    }),
  );
  const controls = h(
    "div",
    null,
    colors,
    line(
      "Typeface",
      select(["Inter", "system-ui", "monospace", "serif"], t.font, "Typeface", (v) => {
        t.font = v;
        apply();
      }),
    ),
  );
  for (const [key, label, values] of [
    ["size", "Text size", [13, 14, 15, 16]],
    ["radius", "Corner radius", [0, 4, 8, 12, 16]],
    ["row", "Track height", [44, 51, 60]],
    ["art", "Artwork size", [128, 156, 184, 212]],
  ] as const)
    controls.append(
      line(
        label,
        select(values.map(String), String(t[key]), label, (v) => {
          t[key] = +v;
          apply();
        }),
      ),
    );
  const transfer = h("textarea", {
    class: "input",
    placeholder: "Paste theme JSON or export and copy it here",
    maxLength: 4096,
  });
  block.append(
    presets,
    h(
      "div",
      { class: "editor" },
      controls,
      h(
        "div",
        { class: "sheet stack preview" },
        h("h2", { text: "Live preview" }),
        state.player.track && art(state.player.track.thumbnails, 192),
        h("span", { class: "btn primary", text: "Primary action" }),
        h("div", { class: "row replay cut", text: state.player.track?.title || "Listen Again" }),
        h("small", { text: "Artist and album" }),
        button("Reset theme", reset),
      ),
    ),
    h("h3", { text: "Theme JSON" }),
    transfer,
    h(
      "div",
      { class: "flex" },
      button("Export", () => {
        transfer.value = JSON.stringify(t, null, 2);
        transfer.select();
      }),
      button("Import", () => {
        try {
          changeTheme(transfer.value);
          block.replaceWith(themes());
        } catch {
          toast("Invalid theme. Paste an Auris theme export.", "error");
        }
      }),
    ),
  );
  return block;
}
function homeOrder() {
  const box = h("div");
  function draw() {
    box.replaceChildren(
      ...prefs.order.map((i, j) => {
        const s = sections[i];
        function shift(from: number, to: number) {
          move(prefs.order, from, to);
          draw();
        }
        const el = line(
          s,
          select(["Auto", "Grid", "Compact", "List"], prefs.modes[i], s + " presentation", (v) => {
            prefs.modes[i] = v;
            save();
          }),
          select(
            ["Auto", "2", "3", "4", "5", "6", "8", "10"],
            String(prefs.limits[i] || "Auto"),
            s + " count",
            (v) => {
              prefs.limits[i] = Number(v) || 0;
              save();
            },
          ),
          tool(I.up, "Move up", () => shift(j, j - 1)),
          tool(I.down, "Move down", () => shift(j, j + 1)),
          check(s, !prefs.hidden.includes(i), (v) => {
            prefs.hidden = v ? prefs.hidden.filter((n) => n !== i) : [...prefs.hidden, i];
          }),
        );
        reorder(el, "home", j, shift);
        return el;
      }),
    );
  }
  draw();
  return box;
}
function bindings() {
  const box = h("div");
  function draw() {
    box.replaceChildren(
      ...["Quick Search", "Find", "Settings", "Queue"].map((label, i) => {
        const b = button(prefs.keys[i], () => {
          b.textContent = "Press keys…";
          b.onkeydown = (e) => {
            e.preventDefault();
            e.stopPropagation();
            if (["Control", "Shift", "Alt", "Meta"].includes(e.key)) return;
            if (e.key !== "Escape") {
              const v =
                (e.ctrlKey ? "Ctrl+" : "") +
                (e.altKey ? "Alt+" : "") +
                (e.shiftKey ? "Shift+" : "") +
                e.key.toLowerCase();
              if ((!e.ctrlKey && !e.altKey) || prefs.keys.includes(v))
                return toast("Choose a unique Ctrl or Alt shortcut");
              prefs.keys[i] = v;
              save();
            }
            b.blur();
          };
          b.onblur = () => {
            b.onkeydown = null;
            b.textContent = prefs.keys[i];
          };
        });
        return line(label, b);
      }),
    );
  }
  draw();
  box.append(
    button("Restore default keys", () => {
      prefs.keys = [...defaults.keys];
      save();
      box.replaceWith(bindings());
    }),
  );
  return box;
}
const sources = ["LRCLIB (LRC)", "LRCLIB", "YouTube Music"];

function trackLyrics(signal: AbortSignal) {
  const box = h("div", { class: "stack" });
  let revision = 0,
    current = "";
  async function draw() {
    const track = state.player.track;
    const token = ++revision;
    const stale = () => signal.aborted || token !== revision;
    current = track?.videoId ?? "";
    if (!track) {
      box.replaceChildren(h("small", { text: "Play a song to adjust its timing or open an LRC file." }));
      return;
    }
    const id = track.videoId;
    const { resolveLyrics, knownFormat, correctionKey, timed, describe } = await import("../lyricsSources");
    if (stale()) return;
    const key = "auris.source." + id,
      local = "auris.lrc." + id;
    const hasFile = !!localStorage.getItem(local);
    const choice = localStorage.getItem(key) || "Auto";
    const source = select(
      ["Auto", ...sources, ...(hasFile ? ["Local LRC"] : [])],
      choice === "Local LRC" && !hasFile ? "Auto" : choice,
      "Song source",
      (value) => {
        if (value === "Auto") localStorage.removeItem(key);
        else localStorage.setItem(key, value);
        draw();
      },
    );
    source.options[0].textContent = hasFile ? "Auto · Local file" : "Use default";
    const file = h("input", { type: "file", accept: ".lrc", hidden: true });
    file.onchange = async () => {
      const f = file.files?.[0];
      file.value = "";
      if (!f || stale()) return;
      try {
        if (f.size > 131072) throw Error();
        const text = await f.text();
        const { lrc } = await import("../timeline");
        if (stale()) return;
        lrc(text);
        localStorage.setItem(local, text);
        localStorage.setItem(key, "Local LRC");
        draw();
      } catch {
        toast("Could not save this file. Choose a valid timed LRC up to 128 KiB.", "error");
      }
    };
    const actions = line(
      "Local file",
      file,
      button("Open LRC", () => file.click()),
    );
    if (hasFile)
      actions.append(
        button("Remove file", () => {
          localStorage.removeItem(local);
          if (choice === "Local LRC") localStorage.removeItem(key);
          draw();
        }),
      );
    const status = h("small", { text: "Checking lyrics…" });
    const timing = h("div");
    box.replaceChildren(
      h("h3", { class: "cut", text: track.title }),
      line("Song source", source),
      status,
      timing,
      actions,
    );
    const { data, failed } = await resolveLyrics(id, stale);
    if (stale()) return;
    for (const option of Array.from(source.options)) {
      const format = knownFormat(id, option.value);
      if (format) option.textContent = option.value + " · " + format;
    }
    if (!data) {
      status.textContent = failed ? "Lookup failed" : "No lyrics from this source";
      return;
    }
    status.textContent = data.provider + " · " + describe(data, track).format;
    if (!timed(data)) return;
    const offsetKey = correctionKey(id, data);
    let delay = Number(localStorage.getItem(offsetKey)) || 0;
    const reset = button("", () => adjust(0));
    reset.title = "Reset timing";
    function display() {
      reset.textContent = (delay > 0 ? "+" : "") + delay + " ms";
    }
    function adjust(value: number) {
      delay = Math.max(-10000, Math.min(10000, value));
      localStorage.setItem(offsetKey, String(delay));
      display();
    }
    display();
    timing.append(
      line(
        "Timing",
        button("−100 ms", () => adjust(delay - 100)),
        reset,
        button("+100 ms", () => adjust(delay + 100)),
      ),
      h("small", { text: "Minus shows lyrics earlier. Plus shows them later. Click the value to reset." }),
    );
  }
  if (!signal.aborted) {
    const stop = watch(["player"], () => {
      if (!revision || current !== (state.player.track?.videoId ?? "")) draw();
    });
    signal.addEventListener("abort", stop, { once: true });
  }
  return { box, draw };
}
export function settings(category = "general", signal: AbortSignal) {
  const key = Object.hasOwn(categories, category) ? (category as keyof typeof categories) : "general";
  const pane = h("div", { class: "stack" }, h("h2", { text: categories[key] }));
  function toggle(name: string, k: "compact" | "queue" | "stream") {
    return line(
      name,
      check(name, prefs[k], (v) => {
        prefs[k] = v;
        if (k === "queue") set("queueOpen", v);
        redrawShell();
        applyTheme();
      }),
    );
  }
  switch (key) {
    case "general":
      pane.append(
        line(
          "Account",
          button(state.session.account?.name || "Manage sign-in", () => go("/account")),
        ),
        h("p", { text: "Closing the window keeps Auris running in the tray. Use the tray menu to quit." }),
      );
      break;
    case "appearance":
      pane.append(themes());
      break;
    case "lyrics": {
      const song = trackLyrics(signal);
      pane.append(
        h("h3", { text: "Now Playing" }),
        line(
          "Default source",
          select(sources, prefs.lyricsFirst, "Default source", (v) => {
            prefs.lyricsFirst = v;
            song.draw();
            save();
          }),
        ),
        line(
          "Default view",
          select(["Synced", "Lyrics focus", "Minimal"], prefs.lyricsLayout, "Default view", (v) => {
            prefs.lyricsLayout = v;
            save();
          }),
        ),
        line(
          "Lyrics size",
          select(["Standard", "Large"], prefs.lyricsSize, "Lyrics size", (v) => {
            prefs.lyricsSize = v;
            save();
          }),
        ),
        line(
          "Enhanced lyrics effects",
          check("Enhanced lyrics effects", prefs.lyricsEffects, (v) => {
            prefs.lyricsEffects = v;
            save();
          }),
        ),
        h("small", { text: "Turn off for lower resource use. Untimed songs display plain lyrics." }),
        h("small", {
          text: "LRCLIB receives the song title and first artist. Auto falls back to another source when timing is missing.",
        }),
        song.box,
      );
      break;
    }
    case "layout":
      pane.append(toggle("Compact sidebar", "compact"), toggle("Show Now Playing", "queue"));
      for (const k of ["left", "right"] as const) {
        const name = k === "left" ? "Sidebar width" : "Queue width";
        pane.append(
          line(
            name,
            select(
              [...new Set([...(k === "left" ? [196, 212, 232, 256] : [280, 312, 340, 380]), prefs[k]])]
                .sort()
                .map(String),
              String(prefs[k]),
              name,
              (v) => {
                prefs[k] = +v;
                redrawShell();
                save();
              },
            ),
          ),
        );
      }
      pane.append(
        h("h3", { text: "Home" }),
        h("small", { text: "Drag to reorder. Choose layout, number of items and visibility." }),
        homeOrder(),
        button("Restore Home defaults", () => {
          prefs.order = [...defaults.order];
          prefs.hidden = [];
          prefs.modes = [...defaults.modes];
          prefs.limits = [...defaults.limits];
          save();
          pane.querySelector("[draggable]")?.parentElement?.replaceWith(homeOrder());
        }),
      );
      break;
    case "playback":
      pane.append(
        toggle("Show stream details in player", "stream"),
        h("p", {
          text: "Queue, position, repeat and volume are restored by Auris. Quality is managed automatically.",
        }),
      );
      break;
    case "shortcuts":
      pane.append(
        button("Manage personal shortcuts", () => go("/shortcuts")),
        bindings(),
        h("small", { text: "System media keys are managed by your desktop." }),
      );
      break;
    case "performance":
      pane.append(
        line(
          "Short transitions",
          check("Short transitions", prefs.theme.motion, (v) => {
            prefs.theme.motion = v;
            applyTheme();
          }),
        ),
        h("p", { text: "Reduced motion follows your desktop. Artwork loads on demand." }),
      );
      break;
    case "advanced":
      pane.append(
        button("Theme import and export", () => go("/settings/appearance")),
        button("Reset local preferences", () => {
          if (!confirm("Reset layout, themes, shortcuts and local search history?")) return;
          Object.assign(prefs, structuredClone(defaults));
          apply();
          redrawShell();
          set("queueOpen", prefs.queue);
          go("/settings");
        }),
      );
      break;
    case "about":
      pane.append(
        h("h3", { text: "Auris 0.2.0" }),
        h("p", { text: "Personal music player for Linux · WebKitGTK and GStreamer" }),
        h("small", { text: "Inter © The Inter Project Authors · SIL Open Font License 1.1" }),
      );
      break;
  }
  return h(
    "div",
    { class: "stack" },
    h("h1", { text: "Settings" }),
    h(
      "div",
      { class: "settings" },
      h(
        "nav",
        { class: "nav" },
        Object.entries(categories).map(([k, n]) =>
          h("a", { class: "nav-link" + (k === key ? " selected" : ""), href: "#/settings/" + k, text: n }),
        ),
      ),
      pane,
    ),
  );
}
