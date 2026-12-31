import type { Preset, Quality } from "./types";

export const LABEL: Record<Preset, string> = {
  best: "Best the video has",
  p4320: "4320p (8K)",
  p2160: "2160p (4K)",
  p1440: "1440p",
  p1080: "1080p",
  p720: "720p",
  p480: "480p",
  p360: "360p",
  p240: "240p",
  p144: "144p",
  audioMp3: "Sound only, MP3",
  audioM4a: "Sound only, M4A",
};

export const HEIGHT: Partial<Record<Preset, number>> = { p4320: 4320, p2160: 2160, p1440: 1440, p1080: 1080, p720: 720, p480: 480, p360: 360, p240: 240, p144: 144 };

/** What the Settings and playlist lists offer (a single video lists what it really has). */
export const CHOICES: Preset[] = ["best", "p2160", "p1440", "p1080", "p720", "p480", "p360", "p240", "p144", "audioM4a", "audioMp3"];

export const isAudio = (p: Preset) => p === "audioMp3" || p === "audioM4a";

export const qualityLabel = (q: Quality) => (q.preset === "best" ? (q.height ? `Best, ${q.height}p` : LABEL.best) : LABEL[q.preset]);

/** The word on the button: "Download 1080p", "Download MP3". */
export const shortLabel = (p: Preset) => (p === "best" ? "best quality" : p === "audioMp3" ? "MP3" : p === "audioM4a" ? "M4A" : `${HEIGHT[p]}p`);

/** What is offered before the site has said what the video really has. */
const INSTANT: Preset[] = ["best", "p1080", "p720", "p480", "p360", "audioM4a", "audioMp3"];

/** The same list, with the preferred quality from Settings in its place if it isn't there. */
export function instantList(wanted: Preset): Preset[] {
  if (INSTANT.includes(wanted)) return INSTANT;
  return CHOICES.filter((p) => p === wanted || INSTANT.includes(p)).sort((a, b) => rank(a) - rank(b));
}
const rank = (p: Preset) => (p === "best" ? -1e5 : p === "audioM4a" ? 1 : p === "audioMp3" ? 2 : -(HEIGHT[p] ?? 0));

/** The quality list of a video: the engine's, or a basic one when the site gave no formats. */
export function qualityList(m: { qualities?: Quality[]; heights: number[]; hasAudio: boolean }): Quality[] {
  if (m.qualities?.length) return m.qualities;
  const max = m.heights[0] ?? 0;
  const list: Quality[] = [{ preset: "best", height: max || null, size: null }];
  for (const p of ["p1080", "p720", "p480"] as Preset[]) if ((HEIGHT[p] ?? 0) < max) list.push({ preset: p, height: HEIGHT[p] ?? null, size: null });
  if (m.hasAudio) list.push({ preset: "audioM4a", height: null, size: null }, { preset: "audioMp3", height: null, size: null });
  return list;
}

/**
 * The line to tick first, from the quality the user prefers in Settings. A preference this video
 * doesn't have becomes the tallest it does have that is not taller, or else the smallest.
 */
export function pickPreset(wanted: Preset, list: Quality[]): Preset {
  if (list.some((q) => q.preset === wanted)) return wanted;
  const h = HEIGHT[wanted];
  if (h == null) return list.some((q) => q.preset === "best") ? "best" : (list[0]?.preset ?? "best");
  const video = list.filter((q) => q.height != null && !isAudio(q.preset));
  const fits = video.filter((q) => (q.height as number) <= h);
  const pick = fits.length ? fits[0] : video[video.length - 1];
  return pick?.preset ?? "best";
}
