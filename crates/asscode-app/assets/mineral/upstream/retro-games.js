// RetroGL — An Arcade Inside. Eight miniature games that play themselves.
//
// Plain ECMAScript with no host APIs: the same file runs in the browser
// (FabGUI) and in Qt's JavaScript engine (mineralGL for KDE). The host calls
// step() with elapsed seconds and uploads `frame` as an RGBA texture:
//   R  palette index 0..3 scaled to 0, 85, 170, 255
//   G  phosphor trail, the decaying memory of lit pixels
//   A  255
// The material shader does the palette, pixel grid and CRT pass.

export const RETRO_WIDTH = 160;
export const RETRO_HEIGHT = 90;
export const retroGenres = ["shooter", "platformer", "racing", "dungeon", "pong", "survivors", "city", "artillery"];
export const RETRO_ROTATE = retroGenres.length;

const W = RETRO_WIDTH, H = RETRO_HEIGHT;
const TICK = 1 / 15;            // fixed simulation step, seconds
const ROTATE_AFTER = 40;        // seconds of game time per genre in rotation

function random(seed) {
  let state = (seed >>> 0) || 1;
  return function () {
    state = (state + 0x6d2b79f5) | 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const DIGITS = [0x7b6f, 0x2492, 0x73e7, 0x73cf, 0x5bc9, 0x79cf, 0x79ef, 0x7249, 0x7bef, 0x7bcf];

class Screen {
  constructor() { this.px = new Uint8Array(W * H); }
  clear(c) { this.px.fill(c); }
  set(x, y, c) {
    x |= 0; y |= 0;
    if (x >= 0 && x < W && y >= 0 && y < H) this.px[y * W + x] = c;
  }
  get(x, y) {
    x |= 0; y |= 0;
    return x >= 0 && x < W && y >= 0 && y < H ? this.px[y * W + x] : 0;
  }
  rect(x, y, w, h, c) {
    x |= 0; y |= 0; w |= 0; h |= 0;
    const x0 = Math.max(0, x), y0 = Math.max(0, y), x1 = Math.min(W, x + w), y1 = Math.min(H, y + h);
    for (let j = y0; j < y1; j++) this.px.fill(c, j * W + x0, j * W + Math.max(x0, x1));
  }
  line(x0, y0, x1, y1, c) {
    x0 |= 0; y0 |= 0; x1 |= 0; y1 |= 0;
    const dx = Math.abs(x1 - x0), dy = -Math.abs(y1 - y0), sx = x0 < x1 ? 1 : -1, sy = y0 < y1 ? 1 : -1;
    let err = dx + dy;
    for (let guard = 0; guard < 400; guard++) {
      this.set(x0, y0, c);
      if (x0 === x1 && y0 === y1) break;
      const e2 = 2 * err;
      if (e2 >= dy) { err += dy; x0 += sx; }
      if (e2 <= dx) { err += dx; y0 += sy; }
    }
  }
  // rows: array of strings, '#' lit, '+' mid tone, anything else transparent
  sprite(x, y, rows, c) {
    for (let j = 0; j < rows.length; j++) {
      const row = rows[j];
      for (let i = 0; i < row.length; i++) {
        const ch = row.charCodeAt(i);
        if (ch === 35) this.set(x + i, y + j, c);
        else if (ch === 43) this.set(x + i, y + j, 2);
      }
    }
  }
  number(x, y, value, c) {
    const text = String(Math.max(0, value | 0));
    for (let n = 0; n < text.length; n++) {
      const bits = DIGITS[text.charCodeAt(n) - 48];
      for (let b = 0; b < 15; b++)
        if (bits & (1 << (14 - b))) this.set(x + n * 4 + (b % 3), y + ((b / 3) | 0), c);
    }
  }
  burst(x, y, radius, c, rand) {
    for (let n = 0; n < radius * 4; n++) {
      const a = rand() * 6.283, r = rand() * radius;
      this.set(x + Math.cos(a) * r, y + Math.sin(a) * r, c);
    }
  }
}

// Each game: { tick(density), draw(screen) }. Density is 0..1.

function shooter(rand) {
  const stars = [];
  for (let i = 0; i < 40; i++) stars.push({ x: rand() * W, y: rand() * H, v: .3 + rand() * 1.2 });
  let ship = { x: W / 2, alive: 0 }, shots = [], foes = [], bombs = [], booms = [], score = 0, cool = 0, wave = 0;
  const SHIP = ["  #  ", " ### ", "##+##", "# # #"], FOE = ["# # #", " ### ", "#+#+#", " # # "];
  return {
    tick(density) {
      for (const s of stars) { s.y += s.v; if (s.y >= H) { s.y = 0; s.x = rand() * W; } }
      const want = 3 + Math.round(density * 11);
      if (foes.length < want && rand() < .12 + density * .2)
        foes.push({ x: 6 + rand() * (W - 12), y: -5, vx: (rand() - .5) * 1.6, vy: .25 + rand() * .45 + wave * .01 });
      for (const f of foes) {
        f.x += f.vx; f.y += f.vy;
        if (f.x < 3 || f.x > W - 8) f.vx = -f.vx;
        if (rand() < .012 + density * .02) bombs.push({ x: f.x + 2, y: f.y + 4 });
      }
      for (const b of bombs) b.y += 1.6;
      for (const s of shots) s.y -= 3;
      if (ship.alive < 0) ship.alive++;
      else {
        // Dodge the nearest bomb above the ship, otherwise line up a target.
        let threat = null, target = null;
        for (const b of bombs)
          if (b.y < H - 6 && b.y > H - 40 && Math.abs(b.x - ship.x) < 6 && (!threat || b.y > threat.y)) threat = b;
        for (const f of foes) if (f.y > 0 && (!target || f.y > target.y)) target = f;
        let move = 0;
        if (threat) move = threat.x >= ship.x ? -1 : 1;
        else if (target) move = Math.sign(target.x + 2 - ship.x);
        ship.x = Math.max(4, Math.min(W - 5, ship.x + move * 1.8));
        if (--cool <= 0 && target && Math.abs(target.x + 2 - ship.x) < 5) { shots.push({ x: ship.x, y: H - 10 }); cool = 4; }
      }
      for (const s of shots)
        for (const f of foes)
          if (!f.dead && !s.dead && Math.abs(s.x - f.x - 2) < 3.5 && Math.abs(s.y - f.y - 2) < 3.5) {
            f.dead = s.dead = true; score += 10; wave++; booms.push({ x: f.x + 2, y: f.y + 2, t: 6 });
          }
      for (const b of bombs)
        if (ship.alive >= 0 && Math.abs(b.x - ship.x) < 3 && Math.abs(b.y - (H - 7)) < 3) {
          b.dead = true; ship.alive = -30; booms.push({ x: ship.x, y: H - 7, t: 12 }); score = 0; wave = 0;
        }
      shots = shots.filter(s => !s.dead && s.y > -2);
      bombs = bombs.filter(b => !b.dead && b.y < H);
      foes = foes.filter(f => !f.dead && f.y < H + 2);
      for (const b of booms) b.t--;
      booms = booms.filter(b => b.t > 0);
    },
    draw(s) {
      s.clear(0);
      for (const st of stars) s.set(st.x, st.y, st.v > 1 ? 2 : 1);
      for (const f of foes) s.sprite(f.x, f.y, FOE, 3);
      for (const b of bombs) s.rect(b.x, b.y, 1, 2, 2);
      for (const sh of shots) s.rect(sh.x, sh.y, 1, 3, 3);
      if (ship.alive >= 0 || (ship.alive & 2)) s.sprite(ship.x - 2, H - 9, SHIP, 3);
      for (const b of booms) s.burst(b.x, b.y, 2 + (12 - b.t) * .5, b.t & 1 ? 3 : 2, rand);
      s.number(2, 2, score, 2);
    },
  };
}

function platformer(rand) {
  // Columns of ground height scroll left; the runner jumps gaps and steps.
  const cols = [];
  let last = 14, gap = 0, scroll = 0, coins = [], score = 0;
  const hero = { y: 0, vy: 0, ground: true, dead: 0 };
  function column() {
    if (gap > 0) { gap--; return 0; }
    if (rand() < .07) { gap = 2 + ((rand() * 4) | 0); return 0; }
    if (rand() < .16) last = Math.max(8, Math.min(30, last + (((rand() * 3) | 0) - 1) * 5));
    return last;
  }
  for (let i = 0; i < W / 4 + 2; i++) cols.push(i < 14 ? 14 : column());
  hero.y = H - 14 - 7;
  const RUN = [[" ## ", " ## ", "####", " ## ", " ## ", "#  #", "#  #"], [" ## ", " ## ", "####", " ## ", " ## ", " ## ", " # #"]];
  return {
    tick(density) {
      const speed = 2;
      scroll += speed;
      while (scroll >= 4) {
        scroll -= 4; cols.shift(); cols.push(column());
        if (rand() < .1 + density * .3) coins.push({ x: W + 4, y: H - last - 14 - rand() * 14 });
      }
      for (const c of coins) c.x -= speed;
      const hx = 28, at = Math.floor((hx + scroll) / 4), under = cols[at] || 0, ahead = cols[at + 2] || 0, far = cols[at + 4] || 0;
      const floor = H - under - 7;
      if (hero.dead > 0) { if (--hero.dead === 0) { hero.y = H - 40; hero.vy = 0; score = 0; } return; }
      if (hero.ground && (ahead === 0 || ahead > under || (far === 0 && ahead === 0))) { hero.vy = -4.4; hero.ground = false; }
      hero.vy += .45; hero.y += hero.vy;
      if (under > 0 && hero.y >= floor && hero.y - hero.vy <= floor + 3) { hero.y = floor; hero.vy = 0; hero.ground = true; }
      else hero.ground = false;
      if (hero.y > H + 4) hero.dead = 20;
      coins = coins.filter(c => {
        if (Math.abs(c.x - hx - 2) < 4 && Math.abs(c.y - hero.y - 3) < 6) { score++; return false; }
        return c.x > -4;
      });
    },
    draw(s) {
      s.clear(0);
      for (let i = 0; i < 6; i++) s.rect(((i * 31 - scroll * .25) % (W + 20) + W + 20) % (W + 20) - 10, 10 + (i * 7) % 18, 9, 2, 1);
      for (let i = 0; i < cols.length; i++) {
        const h = cols[i];
        if (!h) continue;
        s.rect(i * 4 - scroll, H - h, 4, h, 1);
        s.rect(i * 4 - scroll, H - h, 4, 2, 3);
      }
      for (const c of coins) { s.rect(c.x, c.y, 3, 3, 3); s.set(c.x + 1, c.y + 1, 0); }
      if (!hero.dead) s.sprite(28, hero.y, RUN[hero.ground ? (scroll >> 1) & 1 : 0], 3);
      s.number(2, 2, score, 2);
    },
  };
}

function racing(rand) {
  let offset = 0, bend = 0, target = 0, dash = 0, crash = 0, score = 0, cars = [];
  const me = { lane: 0 };
  const CAR = [" ## ", "####", " ## ", "####", " ## "];
  return {
    tick(density) {
      if (rand() < .03) target = (rand() - .5) * 60;
      bend += (target - bend) * .04;
      offset += (bend - offset) * .08;
      dash = (dash + 3) % 12;
      if (crash > 0) { if (--crash === 0) score = 0; return; }
      score++;
      if (rand() < .03 + density * .09 && cars.length < 2 + density * 6) cars.push({ lane: ((rand() * 3) | 0) - 1, y: -8, v: 1 + rand() * 1.4 });
      for (const c of cars) c.y += c.v;
      cars = cars.filter(c => c.y < H + 6);
      // Steer away from the nearest car ahead in our lane.
      let danger = null;
      for (const c of cars) if (Math.abs(c.lane - me.lane) < .6 && c.y < H - 14 && c.y > H - 52 && (!danger || c.y > danger.y)) danger = c;
      if (danger) {
        const options = [-1, 0, 1].filter(l => !cars.some(c => Math.abs(c.lane - l) < .6 && c.y > H - 60 && c.y < H - 8));
        const goal = options.length ? options.reduce((a, b) => Math.abs(b - me.lane) < Math.abs(a - me.lane) ? b : a) : me.lane;
        me.lane += Math.max(-.18, Math.min(.18, goal - me.lane));
      } else me.lane += Math.max(-.08, Math.min(.08, Math.round(me.lane) - me.lane));
      for (const c of cars) if (Math.abs(c.lane - me.lane) < .45 && Math.abs(c.y - (H - 12)) < 5) crash = 22;
    },
    draw(s) {
      s.clear(1);
      for (let y = 0; y < H; y++) {
        const t = y / H, half = 16 + t * 34, mid = W / 2 + offset * (1 - t) * (1 - t);
        s.rect(mid - half, y, half * 2, 1, 0);
        s.set(mid - half, y, 3); s.set(mid + half - 1, y, 3);
        if (((y + dash) % 12) < 6) { s.set(mid - half / 3, y, 2); s.set(mid + half / 3, y, 2); }
      }
      const laneX = (lane, y) => { const t = y / H; return W / 2 + offset * (1 - t) * (1 - t) + lane * (16 + t * 34) * .66; };
      for (const c of cars) s.sprite(laneX(c.lane, c.y) - 2, c.y, CAR, 2);
      if (!crash || (crash & 2)) s.sprite(laneX(me.lane, H - 12) - 2, H - 12, CAR, 3);
      if (crash) s.burst(laneX(me.lane, H - 12), H - 10, 6, 3, rand);
      s.number(2, 2, (score / 10) | 0, 3);
    },
  };
}

function dungeon(rand) {
  const T = 10, GW = W / T, GH = H / T;
  let walls, hero, monsters, loot, door, depth = 0, flash = 0;
  function free(x, y) { return x > 0 && y > 0 && x < GW - 1 && y < GH - 1 && !walls[y * GW + x]; }
  function room(density) {
    walls = new Uint8Array(GW * GH);
    for (let i = 0; i < 10; i++) {
      const x = 2 + ((rand() * (GW - 4)) | 0), y = 2 + ((rand() * (GH - 4)) | 0);
      walls[y * GW + x] = 1;
    }
    const spot = () => { for (let n = 0; n < 60; n++) { const x = 1 + ((rand() * (GW - 2)) | 0), y = 1 + ((rand() * (GH - 2)) | 0); if (free(x, y)) return { x, y }; } return { x: 1, y: 1 }; };
    hero = Object.assign(spot(), { hp: hero ? hero.hp : 6 });
    monsters = []; loot = [];
    for (let i = 0; i < 1 + Math.round(density * 5); i++) monsters.push(Object.assign(spot(), { hp: 2 }));
    for (let i = 0; i < 2; i++) loot.push(spot());
    door = spot();
  }
  // Breadth-first step from the hero toward the nearest goal cell.
  function stepToward(goals) {
    const seen = new Int16Array(GW * GH).fill(-1), queue = [hero.y * GW + hero.x];
    seen[queue[0]] = queue[0];
    for (let head = 0; head < queue.length; head++) {
      const at = queue[head], x = at % GW, y = (at / GW) | 0;
      if (goals.some(g => g.x === x && g.y === y) && at !== queue[0]) {
        let cell = at;
        while (seen[cell] !== queue[0]) cell = seen[cell];
        return { x: cell % GW, y: (cell / GW) | 0 };
      }
      for (const [dx, dy] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) {
        const nx = x + dx, ny = y + dy, n = ny * GW + nx;
        if (free(nx, ny) && seen[n] < 0) { seen[n] = at; queue.push(n); }
      }
    }
    return null;
  }
  let beat = 0;
  return {
    tick(density) {
      if (!walls) room(density);
      if (flash > 0) flash--;
      if (++beat % 3) return;
      const near = monsters.find(m => Math.abs(m.x - hero.x) + Math.abs(m.y - hero.y) === 1);
      if (near) { near.hp--; flash = 3; if (near.hp <= 0) monsters = monsters.filter(m => m !== near); }
      else {
        const goals = monsters.length ? monsters : loot.length ? loot : [door];
        const next = stepToward(goals);
        if (next && !monsters.some(m => m.x === next.x && m.y === next.y)) { hero.x = next.x; hero.y = next.y; }
        else if (!next) room(density);
      }
      loot = loot.filter(l => l.x !== hero.x || l.y !== hero.y);
      for (const m of monsters) {
        if (Math.abs(m.x - hero.x) + Math.abs(m.y - hero.y) === 1) { if (rand() < .35) { hero.hp--; flash = 4; } continue; }
        if (rand() < .4) {
          const dx = Math.sign(hero.x - m.x), dy = Math.sign(hero.y - m.y);
          const nx = m.x + (rand() < .5 ? dx : 0), ny = nx === m.x ? m.y + dy : m.y;
          if (free(nx, ny) && !(nx === hero.x && ny === hero.y) && !monsters.some(o => o !== m && o.x === nx && o.y === ny)) { m.x = nx; m.y = ny; }
        }
      }
      if (hero.hp <= 0) { depth = 0; hero = null; room(density); }
      else if (!monsters.length && !loot.length && hero.x === door.x && hero.y === door.y) { depth++; room(density); }
    },
    draw(s) {
      s.clear(0);
      if (!walls) return;
      for (let y = 0; y < GH; y++)
        for (let x = 0; x < GW; x++) {
          const wall = x === 0 || y === 0 || x === GW - 1 || y === GH - 1 || walls[y * GW + x];
          if (wall) { s.rect(x * T, y * T, T, T, 1); s.rect(x * T + 1, y * T + 1, T - 2, 3, 2); s.rect(x * T + 1, y * T + 5, T - 2, 4, 2); s.set(x * T + 5, y * T + 2, 1); }
          else s.set(x * T + 5, y * T + 5, 1);
        }
      s.rect(door.x * T + 2, door.y * T + 1, 6, 8, monsters.length || loot.length ? 1 : 3);
      for (const l of loot) s.sprite(l.x * T + 2, l.y * T + 3, [" #### ", "######", "#+##+#", "######"], 3);
      for (const m of monsters) s.sprite(m.x * T + 2, m.y * T + 2, ["#    #", " #### ", "#+##+#", "######", " #  # ", "#    #"], 2);
      s.sprite(hero.x * T + 2, hero.y * T + 1, ["  ##  ", "  ##  ", "######", "  ##  ", "  ##  ", " #  # ", " #  # "], flash & 1 ? 2 : 3);
      for (let i = 0; i < hero.hp; i++) s.rect(2 + i * 3, 2, 2, 2, 3);
      s.number(W - 10, 2, depth, 3);
    },
  };
}

function pong(rand) {
  const ball = { x: W / 2, y: H / 2, vx: 2, vy: 1 }, pads = [H / 2, H / 2], score = [0, 0], aim = [0, 0];
  const serve = side => { ball.x = W / 2; ball.y = 10 + rand() * (H - 20); ball.vx = side * 2; ball.vy = (rand() - .5) * 3; };
  return {
    tick() {
      ball.x += ball.vx; ball.y += ball.vy;
      if (ball.y < 2 || ball.y > H - 3) { ball.vy = -ball.vy; ball.y = Math.max(2, Math.min(H - 3, ball.y)); }
      for (let p = 0; p < 2; p++) {
        // Each player tracks the ball only while it approaches, with an error
        // that is redrawn on every return so rallies end.
        const coming = p === 0 ? ball.vx < 0 : ball.vx > 0;
        const want = coming ? ball.y + aim[p] : H / 2;
        pads[p] += Math.max(-2.1, Math.min(2.1, want - pads[p]));
        pads[p] = Math.max(8, Math.min(H - 8, pads[p]));
        const x = p === 0 ? 6 : W - 7;
        if (Math.abs(ball.x - x) < 2 && Math.abs(ball.y - pads[p]) < 8 && coming) {
          ball.vx = -ball.vx * 1.04; ball.vy += (ball.y - pads[p]) * .22; aim[1 - p] = (rand() - .5) * 20;
          ball.vx = Math.max(-4.5, Math.min(4.5, ball.vx));
        }
      }
      if (ball.x < 0) { score[1]++; serve(-1); } else if (ball.x > W) { score[0]++; serve(1); }
      if (score[0] > 9 || score[1] > 9) score[0] = score[1] = 0;
    },
    draw(s) {
      s.clear(0);
      for (let y = 2; y < H; y += 6) s.rect(W / 2, y, 1, 3, 1);
      s.rect(5, pads[0] - 7, 2, 14, 3); s.rect(W - 7, pads[1] - 7, 2, 14, 3);
      s.rect(ball.x - 1, ball.y - 1, 3, 3, 3);
      s.number(W / 2 - 14, 4, score[0], 2); s.number(W / 2 + 11, 4, score[1], 2);
    },
  };
}

function survivors(rand) {
  let hero, foes, shots, gems, time, level, booms;
  function reset() { hero = { x: W / 2, y: H / 2, hp: 5, hurt: 0 }; foes = []; shots = []; gems = []; booms = []; time = 0; level = 0; }
  reset();
  return {
    tick(density) {
      time++;
      const cap = 6 + Math.round((10 + density * 70) * Math.min(1, time / 600));
      for (let n = 0; n < 1 + cap / 20 && foes.length < cap; n++) {
        const side = (rand() * 4) | 0;
        foes.push({ x: side < 2 ? rand() * W : side === 2 ? -3 : W + 3, y: side >= 2 ? rand() * H : side === 0 ? -3 : H + 3, big: rand() < .08 });
      }
      // Drift away from the crowd's centre of mass, toward loot when it is safe.
      let cx = 0, cy = 0, near = null, nd = 1e9;
      for (const f of foes) {
        const d = (f.x - hero.x) * (f.x - hero.x) + (f.y - hero.y) * (f.y - hero.y);
        if (d < 900) { cx += (hero.x - f.x) / (d + 4); cy += (hero.y - f.y) / (d + 4); }
        if (d < nd) { nd = d; near = f; }
      }
      const gem = gems[0];
      if (gem && nd > 500) { cx += Math.sign(gem.x - hero.x) * .05; cy += Math.sign(gem.y - hero.y) * .05; }
      cx += (W / 2 - hero.x) * .0006; cy += (H / 2 - hero.y) * .0006;
      const len = Math.hypot(cx, cy) || 1;
      hero.x = Math.max(4, Math.min(W - 5, hero.x + cx / len * 1.1));
      hero.y = Math.max(4, Math.min(H - 5, hero.y + cy / len * 1.1));
      if (near && time % Math.max(2, 6 - level) === 0) {
        const d = Math.sqrt(nd) || 1;
        shots.push({ x: hero.x, y: hero.y, vx: (near.x - hero.x) / d * 3.4, vy: (near.y - hero.y) / d * 3.4, life: 30 });
      }
      for (const s of shots) { s.x += s.vx; s.y += s.vy; s.life--; }
      const orbit = time * .22, blades = 1 + Math.min(4, level);
      for (const f of foes) {
        const d = Math.hypot(hero.x - f.x, hero.y - f.y) || 1, v = f.big ? .35 : .6;
        f.x += (hero.x - f.x) / d * v; f.y += (hero.y - f.y) / d * v;
        for (const s of shots) if (s.life > 0 && Math.abs(s.x - f.x) < 3 && Math.abs(s.y - f.y) < 3) { s.life = 0; f.dead = true; }
        for (let b = 0; b < blades; b++) {
          const a = orbit + b * 6.283 / blades;
          if (Math.abs(hero.x + Math.cos(a) * 13 - f.x) < 3 && Math.abs(hero.y + Math.sin(a) * 13 - f.y) < 3) f.dead = true;
        }
        if (!f.dead && d < 3.5 && hero.hurt <= 0) { hero.hp--; hero.hurt = 12; f.dead = true; }
        if (f.dead) { booms.push({ x: f.x, y: f.y, t: 4 }); if (rand() < .3) gems.push({ x: f.x, y: f.y }); }
      }
      foes = foes.filter(f => !f.dead);
      shots = shots.filter(s => s.life > 0);
      gems = gems.filter(g => { if (Math.abs(g.x - hero.x) < 5 && Math.abs(g.y - hero.y) < 5) { level = Math.min(5, level + .2); return false; } return true; }).slice(-30);
      for (const b of booms) b.t--;
      booms = booms.filter(b => b.t > 0);
      if (hero.hurt > 0) hero.hurt--;
      if (hero.hp <= 0) reset();
    },
    draw(s) {
      s.clear(0);
      for (let i = 0; i < 24; i++) s.set((i * 53) % W, (i * 37) % H, 1);
      for (const g of gems) s.set(g.x, g.y, 2);
      for (const f of foes) f.big ? s.rect(f.x - 2, f.y - 2, 5, 5, 2) : s.rect(f.x - 1, f.y - 1, 3, 3, 2);
      for (const b of booms) s.burst(b.x, b.y, 3, 3, rand);
      for (const sh of shots) s.set(sh.x, sh.y, 3);
      const blades = 1 + Math.min(4, level | 0);
      for (let b = 0; b < blades; b++) { const a = time * .22 + b * 6.283 / blades; s.rect(hero.x + Math.cos(a) * 13 - 1, hero.y + Math.sin(a) * 13 - 1, 2, 2, 3); }
      if (!(hero.hurt & 2)) s.sprite(hero.x - 2, hero.y - 3, [" ### ", " ### ", "#####", " ### ", " # # "], 3);
      for (let i = 0; i < hero.hp; i++) s.rect(2 + i * 3, 2, 2, 2, 3);
      s.number(W - 18, 2, (time / 15) | 0, 2);
    },
  };
}

function city(rand) {
  const N = 20, CW = W / N, lots = [];
  for (let i = 0; i < N; i++) lots.push({ h: 0, max: 12 + rand() * 50, lit: rand() * 65536 | 0, fire: 0 });
  let cars = [], disaster = null, clock = 0, population = 0;
  return {
    tick(density) {
      clock++;
      for (const lot of lots) {
        if (lot.fire > 0) { lot.fire--; if (rand() < .3) lot.h = Math.max(0, lot.h - 1); continue; }
        if (lot.h < lot.max && rand() < .05 + density * .08) lot.h++;
        if (rand() < .02) lot.lit ^= 1 << ((rand() * 16) | 0);
      }
      population = lots.reduce((sum, lot) => sum + (lot.h | 0), 0);
      if (rand() < .1 + density * .25 && cars.length < 3 + density * 12) cars.push({ x: rand() < .5 ? -3 : W + 3, v: 0 });
      for (const c of cars) { if (!c.v) c.v = c.x < 0 ? 1 + rand() : -1 - rand(); c.x += c.v; }
      cars = cars.filter(c => c.x > -6 && c.x < W + 6);
      if (!disaster && clock > 200 && rand() < .004 + density * .006) {
        const kind = (rand() * 3) | 0;
        disaster = kind === 0 ? { kind, x: rand() * W, y: -4, vx: (rand() - .5) * 2, vy: 2.2 }
          : kind === 1 ? { kind, x: -8, y: 8 + rand() * 14, vx: 1.2, t: 0 }
          : { kind, x: rand() < .5 ? -8 : W + 8, y: H - 26, vx: 0, t: 0 };
        if (disaster.kind === 2) disaster.vx = disaster.x < 0 ? .6 : -.6;
      }
      if (disaster) {
        const d = disaster; d.x += d.vx; d.t = (d.t || 0) + 1;
        const lot = lots[Math.max(0, Math.min(N - 1, (d.x / CW) | 0))];
        if (d.kind === 0) {
          d.y += d.vy;
          if (d.y >= H - 8 - lot.h) { for (let i = -1; i <= 1; i++) { const hit = lots[((d.x / CW) | 0) + i]; if (hit) { hit.h *= .3; hit.fire = 40; } } disaster = null; }
        } else if (d.kind === 1) {
          if (d.t % 14 === 0 && lot.h > 4) { lot.h -= 6; lot.fire = 20; }
        } else if (lot.h > 2 && d.x > 0 && d.x < W) { lot.h -= 1.5; lot.fire = Math.max(lot.fire, 8); }
        if (disaster && (d.x < -12 || d.x > W + 12)) disaster = null;
      }
    },
    draw(s) {
      s.clear(0);
      for (let i = 0; i < 18; i++) s.set((i * 67) % W, (i * 29) % 30, 1);
      for (let i = 0; i < N; i++) {
        const lot = lots[i], h = lot.h | 0, x = i * CW, top = H - 8 - h;
        if (h > 0) {
          s.rect(x + 1, top, CW - 2, h, 1);
          for (let y = top + 2, row = 0; y < H - 10; y += 4, row++)
            for (let wx = 0; wx < 2; wx++) if (lot.lit & (1 << ((row * 2 + wx) & 15))) s.rect(x + 2 + wx * 3, y, 2, 2, 3);
        }
        if (lot.fire > 0) s.burst(x + CW / 2, top - 1, 4, lot.fire & 1 ? 3 : 2, rand);
      }
      s.rect(0, H - 8, W, 8, 1); s.rect(0, H - 8, W, 1, 2);
      for (let x = (clock >> 1) % 8; x < W; x += 8) s.rect(x, H - 4, 3, 1, 2);
      for (const c of cars) s.rect(c.x, c.v > 0 ? H - 7 : H - 3, 3, 2, 3);
      if (disaster) {
        const d = disaster;
        if (d.kind === 0) { s.rect(d.x - 1, d.y - 1, 3, 3, 3); s.line(d.x, d.y, d.x - d.vx * 4, d.y - 8, 2); }
        else if (d.kind === 1) { s.sprite(d.x - 5, d.y, ["   ####   ", " ######## ", "##+#+#+#+#", "  ######  "], 3); if (d.t % 14 < 5) s.line(d.x, d.y + 4, d.x, H - 10, 2); }
        else s.sprite(d.x - 5, d.y, ["  ####    ", " ##+###   ", " #######  ", "  ####### ", " #########", " ## ### ##", " ##  ##   ", "###  ###  "], 3);
      }
      s.number(2, 2, population, 2);
    },
  };
}

function artillery(rand) {
  let ground, tanks, shell, turn, wind, pause, craters, wins = [0, 0];
  function reset() {
    ground = new Float32Array(W);
    const a = rand() * 6, b = rand() * 6, base = 30 + rand() * 12;
    for (let x = 0; x < W; x++) ground[x] = base + Math.sin(x * .05 + a) * 11 + Math.sin(x * .13 + b) * 5;
    tanks = [{ x: 14 + ((rand() * 22) | 0), alive: true, err: 0 }, { x: W - 15 - ((rand() * 22) | 0), alive: true, err: 0 }];
    shell = null; turn = (rand() * 2) | 0; wind = (rand() - .5) * .05; pause = 14; craters = [];
  }
  reset();
  const top = x => H - ground[Math.max(0, Math.min(W - 1, x | 0))];
  return {
    tick(density) {
      for (const c of craters) c.t--;
      craters = craters.filter(c => c.t > 0);
      if (shell) {
        for (let n = 0; n < 2 && shell; n++) {
          shell.vx += wind; shell.vy += .09; shell.x += shell.vx; shell.y += shell.vy;
          if (shell.x < 0 || shell.x >= W || shell.y > H) {
            tanks[shell.by].err -= .12;   // flew off the field: use less power
            shell = null;
            break;
          }
          if (shell.y >= top(shell.x)) {
            const cx = shell.x | 0, r = 5 + Math.round(density * 5);
            for (let x = cx - r; x <= cx + r; x++) if (x >= 0 && x < W) ground[x] = Math.max(3, ground[x] - Math.sqrt(r * r - (x - cx) * (x - cx)) * .8);
            craters.push({ x: cx, y: shell.y, t: 8, r });
            for (let t = 0; t < 2; t++) if (Math.abs(tanks[t].x - cx) <= r) { tanks[t].alive = false; wins[1 - t]++; pause = 40; }
            // The shooter corrects its aim by where the shell landed.
            const foe = tanks[1 - shell.by];
            tanks[shell.by].err += (foe.x - cx) * (shell.by ? -1 : 1) * .006;
            shell = null;
          }
        }
        if (!shell && pause < 10) { turn = 1 - turn; pause = 10; }
        return;
      }
      if (--pause > 0) return;
      if (!tanks[0].alive || !tanks[1].alive) { if (wins[0] > 9 || wins[1] > 9) wins = [0, 0]; reset(); return; }
      const me = tanks[turn], foe = tanks[1 - turn], dir = Math.sign(foe.x - me.x);
      // Flat-ground ballistic estimate at 45 degrees, plus a learned error.
      const power = Math.sqrt(Math.abs(foe.x - me.x) * .09) * (1 + me.err + (rand() - .5) * .16);
      shell = { x: me.x, y: top(me.x) - 4, vx: dir * power * .707, vy: -power * .707, by: turn };
    },
    draw(s) {
      s.clear(0);
      for (let x = 0; x < W; x++) { const y = top(x); s.rect(x, y, 1, H - y, 1); s.set(x, y, 2); }
      for (let t = 0; t < 2; t++) {
        const tank = tanks[t], y = top(tank.x);
        if (tank.alive) { s.rect(tank.x - 3, y - 3, 7, 3, 3); s.rect(tank.x - 1, y - 5, 3, 2, 3); s.line(tank.x, y - 5, tank.x + (t ? -4 : 4), y - 8, 3); }
        else s.burst(tank.x, y - 3, 7, 3, rand);
        s.number(t ? W - 8 : 2, 2, wins[t], 2);
      }
      for (const c of craters) s.burst(c.x, c.y, c.r, c.t & 1 ? 3 : 2, rand);
      if (shell) s.rect(shell.x, shell.y, 2, 2, 3);
      const arrow = Math.round(wind * 200);
      s.line(W / 2, 4, W / 2 + arrow, 4, 2); s.set(W / 2 + arrow, 3, 2); s.set(W / 2 + arrow, 5, 2);
    },
  };
}

const GAMES = [shooter, platformer, racing, dungeon, pong, survivors, city, artillery];

// settings: { genre: 0..7 or RETRO_ROTATE, speed: 0..3, density: 0..1 }
export function createArcade(seed) {
  const rand = random(seed || 1);
  const screen = new Screen();
  const frame = new Uint8Array(W * H * 4);
  for (let i = 3; i < frame.length; i += 4) frame[i] = 255;
  let genre = -1, game = null, debt = 0, played = 0, wipe = 0;
  function start(index) { genre = index; game = GAMES[index](rand); played = 0; wipe = H; }
  function publish() {
    const px = screen.px;
    for (let i = 0, o = 0; i < px.length; i++, o += 4) {
      const y = (i / W) | 0, value = wipe > 0 && y >= H - wipe ? 0 : px[i];
      frame[o] = value * 85;
      frame[o + 1] = Math.max(value >= 2 ? 255 : 0, (frame[o + 1] * .8) | 0);
    }
  }
  return {
    frame,
    width: W,
    height: H,
    get genre() { return genre; },
    // Returns true when the frame changed.
    step(seconds, settings) {
      const wanted = settings.genre >= 0 && settings.genre < GAMES.length ? settings.genre : -1;
      if (!game || (wanted >= 0 && wanted !== genre)) start(wanted >= 0 ? wanted : (rand() * GAMES.length) | 0);
      debt += Math.min(.5, Math.max(0, seconds)) * settings.speed;
      let changed = false;
      for (let guard = 0; debt >= TICK && guard < 8; guard++) {
        debt -= TICK; played += TICK;
        if (wipe > 0) wipe -= 6;
        game.tick(Math.max(0, Math.min(1, settings.density)));
        changed = true;
      }
      if (debt >= TICK) debt = 0;
      if (wanted < 0 && played > ROTATE_AFTER) start((genre + 1 + ((rand() * (GAMES.length - 1)) | 0)) % GAMES.length);
      if (changed) { game.draw(screen); publish(); }
      return changed;
    },
  };
}
