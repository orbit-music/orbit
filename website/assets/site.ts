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

const { PI, abs, cos, exp, hypot, max, min, pow, round, sin } = Math;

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

const TILT = -0.2;

/** `depth` goes from -1, far behind the window, to 1 in front of it. `out` points away from it. */
type Point = { x: number; y: number; depth: number; out: [number, number] };

/** The path around the window, by angle or by how far along it something is. */
function follow(long: number, short: number) {
  const STEPS = 720;
  const at = (angle: number): Point => {
    const turn = (x: number, y: number): [number, number] => [
      x * cos(TILT) - y * sin(TILT),
      x * sin(TILT) + y * cos(TILT),
    ];
    const [x, y] = turn(long * cos(angle), short * sin(angle));
    const steep = hypot(short * cos(angle), long * sin(angle));
    const out = turn((short * cos(angle)) / steep, (long * sin(angle)) / steep);
    return { x, y, depth: sin(angle), out };
  };
  // How far it is from the start to every step.
  const ways = [0];
  for (let step = 1; step <= STEPS; step++) {
    const [from, to] = [at(((step - 1) / STEPS) * 2 * PI), at((step / STEPS) * 2 * PI)];
    ways.push(ways[step - 1] + hypot(to.x - from.x, to.y - from.y));
  }
  const length = ways[STEPS];

  const wayTo = (angle: number) => {
    const step = ((((angle / (2 * PI)) % 1) + 1) % 1) * STEPS;
    const from = min(Math.floor(step), STEPS - 1);
    return ways[from] + (ways[from + 1] - ways[from]) * (step - from);
  };
  const along = (way: number) => {
    const rest = ((way % length) + length) % length;
    let [from, to] = [0, STEPS];
    while (to - from > 1) {
      const middle = (from + to) >> 1;
      if (ways[middle] <= rest) from = middle;
      else to = middle;
    }
    const part = (rest - ways[from]) / (ways[to] - ways[from]);
    return at(((from + part) / STEPS) * 2 * PI);
  };
  return { length, wayTo, along };
}

function startComet() {
  const hero = find(".hero");
  const stage = find(".stage");
  const words = find(".words");
  const behind = find<HTMLCanvasElement>(".comet.behind");
  const before = find<HTMLCanvasElement>(".comet.before");

  const draw = (seconds: number) => {
    const small = innerWidth < 760;
    const width = hero.offsetWidth;
    const long = small ? width * 0.52 : min(width * 0.47, stage.offsetWidth * 0.68);
    const short = long * (small ? 0.42 : 0.3);
    const middle = stage.offsetTop + stage.offsetHeight * (small ? 0.4 : 0.33);
    const reach = short + long * 0.4;
    for (const canvas of [behind, before]) {
      canvas.style.top = `${middle - reach}px`;
      canvas.style.height = `${reach * 2}px`;
    }
    const pitch = small ? 6 : 9;
    const path = follow(long, short);
    const time = calm.matches ? 0 : seconds;
    const head = 0.35 + time * 0.16 + (calm.matches ? 0 : scrollY * 0.0018);
    const edge = stage.offsetWidth / 2;

    // Round marks along the path, the brightest one winning. Measuring how far a dot is from the
    // path instead gives creases where the turns are tighter than the comet is wide.
    const columns = Math.ceil(width / pitch);
    const rows = Math.ceil((2 * reach) / pitch);
    const field = new Float32Array(columns * rows);
    const mark = (x: number, y: number, size: number, heat: number) => {
      const [left, top] = [(x + width / 2) / pitch - 0.5, (y + reach) / pitch - 0.5];
      const far = (size * 2.2) / pitch;
      for (let row = max(0, Math.ceil(top - far)); row <= min(rows - 1, top + far); row++) {
        const start = max(0, Math.ceil(left - far));
        for (let column = start; column <= min(columns - 1, left + far); column++) {
          const here = heat * bell((hypot(column - left, row - top) * pitch) / size);
          const at = row * columns + column;
          if (here > field[at]) field[at] = here;
        }
      }
    };

    // The comet keeps its shape in every window: its thickness grows with its path.
    const scale = long / (small ? 390 : 600);
    // Over the window everything gets thinner, so the app stays readable.
    const over = (point: Point) =>
      point.depth > 0 ? smooth((edge - abs(point.x)) / (90 * scale)) : 0;
    const start = path.wayTo(head);
    for (let way = 0; way < path.length; way += 4) {
      const point = path.along(way);
      mark(point.x, point.y, 6 * scale, 0.05);
    }

    // It swells and narrows, glows unevenly and sways, more so towards its end. The waves don't fit
    // into each other, so it never looks the same twice.
    const tail = path.length * 0.56;
    for (let behindHead = 0; behindHead < tail; behindHead += 4) {
      const point = path.along(start - behindHead);
      const place = behindHead / tail;
      const wave = behindHead / long;
      const swell = 1 + 0.34 * sin(wave * 6.1 - time * 0.9) +
        0.2 * sin(wave * 13.7 + time * 0.55 + 1);
      const patches = 0.86 + 0.14 * sin(wave * 8.3 + time * 0.7 + 2);
      const sway = scale * 22 * smooth(place * 1.6) * sin(wave * 4.3 - time * 0.6);
      const covering = over(point);
      const glow = pow(1 - place, 1.35) * patches * (1 - 0.45 * covering);
      // Narrow at the very front, widest shortly after.
      const nose = 0.62 + 0.38 * smooth(behindHead / (scale * 90));
      const size = scale * (9 + 33 * glow) * swell * nose * (1 - 0.55 * covering) *
        (1 + 0.18 * point.depth);
      mark(point.x + point.out[0] * sway, point.y + point.out[1] * sway, size, 1.05 * glow);
    }

    // Flecks that come loose near the head, drift off and go out.
    const FLECKS = 5;
    const textEnd = words.offsetTop + words.offsetHeight;
    for (let ix = 0; ix < FLECKS; ix++) {
      const age = (ix / FLECKS + time * 0.035) % 1;
      const point = path.along(start - tail * (0.08 + 0.75 * age));
      const side = ix % 2 ? 1 : -1;
      const away = scale * side * (44 + 26 * age + 8 * sin(ix * 2.4 + time * 0.5));
      const size = scale * (17 + 6 * sin(ix * 4.1 + 1)) * (1 - 0.35 * age);
      const [x, y] = [point.x + point.out[0] * away, point.y + point.out[1] * away];
      // Never into the text above.
      const clear = smooth((middle + y - size * 2 - textEnd) / 20);
      const glow = 0.52 * sin(PI * age) * (1 - over(point)) * clear;
      if (glow > 0) mark(x, y, size, glow);
    }

    const heat = (inFront: boolean): Heat => (left, top) => {
      const [x, y] = [left - width / 2, top - reach];
      if (y * cos(TILT) - x * sin(TILT) > 0 !== inFront) return 0;
      return field[Math.floor(top / pitch) * columns + Math.floor(left / pitch)];
    };
    drawDots(behind, pitch, art, heat(false));
    drawDots(before, pitch, art, heat(true));
  };
  animate(hero, draw);
}

// The planet from the logo, in the colors of the themes

const LEAN = -0.35;

function startPlanet(canvas: HTMLCanvasElement, turn: number) {
  const colors = themes[canvas.dataset.colors ?? ""].art.map(rgb);
  const draw = (seconds: number) => {
    const [width, height] = [canvas.offsetWidth, canvas.offsetHeight];
    // The glows aren't all at the same place.
    const time = turn + (calm.matches ? 0 : seconds);
    const size = min(width * 0.27, height * 0.38);
    const [long, short] = [size * 1.72, size * 0.46];
    const heat: Heat = (left, top) => {
      const [x, y] = [left - width / 2, top - height / 2];
      const along = x * cos(LEAN) + y * sin(LEAN);
      const across = y * cos(LEAN) - x * sin(LEAN);

      // About how far it is from the middle of the ring, in pixels.
      const place = hypot(along / long, across / short);
      const steep = hypot(along / long ** 2, across / short ** 2) / place;
      const far = abs(place - 1) / steep;
      const inside = hypot(x, y) < size;
      if (inside && across < 0) return body(x, y, across);

      // A glow goes around the ring.
      const angle = Math.atan2(across / short, along / long);
      const glow = 0.24 + 0.7 * pow((1 + cos(angle - time * 0.6 + 0.6)) / 2, 2);
      const ring = glow * bell(far / (size * 0.1));
      // The planet leaves a gap around it, so the ring stands out.
      return inside
        ? max(ring, body(x, y, across) * smooth((far - size * 0.11) / (size * 0.09)))
        : ring;
    };
    /** Lit from the upper left, with bands that drift. */
    const body = (x: number, y: number, across: number) => {
      const light = clamp(0.5 - (x * 0.6 + y * 0.8) / size / 2);
      const bands = 0.07 * sin((across / size) * 9 + sin((x / size) * 2 + time * 0.4));
      return clamp(0.24 + light * light * 0.78 + bands * (0.4 + light));
    };
    drawDots(canvas, width < 150 ? 4 : 5, colors, heat);
  };
  animate(canvas, draw);
}

// Orbit opens again and again, until it takes as much memory as Spotify

function startWindows() {
  const EACH = 0.55;
  const stack = find(".windows");
  const meter = find(".meter");
  const together = find(".together");
  const sum = find(".sum");
  const windows = [...stack.children] as HTMLElement[];
  const [orbit, spotify] = [Number(meter.dataset.orbit), Number(meter.dataset.spotify)];

  const draw = (time: number) => {
    let open = 0;
    let used = 0;
    windows.forEach((element, ix) => {
      const part = clamp((time - 0.2 - ix * EACH) / 0.45);
      const eased = 1 - pow(1 - part, 3);
      if (part > 0) open++;
      used += eased * orbit;
      element.style.opacity = `${clamp(part * 2.5)}`;
      element.style.transform = `translateY(${(1 - eased) * 26}px) scale(${0.86 + 0.14 * eased})`;
    });
    meter.style.setProperty("--part", `${(used / spotify) * 100}%`);
    together.textContent = open === 1 ? "1 Orbit" : `${open} Orbits`;
    sum.textContent = `${round(used)} MB`;
  };

  const LENGTH = windows.length * EACH + 0.5;
  let began: number | undefined;
  const time = () => {
    if (calm.matches) return LENGTH;
    return began === undefined ? 0 : (performance.now() - began) / 1000;
  };
  const frame = () => {
    draw(time());
    if (began !== undefined && time() < LENGTH) requestAnimationFrame(frame);
  };
  // Starts when it can be seen well, and again after it was gone.
  new IntersectionObserver(([entry]) => {
    if (!entry.isIntersecting) {
      began = undefined;
      draw(time());
    } else if (entry.intersectionRatio >= 0.6 && began === undefined) {
      began = performance.now();
      frame();
    }
  }, { threshold: [0, 0.6] }).observe(stack);
  calm.addEventListener("change", () => draw(time()));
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
  /** The singer takes a breath after each line. */
  const BREATH = 0.35;
  /** How long it takes to fade out at the end and in again at the start. */
  const FADE = 0.5;
  let length = 0;
  const parts = lines.map((line) => {
    const start = length;
    const isPause = line.className === "pause";
    const words = (isPause ? [line] : [...line.children] as HTMLElement[]).map((element) => {
      const seconds = Number(element.dataset.seconds);
      length += seconds;
      return { element, start: length - seconds, seconds };
    });
    length += isPause ? 0 : BREATH;
    return { start, words };
  });
  let current = -1;
  const show = (now: number) => {
    current = now;
    lines.forEach((line, ix) => {
      line.classList.toggle("over", ix < now);
      line.style.setProperty("--away", `${min(3, abs(ix - now))}`);
    });
    list.style.transform = `translateY(${-lines[now].offsetTop - lines[now].offsetHeight / 2}px)`;
  };
  animate(find(".lyrics"), (seconds) => {
    const at = calm.matches ? parts[2].start + 1 : seconds % length;
    const now = parts.findLastIndex((part) => part.start <= at);
    if (now !== current) {
      // It is out of sight when it goes back to the start.
      list.classList.toggle("back", now < current);
      show(now);
    }
    for (const word of parts.flatMap((part) => part.words)) {
      word.element.style.setProperty("--sung", `${clamp((at - word.start) / word.seconds)}`);
    }
    const seen = calm.matches ? 1 : clamp(min(at, length - at) / FADE);
    list.style.opacity = `${seen}`;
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
  const pictures = document.querySelectorAll<HTMLImageElement>("#shot, .windows img");
  const source = (name: string) => `images/${name.toLowerCase()}.jpg`;
  /** The windows are small, and each shows another part of the app. */
  const sourceOf = (picture: HTMLImageElement, name: string) => {
    const { view } = picture.dataset;
    return view ? `images/${view}-${name.toLowerCase()}.jpg` : source(name);
  };

  const lyrics = find(".lyrics");
  /** Each theme has its own song in the part about the lyrics. */
  const play = ({ title = "", artist = "", cover = "", glow = "" }: DOMStringMap) => {
    lyrics.style.cssText = glow;
    find<HTMLImageElement>(".lyrics .cover img").src = cover;
    find(".lyrics .cover strong").textContent = title;
    find(".lyrics .cover span").textContent = artist;
  };

  const show = (name: string) => {
    for (const button of buttons) {
      const chosen = button.dataset.theme === name;
      button.setAttribute("aria-pressed", `${chosen}`);
      if (chosen) play(button.dataset);
    }
    theme = themes[name];
    art = theme.art.map(rgb);
    seekBar = theme.seekBar.map(rgb);
    const style = document.documentElement.style;
    for (const part of ["background", "surface", "raised", "text", "muted", "accent"] as const) {
      style.setProperty(`--${part}`, theme[part]);
    }
    style.colorScheme = theme.light ? "light" : "dark";
    for (const picture of pictures) picture.src = sourceOf(picture, name);
    redraws.forEach((redraw) => redraw());
  };

  let latest = "";
  const load = (address: string) => {
    const image = new Image();
    image.src = address;
    return image.decode().catch(() => {});
  };
  const choose = async (name: string, cover: string) => {
    latest = name;
    // Everything changes at once, but doesn't wait long for a slow connection.
    const slow = new Promise((done) => setTimeout(done, 300));
    await Promise.race([Promise.all([load(source(name)), load(cover)]), slow]);
    if (latest !== name) return;
    const change = () => show(name);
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
    const cover = button.dataset.cover ?? "";
    button.addEventListener("click", () => choose(name, cover));
    button.addEventListener("pointerenter", () => {
      load(source(name));
      load(cover);
    });
  }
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
  find(`.download-all [data-system=${system}]`).classList.add("yours");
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
startComet();
document.querySelectorAll<HTMLCanvasElement>(".planets canvas").forEach((canvas, ix) =>
  startPlanet(canvas, ix * 1.7)
);
startWindows();
startBars();
startLyrics();
