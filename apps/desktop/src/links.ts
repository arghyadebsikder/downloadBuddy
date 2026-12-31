import { api } from "./api";
import { isYouTube } from "./format";
import type { LinkClass } from "./types";

/**
 * What kind of link this is (no network). Never fails: without an answer, only YouTube counts as a
 * video site, so its pages still open the video window.
 */
export const classOf = (url: string): Promise<LinkClass> =>
  Promise.resolve()
    .then(() => api.linkClass(url))
    .then((c) => c ?? "other")
    .catch(() => (isYouTube(url) ? "videoSite" : "other"));

/** Gets the video reader started, so the next lookup answers sooner. Nobody waits for it. */
export const warm = () => void Promise.resolve().then(() => api.mediaWarm()).catch(() => {});
