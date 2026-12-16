// Deterministic poses at irregular intervals. Smooth travel, followed by a hold,
// reads as a deliberate glance. Time is supplied by the material clock.
function seed(index, salt) {
  const value = Math.imul(index ^ salt, 0x9e3779b1);
  return ((value ^ value >>> 16) >>> 0) / 4294967296;
}

function ease(x) {
  x = Math.min(1, Math.max(0, x));
  return x * x * (3 - 2 * x);
}

function mix(from, to, t) {
  return from + (to - from) * t;
}

export function slimeEyePose(time, activity, cursor) {
  const t = time * 1.17 + 1.6;
  const beat = Math.floor(t / 4.6);
  const phase = t - beat * 4.6;
  const travel = ease((phase - .2 - .54 * seed(beat, 39)) / (1.2 + .9 * seed(beat, 63)));
  const glance = ease((phase - .28 - .75 * seed(beat, 82)) / .43);
  const position = (salt) => mix(seed(beat - 1, salt), seed(beat, salt), travel) - .5;
  const gaze = (salt) => mix(seed(beat - 1, salt), seed(beat, salt), glance) * 2 - 1;
  const cross = seed(beat, 817) > .72
    ? ease((phase - 2.3) * 4) * ease((3.8 - phase) * 3) : 0;
  const notice = cursor && seed(beat, 331) < .49
    ? ease((phase - 1.6) * 2) * ease((4.15 - phase) * 2.5) : 0;
  const blinkStart = .55 + seed(beat, 421) * 3.35;
  const amplitude = .35 + .65 * activity;

  return [-1, 1].map((side, index) => {
    const blink = phase - blinkStart - .068 * index;
    const lid = ease(blink / .09) * ease((.29 - blink) / .19);
    const wobble = Math.sin(t * 2.1 + index * 3.3) * (.023 + .031 * travel * (1 - travel));
    return {
      position: [
        position(127) * amplitude * 1.85 + side * (1.12 + position(6) * .20) + wobble,
        position(781) * amplitude * .57 + side * .09 + position(51 + index * 11) * .28 + wobble,
      ],
      gaze: [
        mix(gaze(521) * .68 + gaze(741 + index * 23) * .25, cursor?.[0] ?? 0, notice) * (1 - cross) - side * cross * .98,
        mix(gaze(621) * .63 + gaze(847 + index * 15) * .21, cursor?.[1] ?? 0, notice) * (1 - cross) + cross * .18,
      ],
      open: 1 - lid * .97,
      stretch: 1 + position(405 + index * 11) * .14 + wobble,
    };
  });
}
