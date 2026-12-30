import { detect } from "./system.ts";

type Rgb = [number, number, number];

interface Theme {
  light: boolean;
  background: string;
  surface: string;
  raised: string;
  text: string;
  muted: string;
  accent: string;
  seekBar: string[];
  art: string[];
}

/** How hot it is at a place, from 0 to 1. */
type Heat = (x: number, y: number) => number;

const { PI, abs, atan2, cos, exp, hypot, max, min, pow, round, sin } = Math;

const calm = matchMedia("(prefers-reduced-motion: reduce)");
const themes: Record<string, Theme> = JSON.parse(find("#theme-data").textContent ?? "{}");
let theme = themes.Midnight;
let art = theme.art.map(rgb);
let seekBar = theme.seekBar.map(rgb);

function find<T extends Element = HTMLElement>(selector: string): T {
  const found = document.querySelector<T>(selector);
  if (!found) throw new Error(`There is no ${selector}`);
  return found;
}

// Colors

function rgb(color: string): Rgb {
  const part = (at: number) => parseInt(color.slice(at, at + 2), 16);
  return [part(1), part(3), part(5)];
}

function colorAt(colors: Rgb[], place: number): Rgb {
  const at = clamp(place) * (colors.length - 1);
  const from = min(Math.floor(at), colors.length - 2);
  const mix = (part: 0 | 1 | 2) =>
    round(colors[from][part] + (colors[from + 1][part] - colors[from][part]) * (at - from));
  return [mix(0), mix(1), mix(2)];
}

// Shapes

function clamp(value: number): number {
  return max(0, min(1, value));
}

/** From 0 to 1 without corners. */
function smooth(value: number): number {
  const t = clamp(value);
  return t * t * (3 - 2 * t);
}

/** 1 at 0, falling off smoothly to both sides. */
function bell(x: number): number {
  return exp(-x * x);
}

// Drawing

/** Clears a canvas and makes it as sharp as the screen. Nothing while it isn't laid out. */
function prepare(canvas: HTMLCanvasElement) {
  const [width, height] = [canvas.offsetWidth, canvas.offsetHeight];
  const context = canvas.getContext("2d");
  if (!width || !height || !context) return undefined;
  const scale = min(2, devicePixelRatio || 1);
  if (canvas.width !== round(width * scale) || canvas.height !== round(height * scale)) {
    canvas.width = round(width * scale);
    canvas.height = round(height * scale);
  }
  context.setTransform(scale, 0, 0, scale, 0, 0);
  context.clearRect(0, 0, width, height);
  return { context, width, height };
}

/** The app's dots: squares where it is hot, melting into small circles where it is not. */
function drawDots(canvas: HTMLCanvasElement, pitch: number, colors: Rgb[], heat: Heat) {
  const ready = prepare(canvas);
  if (!ready) return;
  const { context, width, height } = ready;
  for (let x = pitch / 2; x < width; x += pitch) {
    for (let y = pitch / 2; y < height; y += pitch) {
      const here = heat(x, y);
      if (here < 0.015) continue;
      const mark = pitch * (0.15 + 0.75 * pow(min(1, here / 0.85), 0.8));
      const roundness = 1 - smooth((here - 0.3) / 0.45);
      context.fillStyle = `rgb(${colorAt(colors, here).join(" ")} / ${smooth(here / 0.1)})`;
      context.beginPath();
      context.roundRect(x - mark / 2, y - mark / 2, mark, mark, (mark / 2) * roundness);
      context.fill();
    }
  }
}

/** Calls back about 30 times a second while the element is on screen, and once if it is calm. */
function animate(element: Element, draw: (seconds: number) => void) {
  let visible = false;
  let last = 0;
  const frame = (now: number) => {
    if (!visible || calm.matches) return;
    if (now - last > 30) {
      last = now;
      draw(now / 1000);
    }
    requestAnimationFrame(frame);
  };
  const start = () => {
    draw(performance.now() / 1000);
    requestAnimationFrame(frame);
  };
  new IntersectionObserver(([entry]) => {
    const before = visible;
    visible = entry.isIntersecting;
    if (visible && !before) start();
  }).observe(element);
  calm.addEventListener("change", start);
  redraws.push(() => draw(performance.now() / 1000));
}

/** What to draw again when the theme or the size changes. */
const redraws: (() => void)[] = [];
addEventListener("resize", () => redraws.forEach((redraw) => redraw()));

// The comet

function startComet() {
  const hero = find(".hero");
  const stage = find(".stage");
  const behind = find<HTMLCanvasElement>(".comet.behind");
  const before = find<HTMLCanvasElement>(".comet.before");

  const draw = (seconds: number) => {
    const small = innerWidth < 760;
    const width = hero.offsetWidth;
    const long = small ? width * 0.52 : min(width * 0.47, stage.offsetWidth * 0.72);
    const short = long * (small ? 0.42 : 0.3);
    const middle = stage.offsetTop + stage.offsetHeight * (small ? 0.4 : 0.27);
    const reach = short + long * 0.4;
    for (const canvas of [behind, before]) {
      canvas.style.top = `${middle - reach}px`;
      canvas.style.height = `${reach * 2}px`;
    }
    const time = calm.matches ? 0 : seconds;
    const head = 0.35 + time * 0.16 + (calm.matches ? 0 : scrollY * 0.0018);
    const edge = stage.offsetWidth / 2;
    const [tiltCos, tiltSin] = [cos(-0.2), sin(-0.2)];
    const pitch = small ? 6 : 9;

    const orbit = (inFront: boolean): Heat => (left, top) => {
      const [x, y] = [left - width / 2, top - reach];
      const along = x * tiltCos + y * tiltSin;
      const across = y * tiltCos - x * tiltSin;
      if (across > 0 !== inFront) return 0;
      const around = hypot(along / long, across / short);
      const slope = hypot(along / long / long, across / short / short) / around;
      const distance = (around - 1) / slope;
      if (abs(distance) > 90) return 0;
      const angle = atan2(across / short, along / long);
      const behindHead = (((head - angle) % (2 * PI)) + 2 * PI) % (2 * PI);
      const tail = behindHead < 3.6 ? pow(1 - behindHead / 3.6, 1.5) : 0;
      const nose = clamp(1 - (2 * PI - behindHead) / 0.12);
      let glow = max(tail, nose);
      let thin = 1;
      if (inFront) {
        // Over the window it gets thinner, so the app stays readable.
        const over = smooth((edge - abs(x)) / 90);
        glow *= 1 - 0.45 * over;
        thin = 1 - 0.55 * over;
      }
      const thickness = ((small ? 7 : 10) + (small ? 14 : 30) * glow) * thin;
      return max(1.02 * glow * bell(distance / thickness), 0.05 * bell(distance / (small ? 4 : 6)));
    };
    drawDots(behind, pitch, art, orbit(false));
    drawDots(before, pitch, art, orbit(true));
  };
  animate(hero, draw);
}

// The visualizer

function startBars() {
  const canvas = find<HTMLCanvasElement>("#bars");
  const SONG = 96;
  let from = 0.32;
  let since = performance.now() / 1000;
  canvas.addEventListener("click", (event) => {
    from = event.offsetX / canvas.offsetWidth;
    since = performance.now() / 1000;
    redraws.forEach((redraw) => redraw());
  });

  animate(canvas, (seconds) => {
    const ready = prepare(canvas);
    if (!ready) return;
    const { context, width, height } = ready;
    const time = calm.matches ? 4 : seconds;
    const played = calm.matches ? from : (from + (seconds - since) / SONG) % 1;
    const pitch = width < 760 ? 9 : 14;
    const count = Math.floor(width / pitch);
    // A kick on every beat, and slower waves for everything else.
    const kick = pow(1 - ((time * 1.9) % 1), 3);
    for (let ix = 0; ix < count; ix++) {
      const place = (ix + 0.5) / count;
      const waves = 0.5 + 0.5 * sin(place * 31 + time * 2.1) * sin(place * 13 - time * 1.3);
      const hum = 0.5 + 0.5 * sin(place * 77 + time * 5.2) * cos(place * 43 - time * 3.4);
      const beat = kick * bell(((place * 5) % 1) * 2.4 - 1.2);
      const loud = clamp(0.06 + 0.42 * waves * waves + 0.2 * hum * waves + 0.4 * beat);
      const tall = max(pitch * 0.55, height * 0.92 * loud);
      const color = place < played ? colorAt(seekBar, place / played) : rgb(theme.text);
      context.fillStyle = `rgb(${color.join(" ")} / ${place < played ? 1 : 0.2})`;
      context.beginPath();
      const wide = pitch * 0.55;
      context.roundRect((ix + 0.5) * pitch - wide / 2, (height - tall) / 2, wide, tall, wide / 2);
      context.fill();
    }
    context.fillStyle = theme.text;
    context.beginPath();
    context.roundRect(played * width - 2, height * 0.06, 4, height * 0.88, 2);
    context.fill();
  });
}

// The lyrics

function startLyrics() {
  const list = find(".lines ol");
  const lines = [...list.children] as HTMLElement[];
  const LINE = 2.8;
  let current = -1;
  const show = (now: number) => {
    current = now;
    lines.forEach((line, ix) => line.style.setProperty("--away", `${min(3, abs(ix - now))}`));
    list.style.transform = `translateY(${-lines[now].offsetTop - lines[now].offsetHeight / 2}px)`;
  };
  animate(find(".lyrics"), (seconds) => {
    const at = calm.matches ? 1.5 : (seconds / LINE) % lines.length;
    const now = Math.floor(at);
    if (now !== current) show(now);
    // The singer takes a breath at the end of a line.
    const sung = clamp((at - now) / 0.85);
    lines.forEach((line, ix) =>
      line.style.setProperty("--sung", `${ix < now ? 1 : ix > now ? 0 : sung}`)
    );
  });
  addEventListener("resize", () => show(max(0, current)));
}

// The themes

/** The art on the app's home page at a quiet moment, small. The app has it in src/home/art.rs. */
function glimpse(width: number, height: number): Heat {
  const PHASE = 20;
  return (left, top) => {
    const [flatX, flatY] = [(left / width - 0.52) * 1.6, top / height - 0.5];
    const x = flatX + 0.05 * sin(flatY * 5 + PHASE * 0.6);
    const y = flatY + 0.05 * sin(flatX * 4.2 - PHASE * 0.7) + 0.02 * sin(flatX * 9 + PHASE * 0.5);
    const [along, across] = [x * 0.917 - y * 0.4, x * 0.4 + y * 0.917];
    const thickness = 0.115 + 0.035 * sin(along * 5 - PHASE * 0.5);
    const spot = (center: number, long: number, wide: number) =>
      bell((along - center) / long) * bell(across / wide);
    const body = 0.5 * bell(across / thickness) * bell(along / 0.6);
    const glow = 0.24 * bell(across / 0.29) * bell(along / 0.75);
    const core = 1.3 * spot(0.03, 0.19, 0.12) + 0.6 * spot(0.35, 0.12, 0.1);
    const [dx, dy] = [x + 0.73, y + 0.17];
    const [long, wide] = [dx * 0.94 - dy * 0.34, dx * 0.34 + dy * 0.94];
    const island = 0.4 * bell(hypot(long / 0.15, wide / 0.1)) +
      0.16 * bell(hypot(long / 0.27, wide / 0.2));
    return 1 - exp(-1.5 * (body + glow + core + island));
  };
}

function startThemes() {
  const buttons = [...document.querySelectorAll<HTMLButtonElement>("[data-theme]")];
  const picture = find<HTMLImageElement>("#shot");
  const source = (name: string) => `images/${name.toLowerCase()}.jpg`;

  const show = (name: string, image: string) => {
    for (const button of buttons) {
      button.setAttribute("aria-pressed", `${button.dataset.theme === name}`);
    }
    theme = themes[name];
    art = theme.art.map(rgb);
    seekBar = theme.seekBar.map(rgb);
    const style = document.documentElement.style;
    for (const part of ["background", "surface", "raised", "text", "muted", "accent"] as const) {
      style.setProperty(`--${part}`, theme[part]);
    }
    style.colorScheme = theme.light ? "light" : "dark";
    picture.src = image;
    redraws.forEach((redraw) => redraw());
  };

  let latest = "";
  const choose = async (name: string) => {
    latest = name;
    const image = new Image();
    image.src = source(name);
    // Everything changes at once, but doesn't wait long for a slow connection.
    const slow = new Promise((done) => setTimeout(done, 300));
    await Promise.race([image.decode().catch(() => {}), slow]);
    if (latest !== name) return;
    const change = () => show(name, image.src);
    if (calm.matches || !document.startViewTransition) change();
    else document.startViewTransition(change);
  };

  for (const button of buttons) {
    const name = button.dataset.theme ?? "";
    const canvas = button.querySelector("canvas");
    if (!canvas) continue;
    canvas.style.background = themes[name].background;
    const draw = () => {
      const [width, height] = [canvas.offsetWidth, canvas.offsetHeight];
      drawDots(canvas, 8, themes[name].art.map(rgb), glimpse(width, height));
    };
    draw();
    addEventListener("resize", draw);
    button.addEventListener("click", () => choose(name));
    button.addEventListener("pointerenter", () => new Image().src = source(name));
  }
}

// The switch

function startSwitch() {
  const button = find("#save");
  const detail = find("#save-detail");
  const texts = [detail.textContent ?? "", detail.dataset.on ?? ""];
  button.addEventListener("click", () => {
    const on = button.getAttribute("aria-checked") !== "true";
    button.setAttribute("aria-checked", `${on}`);
    detail.textContent = texts[on ? 1 : 0];
  });
}

// The download

function startDownload() {
  const system = detect(navigator.userAgent, navigator.maxTouchPoints);
  const button = find(".download");
  const label = find(".download span");
  const note = find(".note");
  if (system === "phone" || !system) {
    if (system && button instanceof HTMLAnchorElement) note.textContent = "Orbit is for computers";
    return;
  }
  const names = { mac: "Mac", windows: "Windows", linux: "Linux" };
  label.textContent = `Download for ${names[system]}`;
  const address = (id: string) => find<HTMLAnchorElement>(`.others [data-system=${id}]`).href;
  if (!(button instanceof HTMLAnchorElement)) return;
  button.href = address(system);
  if (system === "mac") note.textContent = "For Macs with Apple silicon (M1 or newer)";
  if (system === "windows") note.textContent = "For 64-bit Windows";
  if (system === "linux") {
    const debian = document.createElement("a");
    debian.href = address("debian");
    debian.textContent = "Get the .deb";
    note.replaceChildren("On Debian or Ubuntu? ", debian);
  }
}

function startOthers() {
  const others = find<HTMLDetailsElement>(".others");
  addEventListener("click", (event) => {
    if (!others.contains(event.target as Node)) others.open = false;
  });
  others.addEventListener("keydown", (event) => {
    if (event.key !== "Escape") return;
    others.open = false;
    others.querySelector("summary")?.focus();
  });
}

startDownload();
startOthers();
startThemes();
startSwitch();
startComet();
startBars();
startLyrics();
