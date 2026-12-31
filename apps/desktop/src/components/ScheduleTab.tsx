import { Trash2 } from "lucide-react";
import type { FinishAction, Schedule, Settings } from "../types";
import { Button, IconButton } from "./ui";

const DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const NEW: Schedule = { enabled: true, start: "01:00", stop: "07:00", days: [0, 1, 2, 3, 4, 5, 6], onFinish: "nothing" };

export function ScheduleTab({ s, set }: { s: Settings; set: <K extends keyof Settings>(k: K, v: Settings[K]) => void }) {
  const rules = s.schedules;
  const change = (i: number, patch: Partial<Schedule>) => set("schedules", rules.map((r, n) => (n === i ? { ...r, ...patch } : r)));
  return (
    <>
      <p className="help">At the start time, paused downloads continue. At the stop time they pause. Download Buddy must be running (it can stay in the tray).</p>
      {rules.map((r, i) => (
        <div key={i} className="rule" data-testid="rule">
          <div className="rule-row">
            <label><input type="checkbox" checked={r.enabled} onChange={(e) => change(i, { enabled: e.target.checked })} /> On</label>
            <label>Start <input type="time" value={r.start} onChange={(e) => change(i, { start: e.target.value })} /></label>
            <label>Stop <input type="time" value={r.stop ?? ""} onChange={(e) => change(i, { stop: e.target.value || null })} /></label>
            <IconButton icon={<Trash2 size={16} aria-hidden />} label="Remove rule" onClick={() => set("schedules", rules.filter((_, n) => n !== i))} />
          </div>
          <div className="chips">
            {DAYS.map((d, n) => (
              <button key={d} type="button" className={r.days.includes(n) ? "chip on" : "chip"} aria-pressed={r.days.includes(n)} onClick={() => change(i, { days: r.days.includes(n) ? r.days.filter((x) => x !== n) : [...r.days, n].sort() })}>{d}</button>
            ))}
          </div>
          <label>When everything is done{" "}
            <select value={r.onFinish} onChange={(e) => change(i, { onFinish: e.target.value as FinishAction })}>
              <option value="nothing">Do nothing</option><option value="quit">Quit Download Buddy</option><option value="sleep">Put the computer to sleep</option><option value="shutdown">Shut down the computer</option>
            </select>
          </label>
        </div>
      ))}
      <Button className="start" onClick={() => set("schedules", [...rules, NEW])}>Add a time rule</Button>
    </>
  );
}
