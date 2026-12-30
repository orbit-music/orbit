/** The systems Orbit runs on, and phones, which it doesn't. */
export type System = "mac" | "windows" | "linux" | "phone";

/** Nothing if it can't tell. */
export function detect(agent: string, touchPoints: number): System | undefined {
  if (/iPhone|iPad|iPod|Android/i.test(agent)) return "phone";
  if (/CrOS/.test(agent)) return undefined;
  if (/Windows/.test(agent)) return "windows";
  // An iPad says that it is a Mac, but no Mac has a touch screen.
  if (/Macintosh/.test(agent)) return touchPoints > 1 ? "phone" : "mac";
  if (/Linux|X11/.test(agent)) return "linux";
  return undefined;
}
