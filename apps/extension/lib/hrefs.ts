/**
 * Runs inside the page (also through scripting.executeScript, so it must not use anything outside
 * itself): the links around a video, nearest first. A feed's address is not the video's, but the
 * link of the post that holds the video is.
 */
export function collectHrefs(video?: Element | null): string[] {
  const area = (v: Element) => {
    const r = v.getBoundingClientRect();
    return r.width * r.height;
  };
  const videos = Array.from(document.querySelectorAll("video"));
  let el: Element | null =
    video ?? videos.find((v) => !v.paused && !v.ended && v.readyState > 2) ?? videos.sort((a, b) => area(b) - area(a))[0] ?? null;
  const out: string[] = [];
  const seen = new Set<string>();
  const add = (h: string) => {
    if (/^https?:/i.test(h) && !seen.has(h)) {
      seen.add(h);
      out.push(h);
    }
  };
  const wrapper = el?.closest("a[href]") as HTMLAnchorElement | null;
  if (wrapper) add(wrapper.href);
  for (let depth = 0; el && depth < 30 && out.length < 300; depth++, el = el.parentElement) {
    for (const a of Array.from(el.querySelectorAll<HTMLAnchorElement>("a[href]"))) add(a.href);
  }
  return out;
}
