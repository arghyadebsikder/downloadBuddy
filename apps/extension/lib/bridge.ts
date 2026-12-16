import { browser } from "wxt/browser";
import { PROTOCOL, type App, type Connection, type Reply, type Status } from "./protocol";

export const BRIDGE = "http://127.0.0.1:47321";
const TOKEN = "bridgeToken";
const idle = (): Status => ({ active: [], totalSpeed: 0 });
const failed = (code: string, message: string): Reply => ({ v: PROTOCOL, re: "", ok: false, error: { code, message } });

// Always POST: the app checks the Origin header, which browsers may leave out of a GET.
const post = (route: string, body: unknown, signal: AbortSignal, token?: string) =>
  fetch(`${BRIDGE}/v1/${route}`, {
    method: "POST",
    headers: { "Content-Type": "application/json", ...(token ? { Authorization: `Bearer ${token}` } : {}) },
    body: JSON.stringify(body),
    signal,
  });

const utf8 = (s: string) => new TextEncoder().encode(s);
const hex = (b: ArrayBuffer | Uint8Array) => Array.from(new Uint8Array(b), (x) => x.toString(16).padStart(2, "0")).join("");
const sha256 = async (s: string) => hex(await crypto.subtle.digest("SHA-256", utf8(s)));

/**
 * Any app can listen on this port, so before anything private is sent the listener must prove it
 * knows the hash of our token. Returns the app's refusal if it doesn't know us; throws on a bad proof.
 */
async function challenge(token: string, signal: AbortSignal): Promise<Response | undefined> {
  const key = await sha256(token);
  const nonce = hex(crypto.getRandomValues(new Uint8Array(16)));
  const res = await post("challenge", { id: (await sha256(key)).slice(0, 16), nonce }, signal);
  if (res.status === 401) return res;
  const hmac = await crypto.subtle.importKey("raw", utf8(key), { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  if ((await res.json())?.proof !== hex(await crypto.subtle.sign("HMAC", hmac, utf8(nonce)))) throw new Error("Not Download Buddy");
}

/** The Android app, reached over its local HTTP bridge. Same interface as Native. */
export class Bridge implements App {
  connection: Connection = "connecting";
  appVersion?: string;
  status: Status = idle();
  onChange: () => void = () => {};
  onPush: (kind: string, payload: any) => void = () => {};

  constructor(private browserId: string, private extVersion: string) {}

  private set(c: Connection) {
    if (c !== "connected") this.status = idle();
    if (c !== this.connection) {
      this.connection = c;
      this.onChange();
    }
  }

  start() {
    void this.hello();
  }

  async hello() {
    const r = await this.request("hello", { extVersion: this.extVersion, browser: this.browserId, protocol: PROTOCOL }, 6000);
    if (r.ok) {
      this.appVersion = r.payload?.appVersion;
      this.set("connected");
      this.onPush("hello", r.payload);
    } else if (r.error?.code === "E_PROTOCOL") {
      this.set("version-mismatch");
    }
    return r;
  }

  /** There is no push over HTTP: called while the popup is open. */
  async poll() {
    if (this.connection !== "connected" && !(await this.hello()).ok) return;
    const r = await this.request("status", {}, 3000);
    if (r.ok) {
      this.status = r.payload ?? idle();
      this.onChange();
    }
  }

  async request(type: string, payload: unknown, timeoutMs = 5000): Promise<Reply> {
    const token = (await browser.storage.local.get(TOKEN))[TOKEN] as string | undefined;
    if (!token) {
      this.set("not-paired");
      return failed("E_NOT_PAIRED", "Pair with the Android app first.");
    }
    const signal = AbortSignal.timeout(timeoutMs);
    let res: Response;
    try {
      res = (await challenge(token, signal)) ?? (await post(type, payload, signal, token));
    } catch (e) {
      if ((e as Error).name === "TimeoutError") return failed("E_TIMEOUT", "No answer from Download Buddy.");
      this.set("app-not-running");
      return failed("E_DISCONNECTED", "Not connected");
    }
    if (res.status === 401) {
      this.set("not-paired");
      return failed("E_UNAUTHORIZED", "Pair with the Android app again.");
    }
    const r = (await res.json().catch(() => null)) as Reply | null;
    if (typeof r?.ok !== "boolean") return failed("E_BRIDGE", `Download Buddy answered ${res.status}.`);
    if (r.ok && this.connection !== "version-mismatch") this.set("connected"); // back after a failure
    return r;
  }

  /** Trades the 6-digit code shown by the app for a token. Returns what went wrong, or "". */
  async pair(code: string): Promise<string> {
    try {
      const res = await post("pair", { code, label: this.browserId }, AbortSignal.timeout(6000));
      if (res.status === 429) return "Too many wrong codes. Start pairing again in the app.";
      if (res.status === 403) return "That code is wrong or has expired.";
      const token = res.ok ? ((await res.json()) as { token?: string }).token : undefined;
      if (!token) return `Pairing failed (${res.status}).`;
      await browser.storage.local.set({ [TOKEN]: token });
      await this.hello();
      return "";
    } catch {
      return "Can't reach Download Buddy. Keep the app's pairing screen open and try again.";
    }
  }
}
