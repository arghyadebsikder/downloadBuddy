/** Choosing what to download: the video's own link on a busy page, and the quality to take. */

export interface Quality {
  preset: string;
  height: number | null;
  size: number | null;
}

/** The sizes people pick as their recommended resolution. 0 means "the best there is". */
export const QUALITY_CHOICES = [0, 2160, 1440, 1080, 720, 480, 360] as const;

export const isAudio = (q: Quality) => q.preset.startsWith("audio");

/**
 * The line of a video's quality list to download for a recommended height: that height if the
 * video has it, else the closest one (the smaller if two are equally close). 0 picks the best.
 */
export function pickQuality(list: Quality[], target: number): string {
  const video = list.filter((q) => q.height != null && !isAudio(q));
  if (!video.length) return "best";
  if (target <= 0) return "best";
  let pick = video[0];
  for (const q of video) {
    const d = Math.abs(q.height! - target);
    const best = Math.abs(pick.height! - target);
    if (d < best || (d === best && q.height! < pick.height!)) pick = q;
  }
  return pick.preset;
}

export const qualityName = (q: Quality) =>
  q.preset === "best" ? (q.height ? `Best, ${q.height}p` : "Best the video has") : q.preset === "audioMp3" ? "Sound only, MP3" : q.preset === "audioM4a" ? "Sound only, M4A" : q.height ? `${q.height}p` : q.preset;

/** What a button or a label calls it: "1080p", "MP3", or nothing for a "best" of unknown height. */
export const shortName = (q: Quality) => (q.preset === "audioMp3" ? "MP3" : q.preset === "audioM4a" ? "M4A" : q.height ? `${q.height}p` : "");

/** The line ticked before anyone knows what the video has. */
export const recommendedPreset = (target: number) => (target > 0 ? `p${target}` : "best");

/** What is offered before the site has said what it has: the usual steps, the recommended one among them. */
export function usualQualities(target: number): Quality[] {
  const heights = [1080, 720, 480, 360];
  if (target > 0 && !heights.includes(target)) heights.push(target);
  const line = (preset: string, height: number | null = null): Quality => ({ preset, height, size: null });
  return [line("best"), ...heights.sort((a, b) => b - a).map((h) => line(`p${h}`, h)), line("audioM4a"), line("audioMp3")];
}

/** A line picked from the usual list, as the video's real list offers it: the same one, else the closest. */
export function closestPreset(list: Quality[], chosen: string): string {
  if (list.some((q) => q.preset === chosen)) return chosen;
  const height = /^p(\d+)$/.exec(chosen)?.[1];
  return height ? pickQuality(list, Number(height)) : "best";
}

/** Pages whose address is the video's own address, by site. */
const VIDEO_PAGE: [RegExp, RegExp][] = [
  [/(^|\.)facebook\.com$|(^|\.)fb\.watch$/, /^\/(watch\/?\?(.*&)?v=\d+|reel\/\d+|videos\/\d+|share\/[vrp]\/[\w-]+|[^/]+\/videos\/(?:[^/]+\/)?\d+|[^/]+\/posts\/[\w-]+|groups\/[^/]+\/(posts|permalink)\/|permalink\.php|story\.php|video\.php)/],
  [/(^|\.)(x|twitter)\.com$/, /\/status\/\d+/],
  [/(^|\.)instagram\.com$/, /^\/(p|reel|reels|tv)\/[\w-]+/],
  [/(^|\.)tiktok\.com$/, /\/video\/\d+/],
  [/(^|\.)reddit\.com$/, /\/comments\/\w+/],
  [/(^|\.)youtube\.com$/, /^\/(watch|shorts\/|live\/)/],
];

const parse = (u: string) => {
  try {
    return new URL(u);
  } catch {
    return null;
  }
};

/** Is this address one video's own page (so yt-dlp can use it as it is)? */
export function isVideoPage(url: string): boolean {
  const u = parse(url);
  if (!u) return false;
  const path = u.pathname + u.search;
  if (/(^|\.)fb\.watch$/.test(u.hostname)) return u.pathname.length > 1;
  for (const [host, re] of VIDEO_PAGE) {
    if (host.test(u.hostname)) {
      // facebook.com/watch/ without a video id is the Watch feed, not a video
      if (/facebook\.com$/.test(u.hostname) && /^\/watch\/?$/.test(u.pathname)) return /[?&]v=\d+/.test(u.search);
      return re.test(path);
    }
  }
  return true; // an unknown site: the page is all there is
}

/** The video sites the app knows. */
const VIDEO_SITES = /(^|\.)(youtube\.com|youtube-nocookie\.com|youtu\.be|facebook\.com|fb\.watch|instagram\.com|tiktok\.com|twitter\.com|x\.com|vimeo\.com|dailymotion\.com|dai\.ly|twitch\.tv|reddit\.com|v\.redd\.it|soundcloud\.com)$/;

/**
 * Could this be one video's page on a known site? Asking the app about a page makes it fetch that
 * page, so without a press on Download it is only asked about these (never a bank or a sign-in link).
 */
export function mayBeVideoPage(url: string): boolean {
  const u = parse(url);
  if (!u || !/^https?:$/.test(u.protocol) || !VIDEO_SITES.test(u.hostname) || u.pathname === "/") return false;
  // The second test is for group videos and a profile's reels, which isVideoPage doesn't list.
  return isVideoPage(url) || /\/(videos|reel)\/\w/.test(u.pathname);
}

/**
 * The address to give yt-dlp for the video the person means. On a feed (Facebook, X, Instagram...)
 * the page address is the feed, not the video: take the link of the post around the video instead.
 * `hrefs` are the links near the video, nearest first.
 */
export function pickVideoUrl(pageUrl: string, hrefs: string[]): string {
  if (isVideoPage(pageUrl)) return pageUrl;
  const page = parse(pageUrl);
  if (!page) return pageUrl;
  const family = (h: string) => h.replace(/^(www|m|web|mbasic|mobile|touch)\./, "");
  for (const href of hrefs) {
    const u = parse(href);
    if (!u || !/^https?:$/.test(u.protocol)) continue;
    const sameSite = family(u.hostname) === family(page.hostname) || /(^|\.)fb\.watch$/.test(u.hostname);
    if (sameSite && isVideoPage(href)) {
      u.hash = "";
      return u.toString();
    }
  }
  return pageUrl;
}
