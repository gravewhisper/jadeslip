export const DEFAULT_PACE = 250;
export const CHINESE_CHARS_PER_MINUTE = 390;
export const JAPANESE_CHARS_PER_MINUTE = 653;
export const KANA_SHARE_FOR_JAPANESE = 0.1;
export const PRIOR_MINUTES = 2;
export const HALF_LIFE_MINUTES = 120;
export const FASTEST_PACE = 1200;
export const SLOWER_THAN_SHARE = 3;
export const LONGEST_STEP_MS = 10 * 60 * 1000;
const MINUTE_MS = 60 * 1000;

export const NO_PACE = Object.freeze({ units: 0, minutes: 0 });

export function cjkWeight(han, kana) {
  const japanese = han + kana > 0 && kana / (han + kana) >= KANA_SHARE_FOR_JAPANESE;
  return DEFAULT_PACE / (japanese ? JAPANESE_CHARS_PER_MINUTE : CHINESE_CHARS_PER_MINUTE);
}

export const paceOf = ({ units, minutes }) => (units + DEFAULT_PACE * PRIOR_MINUTES) / (minutes + PRIOR_MINUTES);

export const reading = (pace = NO_PACE) => ({ pace, last: null });

export const paused = (state) => ({ ...state, last: null });

function stepBetween(last, seen, pace) {
  if (!last || last.chapter !== seen.chapter) return null;
  const units = seen.units - last.units;
  const minutes = (seen.at - last.at) / MINUTE_MS;
  if (units <= 0 || minutes <= 0 || minutes * MINUTE_MS > LONGEST_STEP_MS) return null;
  const rate = units / minutes;
  return rate <= FASTEST_PACE && rate >= paceOf(pace) / SLOWER_THAN_SHARE ? { units, minutes } : null;
}

export function observe(state, seen) {
  const step = stepBetween(state.last, seen, state.pace);
  if (!step) return { pace: state.pace, last: seen };
  const keep = 0.5 ** (step.minutes / HALF_LIFE_MINUTES);
  return {
    pace: { units: state.pace.units * keep + step.units, minutes: state.pace.minutes * keep + step.minutes },
    last: seen,
  };
}

export function timeLeftText(units, pace) {
  const minutes = Math.max(1, Math.round(units / pace));
  if (minutes < 60) return `${minutes} min left in chapter`;
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  return rest === 0 ? `${hours} h left in chapter` : `${hours} h ${rest} min left in chapter`;
}
