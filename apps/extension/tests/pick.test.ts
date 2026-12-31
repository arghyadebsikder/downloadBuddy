import { describe, expect, it } from "vitest";
import { closestPreset, isVideoPage, mayBeVideoPage, pickQuality, pickVideoUrl, qualityName, recommendedPreset, shortName, usualQualities, type Quality } from "../lib/pick";

const q = (preset: string, height: number | null): Quality => ({ preset, height, size: null });
const youtube: Quality[] = [q("best", 2160), q("p1440", 1440), q("p1080", 1080), q("p720", 720), q("p480", 480), q("p360", 360), q("audioM4a", null), q("audioMp3", null)];

describe("recommended resolution", () => {
  it("takes the recommended height when the video has it", () => {
    expect(pickQuality(youtube, 1080)).toBe("p1080");
    expect(pickQuality(youtube, 720)).toBe("p720");
    expect(pickQuality(youtube, 2160)).toBe("best"); // the best line is the 2160p one
  });
  it("takes the closest height when it doesn't", () => {
    const small = [q("best", 720), q("p480", 480), q("p360", 360), q("audioM4a", null)];
    expect(pickQuality(small, 1080)).toBe("best"); // only 720p and lower: 720 is closest
    expect(pickQuality(small, 240)).toBe("p360");
    const gap = [q("best", 1440), q("p480", 480)];
    expect(pickQuality(gap, 1080)).toBe("best"); // 360 away from 1440, 600 from 480
    expect(pickQuality(gap, 720)).toBe("p480"); // 240 from 480, 720 from 1440
  });
  it("takes the smaller one when two are equally close", () => {
    expect(pickQuality([q("best", 1440), q("p720", 720)], 1080)).toBe("p720");
  });
  it("0 means the best, and a video without heights gets the best", () => {
    expect(pickQuality(youtube, 0)).toBe("best");
    expect(pickQuality([q("best", null), q("audioMp3", null)], 1080)).toBe("best");
    expect(pickQuality([], 1080)).toBe("best");
  });
  it("never picks audio for a picture", () => {
    expect(pickQuality([q("audioM4a", null), q("best", 360)], 1080)).toBe("best");
  });
});

describe("the video's own link", () => {
  it("keeps addresses that already are a video", () => {
    for (const u of [
      "https://www.facebook.com/watch/?v=123456",
      "https://www.facebook.com/reel/987654321",
      "https://www.facebook.com/SomePage/videos/1234567890/",
      "https://fb.watch/abcDEF123/",
      "https://www.youtube.com/watch?v=abc",
      "https://x.com/someone/status/1234567890123",
      "https://example.com/any/page",
    ]) {
      expect(isVideoPage(u), u).toBe(true);
      expect(pickVideoUrl(u, ["https://www.facebook.com/other/posts/pfbid1"])).toBe(u);
    }
  });
  it("finds the post's own link when the page is a feed (the Facebook failure)", () => {
    for (const feed of ["https://www.facebook.com/", "https://www.facebook.com/watch/", "https://www.facebook.com/groups/12345/", "https://www.facebook.com/SomePage"]) {
      expect(isVideoPage(feed), feed).toBe(false);
      expect(
        pickVideoUrl(feed, [
          "https://www.facebook.com/SomePage/",
          "https://www.facebook.com/SomePage/posts/pfbid02abcDEF#comments",
          "https://www.facebook.com/reel/111",
        ]),
      ).toBe("https://www.facebook.com/SomePage/posts/pfbid02abcDEF");
    }
    expect(pickVideoUrl("https://www.facebook.com/", ["https://www.facebook.com/watch/?v=555&t=10", "https://www.facebook.com/reel/1"])).toBe("https://www.facebook.com/watch/?v=555&t=10");
    expect(pickVideoUrl("https://m.facebook.com/", ["https://www.facebook.com/reel/222"])).toBe("https://www.facebook.com/reel/222");
  });
  it("works for other feeds too, and ignores links to other sites", () => {
    expect(pickVideoUrl("https://x.com/home", ["https://x.com/someone", "https://x.com/someone/status/1234567890123"])).toBe("https://x.com/someone/status/1234567890123");
    expect(pickVideoUrl("https://www.instagram.com/", ["https://www.instagram.com/reel/Cabc_12/"])).toBe("https://www.instagram.com/reel/Cabc_12/");
    expect(pickVideoUrl("https://www.facebook.com/", ["https://evil.example/reel/1"])).toBe("https://www.facebook.com/");
  });
  it("falls back to the page when nothing fits", () => {
    expect(pickVideoUrl("https://www.facebook.com/", ["https://www.facebook.com/SomePage/"])).toBe("https://www.facebook.com/");
    expect(pickVideoUrl("not a url", [])).toBe("not a url");
  });
});

describe("pages worth asking the app about", () => {
  it("is one video's address on a known video site, and nothing else", () => {
    for (const u of ["https://www.youtube.com/watch?v=a", "https://youtu.be/abc", "https://vimeo.com/76979871", "https://x.com/n/status/12345", "https://www.facebook.com/reel/1", "https://www.facebook.com/groups/7/videos/10155", "https://www.instagram.com/some.name/reel/C0abc/"]) {
      expect(mayBeVideoPage(u), u).toBe(true);
    }
    for (const u of ["https://www.youtube.com/", "https://vimeo.com/", "https://x.com/home", "https://notyoutube.com/watch?v=a", "https://mybank.example/reset?token=1", "file:///c:/a.mp4", "nonsense"]) {
      expect(mayBeVideoPage(u), u).toBe(false);
    }
  });
});

describe("the choices offered before the video has been looked at", () => {
  it("lists the usual steps with the recommended one ticked", () => {
    expect(usualQualities(1080).map((x) => x.preset)).toEqual(["best", "p1080", "p720", "p480", "p360", "audioM4a", "audioMp3"]);
    expect(recommendedPreset(1080)).toBe("p1080");
    expect(recommendedPreset(0)).toBe("best");
    expect(usualQualities(0)).toHaveLength(7);
  });
  it("adds a recommended step that is not one of the usual ones, in order", () => {
    expect(usualQualities(1440).map((x) => x.preset).slice(0, 3)).toEqual(["best", "p1440", "p1080"]);
    expect(usualQualities(240).map((x) => x.preset).slice(-3)).toEqual(["p240", "audioM4a", "audioMp3"]);
  });
  it("keeps the person's choice in the real list, or takes the closest", () => {
    expect(closestPreset(youtube, "p720")).toBe("p720");
    expect(closestPreset(youtube, "audioMp3")).toBe("audioMp3");
    expect(closestPreset(youtube, "p2160")).toBe("best");
    const small = [q("best", 720), q("p480", 480)];
    expect(closestPreset(small, "p1080")).toBe("best");
    expect(closestPreset(small, "p360")).toBe("p480");
    expect(closestPreset(small, "audioMp3")).toBe("best"); // no sound only: not a surprise the other way
  });
  it("names the lines and the button", () => {
    expect(usualQualities(1080).map(qualityName)).toEqual(["Best the video has", "1080p", "720p", "480p", "360p", "Sound only, M4A", "Sound only, MP3"]);
    expect(qualityName(q("best", 2160))).toBe("Best, 2160p");
    expect([q("best", null), q("p1080", 1080), q("audioMp3", null)].map(shortName)).toEqual(["", "1080p", "MP3"]);
  });
});
