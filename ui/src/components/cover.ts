// Fixed vector scenes. Only a numeric seed influences the markup, never user text.
const inks = [
  ["#102d2c", "#1a7160", "#69c69e", "#f0e5be"],
  ["#251e39", "#634774", "#c68293", "#ffe4bb"],
  ["#362128", "#914337", "#e08a56", "#ffedb9"],
  ["#112638", "#315e80", "#71aeb6", "#f4dba2"],
  ["#242434", "#494988", "#a29ad3", "#faf1dc"],
  ["#1d302d", "#617945", "#c3ae62", "#fff2cc"],
];

export function playlistCover(title: string, cls: string) {
  let n = 5381;
  for (const c of title) n = (Math.imul(n, 33) ^ c.codePointAt(0)!) >>> 0;
  const [night, shade, mid, light] = inks[(n >>> 12) % inks.length];
  const repeat = (count: number, draw: (i: number) => string) =>
    Array.from({ length: count }, (_, i) => draw(i)).join("");
  const disk = (x: number, y: number, r: number, color: string) =>
    `<circle cx="${x}" cy="${y}" r="${r}" fill="${color}"/>`;
  const hill = (d: string, color: string) => `<path fill="${color}" d="M0 200V${d}V200Z"/>`;
  let scene: string;
  if (/liked music|liked songs/i.test(title)) {
    scene = repeat(
      9,
      (i) =>
        `<path transform="translate(100 98) scale(${0.23 + i * 0.18})" d="M0 52L-49 4C-81-32-30-71 0-35C30-71 81-32 49 4Z" fill="none" stroke="#52cba4" stroke-width="4" opacity="${1 - i * 0.1}"/>`,
    );
  } else
    switch ((n >>> 8) % 4) {
      case 0:
        scene =
          disk(90 + (n % 58), 60 + ((n >>> 5) % 28), 36 + ((n >>> 6) % 13), light) +
          hill("116L70 68L136 126L200 82", mid) +
          hill("98L86 146L180 92L200 104", shade) +
          hill("175L72 130L162 161L200 150", night);
        break;
      case 1:
        scene =
          disk(100, 100, 81, shade) +
          repeat(
            13,
            (i) =>
              `<ellipse cx="100" cy="100" rx="${42 + i * 2}" ry="83" transform="rotate(${i * (6 + (n % 6))} 100 100)" fill="none" stroke="${mid}" stroke-width="1.5"/>`,
          ) +
          disk(100, 100, 26, light) +
          disk(100, 100, 6, night);
        break;
      case 2:
        scene =
          disk(100, 96, 72, mid) +
          disk(100, 96, 47, light) +
          hill("103H200", shade) +
          repeat(
            12,
            (i) =>
              `<rect x="${55 + i * 3}" y="${104 + i * 7}" width="${90 - i * 6}" height="${5 - i * 0.36}" fill="${light}"/>`,
          ) +
          hill("118L91 200H200V172L200 112L149 148L121 200H200", night);
        break;
      default:
        scene = repeat(
          24,
          (i) =>
            `<path d="M-5 ${58 + i * 4}C56 ${-27 + i * 8} 125 ${222 - i * 6} 205 ${83 + i * 3}" stroke="${i < 10 ? light : mid}" stroke-width="2.3" fill="none"/>`,
        );
    }
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200"><rect width="200" height="200" fill="${night}"/>${scene}</svg>`;
  const img = document.createElement("img");
  img.alt = "";
  img.className = cls + " illustrated";
  img.loading = "lazy";
  img.src = "data:image/svg+xml," + encodeURIComponent(svg);
  return img;
}
