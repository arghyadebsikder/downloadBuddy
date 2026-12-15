import { browser } from "wxt/browser";
import { NATIVE_HOST, PROTOCOL, type Connection, type Reply, type Status } from "./protocol";

type Port = ReturnType<typeof browser.runtime.connectNative>;

const gone = (id = ""): Reply => ({ v: 1, re: id, ok: false, error: { code: "E_DISCONNECTED", message: "Not connected" } });

/** One connection to buddy-host, with request/reply matching and automatic reconnects. */
export class Native {
  connection: Connection = "connecting";
  appVersion?: string;
  status: Status = { active: [], totalSpeed: 0 };
  onChange: () => void = () => {};
  onPush: (kind: string, payload: any) => void = () => {};
  private port: Port | null = null;
  private seq = 0;
  private pending = new Map<string, (r: Reply) => void>();
  private timer: ReturnType<typeof setTimeout> | null = null;
  private tries = 0;

  constructor(private browserId: string, private extVersion: string) {}

  private set(c: Connection) {
    if (c !== this.connection) {
      this.connection = c;
      this.onChange();
    }
  }

  start() {
    if (this.port) return;
    let port: Port;
    try {
      port = browser.runtime.connectNative(NATIVE_HOST);
    } catch {
      this.set("not-installed");
      return this.retry();
    }
    this.port = port;
    port.onMessage.addListener((m: any) => this.receive(m));
    port.onDisconnect.addListener(() => {
      const why = browser.runtime.lastError?.message ?? (port as any).error?.message ?? "";
      this.port = null;
      for (const f of this.pending.values()) f(gone());
      this.pending.clear();
      // "Specified native messaging host not found." / "…is forbidden." / "No such native application"
      this.set(/not found|forbidden|No such native application/i.test(why) ? "not-installed" : "app-not-running");
      this.retry();
    });
    void this.hello();
  }

  private retry() {
    if (this.timer) return;
    this.tries++;
    const wait = Math.min(30_000, 2_000 * this.tries);
    this.timer = setTimeout(() => {
      this.timer = null;
      this.start();
    }, wait);
  }

  /** Ask whether the app is there (the host only attaches to a running app, so ask again later if not). */
  async hello() {
    const r = await this.request("hello", { extVersion: this.extVersion, browser: this.browserId, protocol: PROTOCOL }, 6000);
    if (r.ok) {
      this.tries = 0;
      this.appVersion = r.payload?.appVersion;
      this.set("connected");
      this.onPush("hello", r.payload);
      void this.request("subscribe_status", {}, 3000);
    } else if (r.error?.code === "E_PROTOCOL") {
      this.set("version-mismatch");
    } else if (r.error?.code !== "E_DISCONNECTED") {
      this.set("app-not-running");
      setTimeout(() => this.connection === "app-not-running" && this.port && void this.hello(), 5000);
    }
    return r;
  }

  private receive(m: any) {
    if (m?.re && this.pending.has(m.re)) {
      this.pending.get(m.re)!(m);
      this.pending.delete(m.re);
    } else if (m?.type === "status") {
      this.status = m.payload;
      this.onChange();
    } else if (m?.type === "error" && m.error?.code === "E_APP_UNAVAILABLE") {
      this.set("app-not-running");
    } else if (m?.type) {
      this.onPush(m.type, m.payload);
    }
  }

  request(type: string, payload: unknown, timeoutMs = 5000): Promise<Reply> {
    return new Promise((resolve) => {
      if (!this.port) {
        this.start();
        if (!this.port) return resolve(gone());
      }
      const id = `m${++this.seq}`;
      const t = setTimeout(() => {
        this.pending.delete(id);
        resolve({ v: 1, re: id, ok: false, error: { code: "E_TIMEOUT", message: "No answer from Download Buddy." } });
      }, timeoutMs);
      this.pending.set(id, (r) => {
        clearTimeout(t);
        resolve(r);
      });
      try {
        this.port!.postMessage({ v: PROTOCOL, id, type, payload });
      } catch {
        clearTimeout(t);
        this.pending.delete(id);
        resolve(gone(id));
      }
    });
  }
}
