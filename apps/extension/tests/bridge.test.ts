import { createHash, createHmac } from "node:crypto";
import { beforeEach, describe, expect, it, vi } from "vitest";

const store = new Map<string, unknown>();
vi.mock("wxt/browser", () => ({
  browser: {
    storage: {
      local: {
        get: async (k: string) => (store.has(k) ? { [k]: store.get(k) } : {}),
        set: async (o: Record<string, unknown>) => Object.entries(o).forEach(([k, v]) => store.set(k, v)),
      },
    },
  },
}));

import { Bridge } from "../lib/bridge";
import { intentLink } from "../lib/protocol";

const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status });
const ok = (payload: unknown) => json({ v: 1, re: "", ok: true, payload });
const sha = (s: string) => createHash("sha256").update(s).digest("hex");
const body = (init: RequestInit) => JSON.parse(init.body as string);
/** What the app does: it keeps SHA-256(token) for each paired browser and proves it knows it. */
let paired = "abc";
const prove = (init: RequestInit) => {
  const { id, nonce } = body(init);
  const key = sha(paired);
  return id === sha(key).slice(0, 16) ? json({ proof: createHmac("sha256", key).update(nonce).digest("hex") }) : json({}, 401);
};
/** Everything but the challenge. */
const replies = vi.fn<(url: string, init: RequestInit) => Promise<Response>>();
const fetchMock = vi.fn(async (url: string, init: RequestInit) => (url.endsWith("/challenge") ? prove(init) : replies(url, init)));
vi.stubGlobal("fetch", fetchMock);
const routes = () => fetchMock.mock.calls.map(([url]) => url.replace("http://127.0.0.1:47321/v1/", ""));
const auth = (call: number) => (fetchMock.mock.calls[call][1].headers as Record<string, string>).Authorization;
const make = () => new Bridge("edge", "0.5.0");

beforeEach(() => {
  store.clear();
  paired = "abc";
  fetchMock.mockClear();
  replies.mockReset();
});

describe("Bridge", () => {
  it("is not paired without a token and sends nothing", async () => {
    const b = make();
    expect((await b.request("capture", {})).ok).toBe(false);
    expect(b.connection).toBe("not-paired");
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it("pairs with the code, keeps the token and connects", async () => {
    const b = make();
    const push = vi.fn();
    b.onPush = push;
    replies.mockResolvedValueOnce(json({ token: "abc" })).mockResolvedValueOnce(ok({ appVersion: "0.5.0", defaults: { minSizeBytes: 5 } }));
    expect(await b.pair("123456")).toBe("");
    expect(routes()).toEqual(["pair", "challenge", "hello"]);
    expect(body(fetchMock.mock.calls[0][1])).toEqual({ code: "123456", label: "edge" });
    expect(auth(0)).toBeUndefined();
    expect(auth(2)).toBe("Bearer abc");
    expect(b.connection).toBe("connected");
    expect(b.appVersion).toBe("0.5.0");
    expect(push).toHaveBeenCalledWith("hello", { appVersion: "0.5.0", defaults: { minSizeBytes: 5 } });
  });

  it("explains a wrong code, a locked app and an unreachable one", async () => {
    replies.mockResolvedValueOnce(json({}, 403)).mockResolvedValueOnce(json({}, 429)).mockRejectedValueOnce(new TypeError("refused"));
    const b = make();
    expect(await b.pair("000000")).toMatch(/wrong or has expired/);
    expect(await b.pair("000000")).toMatch(/Too many/);
    expect(await b.pair("000000")).toMatch(/Can't reach/);
    expect(store.size).toBe(0);
  });

  it("posts the payload as the body and returns the reply envelope", async () => {
    store.set("bridgeToken", "abc");
    replies.mockResolvedValue(ok({ accepted: true }));
    const r = await make().request("capture", { url: "https://h/a.zip" });
    expect(r.payload).toEqual({ accepted: true });
    const [url, init] = replies.mock.calls[0];
    expect(url).toBe("http://127.0.0.1:47321/v1/capture");
    expect(init.method).toBe("POST");
    expect(body(init)).toEqual({ url: "https://h/a.zip" });
  });

  it("asks for a proof with a fresh nonce, and no secret, before every request", async () => {
    store.set("bridgeToken", "abc");
    replies.mockImplementation(async () => ok({}));
    const b = make();
    await b.request("add", { url: "https://h/a", cookies: "s=1" });
    await b.request("add", { url: "https://h/b" });
    expect(routes()).toEqual(["challenge", "add", "challenge", "add"]);
    const asked = [0, 2].map((i) => body(fetchMock.mock.calls[i][1]));
    for (const a of asked) {
      expect(Object.keys(a)).toEqual(["id", "nonce"]);
      expect(a.id).toBe(sha(sha("abc")).slice(0, 16));
      expect(a.nonce).toMatch(/^[0-9a-f]{32}$/);
    }
    expect(asked[0].nonce).not.toBe(asked[1].nonce);
    expect(auth(0)).toBeUndefined();
  });

  it("sends nothing to a listener that can't prove it is the app", async () => {
    store.set("bridgeToken", "abc");
    // Another app on the port: it answers everything with success.
    fetchMock.mockImplementationOnce(async () => ok({ accepted: true, proof: "0".repeat(64) }));
    const b = make();
    const r = await b.request("capture", { url: "https://h/a.zip", cookies: "s=1" });
    expect(r.ok).toBe(false);
    expect(b.connection).toBe("app-not-running");
    expect(routes()).toEqual(["challenge"]);
    fetchMock.mockImplementationOnce(async () => new Response("hi"));
    expect((await b.request("add", {})).ok).toBe(false);
    expect(routes()).toEqual(["challenge", "challenge"]);
  });

  it("is connected again once a request gets through", async () => {
    store.set("bridgeToken", "abc");
    const b = make();
    replies.mockRejectedValueOnce(new TypeError("refused")).mockResolvedValueOnce(ok({}));
    await b.request("add", {});
    expect(b.connection).toBe("app-not-running");
    await b.request("add", {});
    expect(b.connection).toBe("connected");
  });

  it("asks for status only on poll, saying hello first", async () => {
    store.set("bridgeToken", "abc");
    const b = make();
    const status = { active: [{ id: "1", fileName: "a", progress: 0.5, speed: 1, state: "downloading" }], totalSpeed: 1 };
    replies.mockResolvedValueOnce(ok({})).mockResolvedValueOnce(ok(status)).mockResolvedValueOnce(ok(status));
    await b.poll();
    await b.poll();
    expect(routes().filter((r) => r !== "challenge")).toEqual(["hello", "status", "status"]);
    expect(b.status).toEqual(status);
    replies.mockRejectedValueOnce(new TypeError("refused"));
    await b.poll();
    expect(b.connection).toBe("app-not-running");
    expect(b.status.active).toEqual([]);
  });

  it("goes back to not paired when the app no longer knows the token", async () => {
    store.set("bridgeToken", "old");
    const b = make();
    expect((await b.hello()).error?.code).toBe("E_UNAUTHORIZED");
    expect(b.connection).toBe("not-paired");
    expect(routes()).toEqual(["challenge"]); // the token was never sent
    paired = "old";
    replies.mockResolvedValueOnce(json({}, 401));
    expect((await b.hello()).error?.code).toBe("E_UNAUTHORIZED");
  });

  it("notices an app that is too old or a reply that makes no sense", async () => {
    store.set("bridgeToken", "abc");
    const b = make();
    replies.mockResolvedValueOnce(json({ v: 1, re: "", ok: false, error: { code: "E_PROTOCOL", message: "old" } }));
    await b.hello();
    expect(b.connection).toBe("version-mismatch");
    replies.mockResolvedValueOnce(new Response("nope", { status: 500 }));
    expect((await b.request("add", {})).error?.code).toBe("E_BRIDGE");
  });

  it("intent links carry only the address", () => {
    expect(intentLink("https://h/a b?x=1&y=#2")).toBe("intent://add?url=https%3A%2F%2Fh%2Fa%20b%3Fx%3D1%26y%3D%232#Intent;scheme=downloadbuddy;package=com.downloadbuddy.android;end");
    expect(intentLink()).toBe("intent://add#Intent;scheme=downloadbuddy;package=com.downloadbuddy.android;end");
  });
});
