// Every user-facing sentence lives here: what happened + what to do.
export const msg = {
  empty: { title: "No downloads yet", hint: "Paste a link above or drag one here." },
  checking: "Checking link…",
  notResumable: "Not resumable · 1 connection",
  nameExists: (name: string) => `A file with this name exists. It will be saved as ${name}`,
  invalidLink: "Paste a web link that starts with http:// or https://",
  notResumableWarning: "This server doesn't support resuming. Pausing will restart the download from the beginning.",
  trayHint: "Download Buddy keeps running in the tray. Use the tray menu to quit.",
  settingsSaved: "Settings saved.",
  confirmRemove: (n: number) => `Remove ${n === 1 ? "this download" : `${n} downloads`}?`,
  removeHint: "Remove from list keeps the files on your disk. Delete file removes them too.",
};
