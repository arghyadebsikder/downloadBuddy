import { getVersion } from "@tauri-apps/api/app";
import { useEffect, useState } from "react";
import { errText } from "../api";
import { useUpdate } from "../update";
import { Button } from "./ui";

const HOUR = 3_600_000;

/** Looks for a new version shortly after the start and then once a day. A failed look is tried again within the hour. */
export function useUpdateCheck(on: boolean) {
  useEffect(() => {
    if (!on) return;
    let last = 0;
    const look = () => {
      if (Date.now() - last < 24 * HOUR) return;
      useUpdate.getState().check().then(() => { last = Date.now(); }).catch(() => {});
    };
    const soon = setTimeout(look, 3000);
    const often = setInterval(look, HOUR);
    return () => { clearTimeout(soon); clearInterval(often); };
  }, [on]);
}

/** The strip under the toolbar that offers a new version. */
export function UpdateBar() {
  const { info, later, installing, percent, error, install, postpone } = useUpdate();
  if (!info || (later === info.version && !installing)) return null;
  return (
    <div className="update-bar" role="status">
      <span className="grow">
        {installing ? `Downloading version ${info.version}…${percent != null ? ` ${percent}%` : ""}`
          : error || `Download Buddy ${info.version} is ready. Unfinished downloads continue after the restart.`}
      </span>
      {!installing && <Button variant="ghost" onClick={postpone}>Later</Button>}
      <Button variant="primary" loading={installing} onClick={() => void install()}>{error ? "Try again" : "Update and restart"}</Button>
    </div>
  );
}

/** The version and a "Check now" button, for Settings. */
export function UpdateSettings() {
  const [version, setVersion] = useState("");
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState("");
  const { info, installing, install, error } = useUpdate();
  useEffect(() => { Promise.resolve().then(getVersion).then(setVersion).catch(() => {}); }, []);
  const check = async () => {
    setBusy(true);
    setResult("");
    try {
      if (!(await useUpdate.getState().check())) setResult("You have the latest version.");
    } catch (e) {
      setResult(errText(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="info" role="status">
      <span>{error || result || (info ? `Version ${info.version} is available. You have ${info.current}.` : version && `Version ${version}`)}</span>
      {info
        ? <Button loading={installing} onClick={() => void install()}>Update and restart</Button>
        : <Button loading={busy} onClick={() => void check()}>Check now</Button>}
    </div>
  );
}
