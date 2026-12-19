export type Rgb = [number, number, number];

/** One hour of a weather, as the game's time cycle has it. */
export type WeatherKey = {
  hour: number;
  /** One leaves this key slowly, and reaches the next slowly. */
  eased: boolean;
  light: Rgb;
  lightStrength: number;
  sun: Rgb;
  sunStrength: number;
  sky: Rgb;
  ambient: Rgb;
  ambientStrength: number;
  haze: number;
  /** A metre. */
  fog: number;
};

/** `clouds`: how much of the sky they cover, 0 to 1, when the weather says. */
export type Weather = { name: string; clouds: number | null; keys: WeatherKey[] };

/** `CLOUDSCAPE_THIN` as `Cloudscape thin`. */
export function weatherLabel(name: string): string {
  const words = name.replaceAll('_', ' ').toLowerCase();
  return words.charAt(0).toUpperCase() + words.slice(1);
}

const mix = (a: number, b: number, t: number) => a + (b - a) * t;

const mixRgb = (a: Rgb, b: Rgb, t: number): Rgb => [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t)];

/** Slow, fast, slow: the curve the game names quartic in-out. */
function eased(t: number): number {
  return t < 0.5 ? 8 * t ** 4 : 1 - 8 * (1 - t) ** 4;
}

/** A weather at any hour: between the keys around it; the last key of the day leads to the first. */
export function weatherAt(weather: Weather, hour: number): WeatherKey | null {
  const { keys } = weather;
  const first = keys[0];
  const last = keys.at(-1);
  if (!first || !last) return null;
  const now = ((hour % 24) + 24) % 24;
  const next = keys.findIndex((key) => key.hour > now);
  // Before the first key and after the last one, the night goes over midnight.
  const from = next > 0 ? (keys[next - 1] ?? last) : last;
  const to = next === -1 ? first : (keys[next] ?? first);
  const span = (to.hour - from.hour + 24) % 24 || 24;
  const along = ((now - from.hour + 24) % 24) / span;
  const t = from.eased ? eased(along) : along;
  return {
    hour: now,
    eased: from.eased,
    light: mixRgb(from.light, to.light, t),
    lightStrength: mix(from.lightStrength, to.lightStrength, t),
    sun: mixRgb(from.sun, to.sun, t),
    sunStrength: mix(from.sunStrength, to.sunStrength, t),
    sky: mixRgb(from.sky, to.sky, t),
    ambient: mixRgb(from.ambient, to.ambient, t),
    ambientStrength: mix(from.ambientStrength, to.ambientStrength, t),
    haze: mix(from.haze, to.haze, t),
    fog: mix(from.fog, to.fog, t),
  };
}
