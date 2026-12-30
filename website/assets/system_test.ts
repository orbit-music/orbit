import { detect, type System } from "./system.ts";

const APPLE = "AppleWebKit/605.1.15 (KHTML, like Gecko)";
const CHROME = "AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";

const visitors: [string, string, number, System | undefined][] = [
  ["a Mac", `Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) ${APPLE}`, 0, "mac"],
  ["Windows", `Mozilla/5.0 (Windows NT 10.0; Win64; x64) ${CHROME}`, 0, "windows"],
  [
    "Windows with a touch screen",
    `Mozilla/5.0 (Windows NT 10.0; Win64; x64) ${CHROME}`,
    10,
    "windows",
  ],
  ["Linux", `Mozilla/5.0 (X11; Linux x86_64) ${CHROME}`, 0, "linux"],
  ["Ubuntu", "Mozilla/5.0 (X11; Ubuntu; Linux x86_64; rv:140.0) Firefox/140.0", 0, "linux"],
  ["an iPhone", `Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) ${APPLE}`, 5, "phone"],
  ["an iPad", `Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) ${APPLE}`, 5, "phone"],
  ["Android", `Mozilla/5.0 (Linux; Android 10; K) ${CHROME}`, 5, "phone"],
  ["a Chromebook", `Mozilla/5.0 (X11; CrOS x86_64 14541.0.0) ${CHROME}`, 0, undefined],
  ["something else", "Something/1.0", 0, undefined],
];

for (const [name, agent, touchPoints, expected] of visitors) {
  Deno.test(`knows ${name}`, () => {
    const found = detect(agent, touchPoints);
    if (found !== expected) throw new Error(`took it for ${found}`);
  });
}
