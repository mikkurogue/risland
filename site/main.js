import * as THREE from 'three';
import { RoomEnvironment } from 'three/addons/environments/RoomEnvironment.js';
import { EffectComposer } from 'three/addons/postprocessing/EffectComposer.js';
import { RenderPass } from 'three/addons/postprocessing/RenderPass.js';
import { UnrealBloomPass } from 'three/addons/postprocessing/UnrealBloomPass.js';
import { OutputPass } from 'three/addons/postprocessing/OutputPass.js';

const reduceMotion = matchMedia('(prefers-reduced-motion: reduce)').matches;

// ------------------------------------------------------------------ spring
// The same damped spring as src/spring.rs: a response time and a damping
// fraction, integrated with semi-implicit Euler in steps of at most 1/240 s.
class Spring {
  constructor(value, response, damping, epsilon = 0.05) {
    this.value = value; this.target = value; this.velocity = 0; this.epsilon = epsilon;
    this.configure(response, damping);
  }
  configure(response, damping) {
    const omega = (2 * Math.PI) / response;
    this.stiffness = omega * omega;
    this.damping = 2 * damping * omega;
  }
  settled() {
    return Math.abs(this.value - this.target) < this.epsilon && Math.abs(this.velocity) < this.epsilon * 10;
  }
  step(dt) {
    if (this.settled()) { this.value = this.target; this.velocity = 0; return; }
    let rem = Math.min(dt, 0.1);
    while (rem > 0) {
      const h = Math.min(rem, 1 / 240);
      const a = -this.stiffness * (this.value - this.target) - this.damping * this.velocity;
      this.velocity += a * h;
      this.value += this.velocity * h;
      rem -= h;
    }
  }
}

// The island's shape springs (SHAPE_RESPONSE, SHAPE_DAMPING in src/island/mod.rs).
const SHAPE_RESPONSE = 0.34;
const SHAPE_DAMPING = 0.8;

// ------------------------------------------------------------------ 2D drawing
const COL = {
  green: 'rgb(51,214,74)', red: 'rgb(255,69,59)', orange: 'rgb(255,158,10)',
  blue: 'rgb(10,133,255)', indigo: 'rgb(94,92,230)',
};
const white = (a) => `rgba(255,255,255,${a})`;
const font = (size, weight = 500) => `${weight} ${size}px "JetBrains Mono", ui-monospace, monospace`;

function text(c, s, x, y, size, weight, color, align = 'left') {
  c.font = font(size, weight); c.fillStyle = color; c.textAlign = align; c.textBaseline = 'middle';
  c.fillText(s, x, y);
  return c.measureText(s).width;
}
function fit(c, s, max) {
  if (c.measureText(s).width <= max) return s;
  while (s.length && c.measureText(s + '…').width > max) s = s.slice(0, -1);
  return s + '…';
}
function rr(c, x, y, w, h, r, fill) { c.beginPath(); c.roundRect(x, y, w, h, r); c.fillStyle = fill; c.fill(); }
function circle(c, x, y, r, fill) { c.beginPath(); c.arc(x, y, r, 0, Math.PI * 2); c.fillStyle = fill; c.fill(); }
function strokeStyle(c, col, lw) { c.strokeStyle = col; c.lineWidth = lw; c.lineCap = 'round'; c.lineJoin = 'round'; }

const REX_MARK = [
  [[-0.145, -0.495], [[-0.161,-0.487,-0.167,-0.474,-0.170,-0.440], [-0.173,-0.405,-0.177,-0.393,-0.188,-0.382], [-0.198,-0.372,-0.204,-0.370,-0.221,-0.370], [-0.237,-0.370,-0.241,-0.371,-0.272,-0.383], [-0.312,-0.398,-0.332,-0.398,-0.348,-0.381], [-0.357,-0.371,-0.358,-0.366,-0.358,-0.349], [-0.357,-0.334,-0.357,-0.334,-0.349,-0.311], [-0.336,-0.270,-0.337,-0.253,-0.354,-0.237], [-0.365,-0.226,-0.378,-0.222,-0.408,-0.219], [-0.448,-0.215,-0.459,-0.213,-0.470,-0.205], [-0.482,-0.197,-0.487,-0.186,-0.487,-0.168], [-0.487,-0.150,-0.481,-0.139,-0.456,-0.118], [-0.432,-0.098,-0.425,-0.091,-0.419,-0.085], [-0.401,-0.061,-0.401,-0.033,-0.420,-0.013], [-0.427,-0.006,-0.429,-0.005,-0.455,0.012], [-0.480,0.029,-0.484,0.036,-0.484,0.058], [-0.484,0.072,-0.484,0.072,-0.481,0.080], [-0.472,0.097,-0.462,0.103,-0.420,0.119], [-0.386,0.131,-0.373,0.145,-0.373,0.168], [-0.373,0.185,-0.379,0.194,-0.405,0.214], [-0.425,0.228,-0.429,0.236,-0.428,0.257], [-0.428,0.272,-0.425,0.277,-0.414,0.288], [-0.402,0.301,-0.383,0.312,-0.355,0.322], [-0.347,0.325,-0.341,0.328,-0.340,0.329], [-0.340,0.330,-0.336,0.338,-0.331,0.348], [-0.291,0.430,-0.216,0.484,-0.125,0.498], [-0.109,0.500,-0.070,0.500,-0.054,0.497], [0.035,0.484,0.112,0.427,0.152,0.345], [0.162,0.325,0.164,0.320,0.164,0.309], [0.164,0.309,0.164,0.300,0.164,0.300], [0.164,0.300,0.135,0.299,0.135,0.299], [0.086,0.298,0.042,0.293,-0.011,0.281], [-0.045,0.273,-0.056,0.270,-0.058,0.266], [-0.065,0.257,-0.062,0.253,-0.044,0.252], [-0.003,0.249,0.007,0.249,0.026,0.246], [0.088,0.240,0.153,0.228,0.186,0.217], [0.334,0.170,0.448,0.061,0.479,-0.059], [0.486,-0.087,0.487,-0.097,0.487,-0.128], [0.487,-0.159,0.486,-0.168,0.480,-0.191], [0.436,-0.368,0.219,-0.474,-0.018,-0.435], [-0.027,-0.434,-0.035,-0.433,-0.036,-0.433], [-0.037,-0.433,-0.040,-0.437,-0.044,-0.441], [-0.057,-0.459,-0.084,-0.482,-0.101,-0.491], [-0.116,-0.498,-0.135,-0.500,-0.145,-0.495]]],
  [[-0.110, -0.019], [[-0.055,0.001,-0.033,0.090,-0.073,0.133], [-0.109,0.170,-0.168,0.142,-0.184,0.080], [-0.196,0.034,-0.176,-0.012,-0.141,-0.021], [-0.133,-0.023,-0.117,-0.021,-0.110,-0.019]]],
];

// ------------------------------------------------------------------ glyphs
// Ports of src/icons.rs and src/icons/rex.rs: every glyph fits an s × s box
// centred on (x, y). GPUI's PathBuilder arcs are SVG arcs, so the paths are
// built as SVG path data.
const TAU = Math.PI * 2;
const K = Math.SQRT1_2;

function fillPath(c, d, col, rule = 'nonzero') { c.fillStyle = col; c.fill(new Path2D(d), rule); }
function strokePath(c, d, w, col) {
  c.strokeStyle = col; c.lineWidth = w; c.lineCap = 'butt'; c.lineJoin = 'miter';
  c.stroke(new Path2D(d));
}
function line(c, x0, y0, x1, y1, w, col) { strokePath(c, `M${x0} ${y0}L${x1} ${y1}`, w, col); }
function polyAbs(c, pts, col) { fillPath(c, 'M' + pts.map(([x, y]) => `${x} ${y}`).join('L') + 'Z', col); }
// A stroked border drawn inside its bounds, like a GPUI quad border.
function border(c, x, y, w, h, r, bw, col) {
  c.beginPath(); c.roundRect(x + bw / 2, y + bw / 2, w - bw, h - bw, Math.max(0, r - bw / 2));
  c.strokeStyle = col; c.lineWidth = bw; c.stroke();
}
// An arc around (cx, cy) from a0 to a1, in radians clockwise from the top.
function arc(c, cx, cy, r, a0, a1, w, col) {
  const at = (a) => `${cx + r * Math.sin(a)} ${cy - r * Math.cos(a)}`;
  const large = Math.abs(a1 - a0) > Math.PI ? 1 : 0, sweep = a1 > a0 ? 1 : 0;
  strokePath(c, `M${at(a0)}A${r} ${r} 0 ${large} ${sweep} ${at(a1)}`, w, col);
}

const icon = {
  play(c, x, y, s, col) {
    const h = s * 0.5;
    polyAbs(c, [[x - h * 0.75, y - h], [x + h, y], [x - h * 0.75, y + h]], col);
  },
  pause(c, x, y, s, col) {
    const w = s * 0.28, gap = s * 0.2;
    rr(c, x - gap / 2 - w, y - s / 2, w, s, s * 0.06, col);
    rr(c, x + gap / 2, y - s / 2, w, s, s * 0.06, col);
  },
  skip(c, x, y, s, forward, col) {
    const dir = forward ? 1 : -1, hh = s * 0.34, w = s * 0.5;
    for (const start of [-w, 0]) {
      const base = x + dir * start, tip = x + dir * (start + w);
      polyAbs(c, [[base, y - hh], [tip, y], [base, y + hh]], col);
    }
  },
  speaker(c, x, y, s, level, col) {
    polyAbs(c, [[x - 0.5 * s, y - 0.17 * s], [x - 0.3 * s, y - 0.17 * s], [x - 0.06 * s, y - 0.4 * s],
      [x - 0.06 * s, y + 0.4 * s], [x - 0.3 * s, y + 0.17 * s], [x - 0.5 * s, y + 0.17 * s]], col);
    const ox = x - 0.06 * s;
    for (const [threshold, radius] of [[0, 0.22], [0.5, 0.42]]) {
      if (level <= threshold) continue;
      const r = radius * s;
      strokePath(c, `M${ox + r * K} ${y - r * K}A${r} ${r} 0 0 1 ${ox + r * K} ${y + r * K}`, 0.09 * s, col);
    }
  },
  bolt(c, x, y, s, col) {
    polyAbs(c, [[0.1, -0.5], [-0.3, 0.08], [-0.02, 0.08], [-0.1, 0.5], [0.3, -0.08], [0.02, -0.08]]
      .map(([px, py]) => [x + px * s, y + py * s]), col);
  },
  keyboard(c, x, y, s, col) {
    border(c, x - 0.46 * s, y - 0.3 * s, 0.92 * s, 0.6 * s, 0.1 * s, 0.07 * s, col);
    const k = 0.1 * s;
    for (let row = 0; row < 2; row++) for (let colI = 0; colI < 4; colI++) {
      rr(c, x - 0.3 * s + colI * 0.2 * s - k / 2, y - 0.15 * s + row * 0.15 * s - k / 2, k, k, k * 0.2, col);
    }
    rr(c, x - 0.2 * s, y + 0.13 * s, 0.4 * s, 0.07 * s, 0.03 * s, col);
  },
  workspaces(c, x, y, s, col) {
    const cell = s * 0.38, gap = s * 0.12;
    for (const [dx, dy] of [[0, 0], [1, 0], [0, 1], [1, 1]]) {
      rr(c, x - cell - gap / 2 + dx * (cell + gap), y - cell - gap / 2 + dy * (cell + gap), cell, cell, cell * 0.25, col);
    }
  },
  battery(c, x, y, s, level, outline, fillCol) {
    const w = 0.86 * s, h = 0.44 * s, x0 = x - 0.5 * s, y0 = y - h / 2, b = 0.06 * s;
    border(c, x0, y0, w, h, 0.12 * s, b, outline);
    rr(c, x0 + w + b * 0.5, y - 0.09 * s, 0.07 * s, 0.18 * s, 0.03 * s, outline);
    const pad = b * 2, iw = (w - 2 * pad) * Math.min(1, Math.max(0, level));
    if (iw > 0.5) rr(c, x0 + pad, y0 + pad, iw, h - 2 * pad, 0.05 * s, fillCol);
  },
  power(c, x, y, s, col) {
    arc(c, x, y + 0.04 * s, 0.36 * s, 0.75, TAU - 0.75, 0.11 * s, col);
    line(c, x, y - 0.46 * s, x, y - 0.02 * s, 0.11 * s, col);
  },
  bell(c, x, y, s, col) {
    fillPath(c, `M${x - 0.4 * s} ${y + 0.24 * s}L${x - 0.3 * s} ${y + 0.08 * s}L${x - 0.3 * s} ${y - 0.08 * s}` +
      `A${0.3 * s} ${0.32 * s} 0 0 1 ${x + 0.3 * s} ${y - 0.08 * s}L${x + 0.3 * s} ${y + 0.08 * s}L${x + 0.4 * s} ${y + 0.24 * s}Z`, col);
    circle(c, x, y + 0.34 * s, 0.1 * s, col);
  },
  moon(c, x, y, s, col) {
    const outer = 0.4 * s, inner = 0.32 * s, d = 0.26 * s;
    const a = (outer * outer - inner * inner + d * d) / (2 * d);
    const h = Math.sqrt(outer * outer - a * a);
    const mx = x + a * K, my = y - a * K;
    const p1 = `${mx + h * K} ${my + h * K}`, p2 = `${mx - h * K} ${my - h * K}`;
    fillPath(c, `M${p1}A${outer} ${outer} 0 1 1 ${p2}A${inner} ${inner} 0 0 0 ${p1}Z`, col);
  },
  timer(c, x, y, s, col) {
    const cy = y + 0.06 * s, r = 0.34 * s, w = 0.1 * s;
    arc(c, x, cy, r, 0, Math.PI, w, col);
    arc(c, x, cy, r, Math.PI, TAU, w, col);
    line(c, x, cy - r, x, cy - r - 0.1 * s, w, col);
    line(c, x - 0.12 * s, cy - r - 0.12 * s, x + 0.12 * s, cy - r - 0.12 * s, w, col);
    line(c, x, cy, x + 0.14 * s, cy - 0.14 * s, w, col);
  },
  mic(c, x, y, s, col) {
    rr(c, x - 0.15 * s, y - 0.46 * s, 0.3 * s, 0.56 * s, 0.15 * s, col);
    arc(c, x, y - 0.06 * s, 0.27 * s, Math.PI / 2, 1.5 * Math.PI, 0.1 * s, col);
    line(c, x, y + 0.21 * s, x, y + 0.42 * s, 0.1 * s, col);
  },
  camera(c, x, y, s, col) {
    rr(c, x - 0.46 * s, y - 0.26 * s, 0.6 * s, 0.52 * s, 0.1 * s, col);
    polyAbs(c, [[x + 0.18 * s, y - 0.06 * s], [x + 0.46 * s, y - 0.24 * s], [x + 0.46 * s, y + 0.24 * s], [x + 0.18 * s, y + 0.06 * s]], col);
  },
  screen(c, x, y, s, col) {
    rr(c, x - 0.46 * s, y - 0.38 * s, 0.92 * s, 0.6 * s, 0.08 * s, col);
    line(c, x, y + 0.22 * s, x, y + 0.38 * s, 0.1 * s, col);
    line(c, x - 0.2 * s, y + 0.4 * s, x + 0.2 * s, y + 0.4 * s, 0.1 * s, col);
  },
  bluetooth(c, x, y, s, col) {
    strokePath(c, `M${x - 0.22 * s} ${y - 0.2 * s}L${x + 0.2 * s} ${y + 0.2 * s}L${x} ${y + 0.42 * s}` +
      `L${x} ${y - 0.42 * s}L${x + 0.2 * s} ${y - 0.2 * s}L${x - 0.22 * s} ${y + 0.2 * s}`, 0.09 * s, col);
  },
  close(c, x, y, s, col) {
    const h = 0.32 * s;
    line(c, x - h, y - h, x + h, y + h, 0.12 * s, col);
    line(c, x + h, y - h, x - h, y + h, 0.12 * s, col);
  },
  chevron(c, x, y, s, back, col) {
    const d = back ? -1 : 1;
    strokePath(c, `M${x - 0.15 * s * d} ${y - 0.3 * s}L${x + 0.15 * s * d} ${y}L${x - 0.15 * s * d} ${y + 0.3 * s}`, 0.13 * s, col);
  },
  rex(c, x, y, s, col) {
    let d = '';
    for (const [[x0, y0], segs] of REX_MARK) {
      d += `M${x + x0 * s} ${y + y0 * s}`;
      for (const [x1, y1, x2, y2, ex, ey] of segs) {
        d += `C${x + x1 * s} ${y + y1 * s} ${x + x2 * s} ${y + y2 * s} ${x + ex * s} ${y + ey * s}`;
      }
      d += 'Z';
    }
    fillPath(c, d, col, 'evenodd');
  },
};

// The media level bars (bars_element in src/island/views/media.rs): four
// rounded bars centred in a w × h box, here driven by a few sines.
function bars(c, x, y, h, t, col) {
  const bw = Math.max(h * 0.17, 2.5), gap = bw * 0.8, total = 4 * bw + 3 * gap;
  for (let i = 0; i < 4; i++) {
    const level = 0.25 + 0.75 * Math.abs(Math.sin(t * (2.7 + i * 1.1) + i * 1.9));
    const bh = Math.max(h * level, bw);
    rr(c, x - total / 2 + i * (bw + gap), y - bh / 2, bw, bh, bw / 2, col);
  }
}

// A generic contact picture: a person on a gradient.
function avatar(c, x, y, r) {
  const g = c.createLinearGradient(x - r, y - r, x + r, y + r);
  g.addColorStop(0, '#8e8e93'); g.addColorStop(1, '#5a5a5f');
  c.save();
  c.beginPath(); c.arc(x, y, r, 0, TAU); c.fillStyle = g; c.fill(); c.clip();
  circle(c, x, y - r * 0.18, r * 0.36, white(0.92));
  c.beginPath(); c.ellipse(x, y + r * 0.78, r * 0.68, r * 0.52, 0, 0, TAU); c.fillStyle = white(0.92); c.fill();
  c.restore();
}

// The sample notification, shared by the popup and the panel.
const NOTE = { app: 'Messages', who: 'Alex', body: 'Are we still on for dinner tonight? I can book a table for eight.' };

const pad2 = (n) => String(n).padStart(2, '0');
const clock = () => { const d = new Date(); return `${pad2(d.getHours())}:${pad2(d.getMinutes())}`; };
const dateLine = () => new Date().toLocaleDateString('en-GB', { weekday: 'long', day: 'numeric', month: 'long' });

// ------------------------------------------------------------------ compact layouts
// info_view in src/island/views/compact.rs: workspace on the left, the clock
// in the middle, status glyphs on the right, 14 px in from each end.
const PAD = 14, ITEM_GAP = 8;
function info(c, w, h, right) {
  const cy = h / 2;
  icon.workspaces(c, PAD + 6.5, cy, 12, white(0.55));
  text(c, '1', PAD + 13 + 5, cy, 12, 600, white(0.9));
  text(c, clock(), w / 2, cy, 13, 600, '#fff', 'center');
  // Right group, laid out from the right edge inwards: [width, draw(x)].
  let x = w - PAD;
  for (let i = right.length - 1; i >= 0; i--) {
    const [iw, draw] = right[i];
    draw(x - iw / 2);
    x -= iw + ITEM_GAP;
  }
}
// label_view: an icon, a label, then the value pushed to the right edge.
function label(c, w, h, drawIcon, labelText, labelCol, value, valueCol) {
  const cy = h / 2;
  drawIcon(c, 15 + 11, cy);
  text(c, labelText, 15 + 22 + 10, cy, 13, 500, labelCol);
  text(c, value, w - 20, cy, 13, 700, valueCol, 'right');
}

function panelHeader(c) {
  const tw = text(c, clock(), 24, 26, 15, 800, '#fff');
  text(c, dateLine(), 24 + tw + 10, 26, 13, 500, white(0.6));
}

function panelFooter(c, w, y) {
  // Tray
  strokeStyle(c, 'rgb(40,160,120)', 3); c.beginPath(); c.arc(40, y, 9, 0, TAU); c.stroke();
  circle(c, 72, y, 10, '#fff'); circle(c, 76, y, 7, '#000');
  circle(c, 104, y, 10, 'rgb(110,170,230)'); circle(c, 104, y, 5, '#fff');
  // Buttons from the right: power, Do Not Disturb, volume, timer, Rex chip.
  const btn = (x, bg) => circle(c, x, y, 17, bg);
  btn(w - 38, white(0.1)); icon.power(c, w - 38, y, 16, '#fff');
  btn(w - 80, COL.indigo); icon.moon(c, w - 80, y, 17, '#fff');
  btn(w - 122, white(0.1)); icon.speaker(c, w - 121, y, 16, 0.6, '#fff');
  btn(w - 164, white(0.1)); icon.timer(c, w - 164, y, 16, '#fff');
  rr(c, w - 254, y - 16, 70, 32, 16, white(0.1));
  icon.rex(c, w - 236, y, 16, COL.green);
  text(c, 'Rex', w - 222, y, 12, 700, '#fff');
}

// ------------------------------------------------------------------ states
// w, h, r in pixels, like the real island. `accent` tints the glow behind it.
const STATES = {
  idle: {
    w: 280, h: 36, r: 18, accent: [0.37, 0.36, 0.9],
    draw(c, w, h, t) {
      const cy = h / 2;
      info(c, w, h, [
        [18, (x) => bars(c, x, cy, 14, t, '#fff')],
        [13, (x) => icon.rex(c, x, cy, 13, COL.green)],
        [13, (x) => icon.moon(c, x, cy, 12, COL.indigo)],
        [12, (x) => icon.mic(c, x, cy, 12, COL.orange)],
      ]);
    },
  },
  volume: {
    w: 300, h: 36, r: 18, accent: [0.6, 0.7, 1],
    draw(c, w, h, t) {
      // meter_view: speaker, bar, percentage.
      const cy = h / 2;
      const pct = Math.round(Math.min(100, 30 + t * 40 + 8 * Math.sin(t * 3)));
      icon.speaker(c, 15 + 11, cy, 17, pct / 100, '#fff');
      const x0 = 15 + 22 + 12, x1 = w - 18 - 36 - 12;
      rr(c, x0, cy - 3, x1 - x0, 6, 3, white(0.2));
      c.save(); c.beginPath(); c.roundRect(x0, cy - 3, x1 - x0, 6, 3); c.clip();
      c.fillStyle = '#fff'; c.fillRect(x0, cy - 3, (x1 - x0) * pct / 100, 6);
      c.restore();
      text(c, `${pct}%`, w - 18, cy, 13, 600, '#fff', 'right');
    },
  },
  workspace: {
    w: 230, h: 36, r: 18, accent: [0.3, 0.6, 1],
    draw(c, w, h) {
      label(c, w, h, (c, x, y) => icon.workspaces(c, x, y, 15, '#fff'), 'Workspace', white(0.6), '3', '#fff');
    },
  },
  keyboard: {
    w: 230, h: 36, r: 18, accent: [0.55, 0.55, 0.7],
    draw(c, w, h) {
      label(c, w, h, (c, x, y) => icon.keyboard(c, x, y, 18, '#fff'), 'Keyboard', white(0.6), 'de', '#fff');
    },
  },
  notification: {
    w: 380, h: 68, r: 34, accent: [0.37, 0.36, 0.9],
    draw(c, w, h) {
      const cy = h / 2;
      avatar(c, 34, cy, 20);
      const tw = text(c, NOTE.who, 64, cy - 11, 14, 800, '#fff');
      text(c, NOTE.app, 64 + tw + 8, cy - 11, 12, 500, white(0.45));
      text(c, 'now', w - 24, cy - 11, 12, 500, white(0.45), 'right');
      c.font = font(12.5, 500);
      text(c, fit(c, NOTE.body, w - 64 - 24), 64, cy + 11, 12.5, 500, white(0.75));
    },
  },
  bluetooth: {
    w: 330, h: 36, r: 18, accent: [0.04, 0.52, 1],
    draw(c, w, h) {
      label(c, w, h, (c, x, y) => icon.bluetooth(c, x, y, 18, COL.blue), 'Connected', white(0.6), 'WH-1000XM5 · 80%', '#fff');
    },
  },
  charging: {
    w: 230, h: 36, r: 18, accent: [0.2, 0.84, 0.29],
    draw(c, w, h, t) {
      const pct = Math.round(Math.min(64, 40 + t * 40));
      label(c, w, h, (c, x, y) => icon.bolt(c, x, y, 18, COL.green), 'Charging', COL.green, `${pct}%`, COL.green);
    },
  },
  timer: {
    w: 300, h: 36, r: 18, accent: [1, 0.62, 0.04],
    draw(c, w, h, t) {
      const cy = h / 2;
      const left = Math.max(0, 300 - Math.floor(t));
      const s = `${Math.floor(left / 60)}:${pad2(left % 60)}`;
      c.font = font(12, 600);
      const tw = c.measureText(s).width;
      info(c, w, h, [
        [13 + 4 + tw, (x) => {
          const x0 = x - (13 + 4 + tw) / 2;
          icon.timer(c, x0 + 6.5, cy, 13, COL.orange);
          text(c, s, x0 + 17, cy, 12, 600, COL.orange);
        }],
        [18, (x) => bars(c, x, cy, 14, t, '#fff')],
        [13, (x) => icon.rex(c, x, cy, 13, COL.green)],
      ]);
    },
  },
  timerDone: {
    w: 360, h: 76, r: 38, accent: [1, 0.5, 0.04],
    draw(c, w, h, t) {
      const cy = h / 2;
      const pulse = 0.2 + 0.12 * Math.sin(t * 6);
      circle(c, 40, cy, 24, `rgba(255,158,10,${pulse})`);
      icon.timer(c, 40, cy, 24, COL.orange);
      text(c, 'Timer', 76, cy - 11, 12, 500, white(0.5));
      text(c, 'Done', 76, cy + 10, 19, 800, '#fff');
      rr(c, w - 88, cy - 17, 70, 34, 17, COL.orange);
      text(c, 'Stop', w - 53, cy, 13, 800, '#000', 'center');
      rr(c, w - 172, cy - 17, 76, 34, 17, white(0.14));
      text(c, 'Repeat', w - 134, cy, 13, 700, '#fff', 'center');
    },
  },
  privacy: {
    w: 290, h: 36, r: 18, accent: [1, 0.55, 0.1],
    draw(c, w, h) {
      const cy = h / 2;
      const kinds = [[icon.mic, COL.orange], [icon.camera, COL.green], [icon.screen, COL.blue]];
      const pw = kinds.length * 12 + (kinds.length - 1) * 4;
      info(c, w, h, [
        [13, (x) => icon.rex(c, x, cy, 13, COL.green)],
        [pw, (x) => kinds.forEach(([fn, col], i) => fn(c, x - pw / 2 + 6 + i * 16, cy, 12, col))],
      ]);
    },
  },
  panel: {
    w: 420, h: 415, r: 36, accent: [0.35, 0.4, 1], expanded: true,
    draw(c, w, h, t) {
      panelHeader(c);
      // Media
      const g = c.createLinearGradient(24, 48, 88, 112);
      g.addColorStop(0, '#ff6a3d'); g.addColorStop(0.5, '#b0306a'); g.addColorStop(1, '#2a1a5e');
      rr(c, 24, 48, 64, 64, 10, g);
      circle(c, 56, 80, 14, white(0.18)); circle(c, 56, 80, 4, white(0.85));
      c.font = font(15, 800);
      text(c, fit(c, 'Night Drive', w - 104 - 60), 104, 68, 15, 800, '#fff');
      text(c, 'Neon Coast', 104, 92, 12, 500, white(0.5));
      bars(c, w - 40, 80, 18, t, '#fff');
      const pos = 22 + t, total = 250;
      const fmt = (s) => `${Math.floor(s / 60)}:${pad2(Math.floor(s % 60))}`;
      text(c, fmt(pos), 24, 140, 11, 500, white(0.6));
      text(c, '-' + fmt(total - pos), w - 24, 140, 11, 500, white(0.6), 'right');
      rr(c, 66, 138, w - 66 - 70, 4, 2, white(0.15));
      rr(c, 66, 138, (w - 66 - 70) * Math.min(1, pos / total), 4, 2, '#fff');
      const cx = w / 2, by = 178;
      icon.skip(c, cx - 70, by, 24, false, '#fff');
      icon.pause(c, cx, by, 24, '#fff');
      icon.skip(c, cx + 70, by, 24, true, '#fff');
      // Privacy chip
      rr(c, 22, 212, 150, 28, 14, 'rgba(255,158,10,0.16)');
      icon.mic(c, 38, 226, 12, COL.orange);
      text(c, 'Voice chat', 52, 226, 12, 700, '#fff');
      // Notifications
      text(c, 'Notifications', 28, 262, 12, 500, white(0.6));
      text(c, 'Clear all', w - 28, 262, 12, 800, '#fff', 'right');
      rr(c, 18, 280, w - 36, 58, 18, white(0.08));
      avatar(c, 46, 309, 15);
      const tw = text(c, NOTE.who, 72, 298, 13, 800, '#fff');
      text(c, NOTE.app, 72 + tw + 8, 298, 12, 500, white(0.45));
      text(c, 'now', w - 54, 298, 11, 500, white(0.45), 'right');
      c.font = font(12, 500);
      text(c, fit(c, NOTE.body, w - 72 - 64), 72, 320, 12, 500, white(0.75));
      icon.close(c, w - 36, 309, 10, white(0.6));
      panelFooter(c, w, 382);
    },
  },
  calendar: {
    w: 420, h: 400, r: 36, accent: [0.04, 0.52, 1], expanded: true,
    draw(c, w) {
      panelHeader(c);
      const now = new Date();
      const y0 = now.getFullYear(), m0 = now.getMonth(), today = now.getDate();
      const month = now.toLocaleDateString('en-GB', { month: 'long', year: 'numeric' });
      text(c, month, 24, 62, 15, 800, '#fff');
      rr(c, w - 140, 50, 60, 24, 12, white(0.1));
      text(c, 'Today', w - 110, 62, 11, 700, '#fff', 'center');
      icon.chevron(c, w - 58, 62, 14, true, '#fff');
      icon.chevron(c, w - 30, 62, 14, false, '#fff');
      const cell = (w - 48) / 7;
      ['M', 'T', 'W', 'T', 'F', 'S', 'S'].forEach((d, i) => text(c, d, 24 + cell * (i + 0.5), 90, 11, 500, white(0.45), 'center'));
      const first = (new Date(y0, m0, 1).getDay() + 6) % 7;
      const days = new Date(y0, m0 + 1, 0).getDate();
      const busy = new Set([today + 2, today + 3, 31].filter((d) => d <= days));
      for (let d = 1; d <= days; d++) {
        const i = first + d - 1, col = i % 7, row = Math.floor(i / 7);
        const x = 24 + cell * (col + 0.5), y = 116 + row * 30;
        if (d === today) circle(c, x, y, 13, COL.blue);
        text(c, String(d), x, y, 12, d === today ? 800 : 500, d === today ? '#fff' : white(col > 4 ? 0.5 : 0.85), 'center');
        if (busy.has(d)) circle(c, x, y + 10, 2, COL.orange);
      }
      const ey = 116 + 6 * 30 - 4;
      text(c, 'Events', 28, ey, 12, 500, white(0.6));
      rr(c, 18, ey + 14, w - 36, 28, 10, white(0.06));
      circle(c, 34, ey + 28, 3, COL.orange);
      text(c, 'Ship the landing page', 46, ey + 28, 12, 600, '#fff');
      icon.close(c, w - 34, ey + 28, 10, white(0.5));
      rr(c, 18, ey + 50, w - 100, 30, 10, white(0.06));
      text(c, 'New event…', 32, ey + 65, 12, 500, white(0.35));
      rr(c, w - 74, ey + 50, 56, 30, 15, COL.blue);
      text(c, 'Add', w - 46, ey + 65, 12, 800, '#fff', 'center');
    },
  },
};

const TOUR = [
  ['idle', 3.2], ['volume', 2.4], ['workspace', 2.2], ['keyboard', 2], ['notification', 3.4], ['idle', 1.8],
  ['bluetooth', 2.6], ['charging', 2.4], ['privacy', 2.6], ['timer', 2.6], ['timerDone', 3],
  ['panel', 5], ['calendar', 4.5],
];

// ------------------------------------------------------------------ scene
const canvas = document.getElementById('stage');
const hero = document.querySelector('.hero');
const renderer = new THREE.WebGLRenderer({ canvas, antialias: true, powerPreference: 'high-performance' });
renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
renderer.outputColorSpace = THREE.SRGBColorSpace;

const scene = new THREE.Scene();
scene.background = new THREE.Color(0x000000);
const pmrem = new THREE.PMREMGenerator(renderer);
scene.environment = pmrem.fromScene(new RoomEnvironment(), 0.04).texture;
scene.environmentIntensity = 0.55;

const camera = new THREE.PerspectiveCamera(30, 1, 0.1, 200);
camera.position.set(0, 0, 8);

const rimA = new THREE.PointLight(0x5e5cff, 30); rimA.position.set(-5, 2, 3); scene.add(rimA);
const rimB = new THREE.PointLight(0xff8a3d, 18); rimB.position.set(5, -2, 2); scene.add(rimB);

// The face of the island is a canvas texture with the island's UI on it.
const TEX = 1024;
const face = document.createElement('canvas');
face.width = face.height = TEX;
const fc = face.getContext('2d');
const tex = new THREE.CanvasTexture(face);
tex.colorSpace = THREE.SRGBColorSpace;
tex.anisotropy = renderer.capabilities.getMaxAnisotropy();

const faceMat = new THREE.MeshPhysicalMaterial({
  color: 0x000000, emissive: 0xffffff, emissiveMap: tex, emissiveIntensity: 1.0,
  roughness: 0.6, metalness: 0, specularIntensity: 0, clearcoat: 0.8, clearcoatRoughness: 0.05, envMapIntensity: 0.18,
});
const sideMat = new THREE.MeshPhysicalMaterial({
  color: 0x0c0c0e, roughness: 0.22, metalness: 0.85, clearcoat: 1, clearcoatRoughness: 0.1,
});

const group = new THREE.Group();
scene.add(group);
const island = new THREE.Mesh(new THREE.BufferGeometry(), [faceMat, sideMat]);
group.add(island);

const PX = 0.01; // one world unit is 100 px
const DEPTH = 0.1, BEV = 0.06;

function roundedShape(w, h, r, top) {
  const s = new THREE.Shape();
  const x0 = -w / 2, x1 = w / 2, y0 = top - h, y1 = top;
  r = Math.max(0.001, Math.min(r, w / 2, h / 2));
  s.moveTo(x0 + r, y0);
  s.lineTo(x1 - r, y0); s.absarc(x1 - r, y0 + r, r, -Math.PI / 2, 0);
  s.lineTo(x1, y1 - r); s.absarc(x1 - r, y1 - r, r, 0, Math.PI / 2);
  s.lineTo(x0 + r, y1); s.absarc(x0 + r, y1 - r, r, Math.PI / 2, Math.PI);
  s.lineTo(x0, y0 + r); s.absarc(x0 + r, y0 + r, r, Math.PI, Math.PI * 1.5);
  return s;
}

// Builds the slab for an outer size of w × h px with corner radius r. The
// top edge sits at y = 0; uvs map the full outer rectangle onto the texture.
function rebuild(w, h, r) {
  const W = w * PX, H = h * PX, R = r * PX;
  const shape = roundedShape(W - 2 * BEV, H - 2 * BEV, R - BEV, -BEV);
  const geo = new THREE.ExtrudeGeometry(shape, {
    depth: DEPTH, bevelEnabled: true, bevelThickness: BEV, bevelSize: BEV, bevelSegments: 5, curveSegments: 18,
  });
  geo.translate(0, 0, -DEPTH / 2);
  const pos = geo.attributes.position, uv = geo.attributes.uv;
  for (let i = 0; i < pos.count; i++) uv.setXY(i, (pos.getX(i) + W / 2) / W, 1 + pos.getY(i) / H);
  uv.needsUpdate = true;
  island.geometry.dispose();
  island.geometry = geo;
}

// Soft coloured glow behind the island.
const glowMat = new THREE.ShaderMaterial({
  transparent: true, depthWrite: false, blending: THREE.AdditiveBlending,
  uniforms: { color: { value: new THREE.Color(0.37, 0.36, 0.9) }, strength: { value: 0.0 } },
  vertexShader: 'varying vec2 vUv; void main(){ vUv = uv; gl_Position = projectionMatrix * modelViewMatrix * vec4(position,1.); }',
  fragmentShader: `varying vec2 vUv; uniform vec3 color; uniform float strength;
    void main(){ vec2 p = (vUv - .5) * 2.; float d = length(p); float a = smoothstep(1., 0., d); a = a * a * a;
      gl_FragColor = vec4(color * a * strength, 1.); }`,
});
const glow = new THREE.Mesh(new THREE.PlaneGeometry(1, 1), glowMat);
glow.position.z = -0.8;
group.add(glow);

// Drifting dust for depth.
const dustCount = 500;
const dustPos = new Float32Array(dustCount * 3);
for (let i = 0; i < dustCount; i++) {
  dustPos[i * 3] = (Math.random() - 0.5) * 30;
  dustPos[i * 3 + 1] = (Math.random() - 0.5) * 18;
  dustPos[i * 3 + 2] = -2 - Math.random() * 14;
}
const dustGeo = new THREE.BufferGeometry();
dustGeo.setAttribute('position', new THREE.BufferAttribute(dustPos, 3));
const dust = new THREE.Points(dustGeo, new THREE.PointsMaterial({
  size: 0.035, color: 0x9aa4ff, transparent: true, opacity: 0.45, depthWrite: false, blending: THREE.AdditiveBlending,
}));
scene.add(dust);

const composer = new EffectComposer(renderer);
composer.addPass(new RenderPass(scene, camera));
const bloom = new UnrealBloomPass(new THREE.Vector2(1, 1), 0.22, 0.5, 0.93);
composer.addPass(bloom);
composer.addPass(new OutputPass());

// ------------------------------------------------------------------ state machine
let state = 'idle', prev = null, stateT = 0;
const sw = new Spring(STATES.idle.w, SHAPE_RESPONSE, SHAPE_DAMPING);
const sh = new Spring(STATES.idle.h, SHAPE_RESPONSE, SHAPE_DAMPING);
const sr = new Spring(STATES.idle.r, SHAPE_RESPONSE, SHAPE_DAMPING);
const hover = new Spring(0, 0.18, 1, 0.002);
const dist = new Spring(10, 0.7, 1, 0.001);
const intro = new Spring(reduceMotion ? 0 : -1.1, 1.3, 0.72, 0.0005);
intro.target = 0;
const accent = new THREE.Color(...STATES.idle.accent);

const buttons = [...document.querySelectorAll('.states button')];
function go(name) {
  if (name === state) return;
  prev = state; state = name; stateT = 0;
  const s = STATES[name];
  sw.target = s.w; sh.target = s.h; sr.target = s.r;
  buttons.forEach((b) => b.classList.toggle('on', b.dataset.state === name));
  hero.classList.toggle('expanded', !!s.expanded);
}

let auto = !reduceMotion, tourIdx = 0, tourT = 0;
const autoToggle = document.getElementById('auto-toggle');
function setAuto(on) {
  auto = on;
  autoToggle.textContent = on ? 'Pause tour' : 'Play tour';
}
setAuto(auto);
autoToggle.addEventListener('click', () => setAuto(!auto));
autoToggle.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); setAuto(!auto); } });
buttons.forEach((b) => b.addEventListener('click', () => { setAuto(false); go(b.dataset.state); }));

// ?state=panel opens the page on one state, without the tour.
const want = new URLSearchParams(location.search).get('state');
{
  if (want && STATES[want]) {
    setAuto(false); go(want); stateT = 5;
    for (const [sp, v] of [[sw, STATES[want].w], [sh, STATES[want].h], [sr, STATES[want].r]]) { sp.value = v; sp.velocity = 0; }
    accent.setRGB(...STATES[want].accent);
    intro.value = 0;
  }
}

// Pointer: parallax, hover and click on the island.
const pointer = new THREE.Vector2(), ndc = new THREE.Vector2(-9, -9);
const raycaster = new THREE.Raycaster();
let hovering = false;
addEventListener('pointermove', (e) => {
  pointer.set(e.clientX / innerWidth * 2 - 1, e.clientY / innerHeight * 2 - 1);
  const r = canvas.getBoundingClientRect();
  ndc.set((e.clientX - r.left) / r.width * 2 - 1, -((e.clientY - r.top) / r.height) * 2 + 1);
});
canvas.addEventListener('pointerleave', () => ndc.set(-9, -9));
canvas.addEventListener('click', () => {
  if (!hovering) return;
  setAuto(false);
  go(STATES[state].expanded ? 'idle' : 'panel');
});

// ------------------------------------------------------------------ paint
function paint(W, H, R, t) {
  fc.setTransform(1, 0, 0, 1, 0, 0);
  fc.fillStyle = '#000';
  fc.fillRect(0, 0, TEX, TEX);
  fc.setTransform(TEX / W, 0, 0, TEX / H, 0, 0);
  fc.save();
  fc.beginPath(); fc.roundRect(0, 0, W, H, Math.min(R, W / 2, H / 2)); fc.clip();
  const out = Math.max(0, 1 - stateT / 0.12);
  const inn = Math.min(1, Math.max(0, (stateT - 0.1) / 0.25));
  if (prev && out > 0) { fc.globalAlpha = out; STATES[prev].draw(fc, W, H, t); }
  fc.globalAlpha = inn; STATES[state].draw(fc, W, H, stateT);
  fc.restore();
  fc.globalAlpha = 1;
  tex.needsUpdate = true;
}

// ------------------------------------------------------------------ layout
let vw = 1, vh = 1;
const FOV = THREE.MathUtils.degToRad(30);
function resize() {
  vw = hero.clientWidth; vh = hero.clientHeight;
  renderer.setSize(vw, vh, false);
  composer.setSize(vw, vh);
  bloom.setSize(vw, vh);
  camera.aspect = vw / vh;
  // Push the island a little below centre, under the headline.
  camera.setViewOffset(vw, vh, 0, -vh * 0.1, vw, vh);
  camera.updateProjectionMatrix();
}
addEventListener('resize', resize);
resize();

function fitDistance(wPx, hPx) {
  const t2 = 2 * Math.tan(FOV / 2);
  const fw = vw < 700 ? 0.86 : 0.44, fh = vh < 760 ? 0.38 : 0.44;
  return Math.max((wPx * PX) / (fw * t2 * camera.aspect), (hPx * PX) / (fh * t2));
}

// ------------------------------------------------------------------ loop
let visible = true;
new IntersectionObserver(([e]) => { visible = e.isIntersecting; }).observe(hero);

const timer = new THREE.Clock(); // eslint-disable-line
let lastShape = '';
let elapsed = 0;
dist.value = fitDistance(sw.target, sh.target) * (want && STATES[want] ? 1 : 1.6);

function frame() {
  requestAnimationFrame(frame);
  const dt = Math.min(timer.getDelta(), 0.05);
  if (!visible) return;
  elapsed += dt; stateT += dt;

  if (auto) {
    tourT += dt;
    if (tourT > TOUR[tourIdx][1]) { tourT = 0; tourIdx = (tourIdx + 1) % TOUR.length; go(TOUR[tourIdx][0]); }
  }

  // Hover test against the island.
  raycaster.setFromCamera(ndc, camera);
  hovering = raycaster.intersectObject(island, false).length > 0;
  canvas.style.cursor = hovering ? 'pointer' : 'default';
  hover.target = hovering ? 1 : 0;

  for (const s of [sw, sh, sr, hover, dist, intro]) s.step(dt);
  const W = Math.max(40, sw.value + 10 * hover.value);
  const H = Math.max(20, sh.value + 2 * hover.value);
  const R = Math.max(4, sr.value);

  const key = `${W.toFixed(1)}|${H.toFixed(1)}|${R.toFixed(1)}`;
  if (key !== lastShape) { rebuild(W, H, R); lastShape = key; }
  paint(W, H, R, elapsed);

  island.position.y = (H * PX) / 2;
  glow.scale.set(W * PX * 1.9 + 2.5, H * PX * 2.2 + 2.2, 1);
  accent.lerp(new THREE.Color(...STATES[state].accent), 1 - Math.exp(-dt * 4));
  glowMat.uniforms.color.value.copy(accent);
  glowMat.uniforms.strength.value = 0.55 + 0.1 * Math.sin(elapsed * 1.5) + 0.25 * hover.value;

  dist.target = fitDistance(sw.target, sh.target);
  camera.position.z = dist.value;

  const motion = reduceMotion ? 0 : 1;
  const ry = intro.value + motion * (pointer.x * 0.28 + Math.sin(elapsed * 0.45) * 0.05);
  const rx = motion * (pointer.y * 0.16 + Math.sin(elapsed * 0.6) * 0.025) + 0.04;
  group.rotation.y += (ry - group.rotation.y) * (1 - Math.exp(-dt * 6));
  group.rotation.x += (rx - group.rotation.x) * (1 - Math.exp(-dt * 6));
  group.position.y = motion * Math.sin(elapsed * 0.9) * 0.04;

  rimA.position.x = -5 + Math.sin(elapsed * 0.4) * 2;
  rimB.position.y = -2 + Math.cos(elapsed * 0.35) * 2;

  const p = dust.geometry.attributes.position;
  for (let i = 0; i < dustCount; i++) {
    let y = p.getY(i) + dt * 0.08;
    if (y > 9) y = -9;
    p.setY(i, y);
  }
  p.needsUpdate = true;

  composer.render();
}

// Wait for the island font so the first frames are not drawn in a fallback.
Promise.race([
  Promise.all([document.fonts.load(font(14, 700)), document.fonts.load(font(14, 800)), document.fonts.load(font(14, 500))]),
  new Promise((r) => setTimeout(r, 1500)),
]).then(() => requestAnimationFrame(frame));

// ================================================================== page bits

// Scroll reveal.
const io = new IntersectionObserver((entries) => {
  for (const e of entries) if (e.isIntersecting) { e.target.classList.add('in'); io.unobserve(e.target); }
}, { threshold: 0.15 });
document.querySelectorAll('.reveal').forEach((el) => io.observe(el));

// Statement: words light up as it scrolls by.
const reveal = document.getElementById('reveal');
reveal.innerHTML = reveal.textContent.trim().split(/\s+/).map((w) => `<span>${w}</span>`).join(' ');
const words = [...reveal.children];
function lightWords() {
  const r = reveal.getBoundingClientRect();
  const p = Math.min(1, Math.max(0, (innerHeight * 0.85 - r.top) / (r.height + innerHeight * 0.35)));
  const lit = p * words.length;
  words.forEach((w, i) => { w.style.opacity = i < lit ? 1 : 0.16; });
}
addEventListener('scroll', lightWords, { passive: true });
lightWords();

// Mini calendar in the features grid.
{
  const el = document.querySelector('.mini-cal');
  const now = new Date(), y = now.getFullYear(), m = now.getMonth(), today = now.getDate();
  const first = (new Date(y, m, 1).getDay() + 6) % 7, days = new Date(y, m + 1, 0).getDate();
  let html = ['M', 'T', 'W', 'T', 'F', 'S', 'S'].map((d) => `<span>${d}</span>`).join('');
  html += '<span></span>'.repeat(first);
  for (let d = 1; d <= days; d++) {
    const cls = [d === today && 'today', (d === today + 2 || d === today + 3) && 'dot'].filter(Boolean).join(' ');
    html += `<span class="${cls}">${d}</span>`;
  }
  el.innerHTML = html;
}

// Install tabs.
document.querySelectorAll('.tabs button').forEach((b) => b.addEventListener('click', () => {
  const step = b.closest('.step');
  step.querySelectorAll('.tabs button').forEach((x) => x.classList.toggle('on', x === b));
  step.querySelectorAll('pre[data-pane]').forEach((p) => { p.hidden = p.dataset.pane !== b.dataset.tab; });
}));

// ------------------------------------------------------------------ spring lab
const graph = document.getElementById('graph');
const g = graph.getContext('2d');
const respIn = document.getElementById('resp'), dampIn = document.getElementById('damp');
const respOut = document.getElementById('resp-out'), dampOut = document.getElementById('damp-out');
const pill = document.getElementById('lab-pill');
const stage = document.querySelector('.lab-stage');

const GT = 1.6; // seconds shown
function curve(response, damping) {
  const s = new Spring(0, response, damping, 0.0001); s.target = 1;
  const out = [];
  for (let t = 0; t <= GT; t += 1 / 120) { out.push(s.value); s.step(1 / 120); }
  return out;
}

let labT = -1; // seconds since the last morph, or -1 when idle
function drawGraph() {
  const dpr = Math.min(devicePixelRatio, 2);
  const cw = graph.clientWidth, ch = cw * 300 / 640;
  if (graph.width !== Math.round(cw * dpr)) { graph.width = Math.round(cw * dpr); graph.height = Math.round(ch * dpr); }
  g.setTransform(dpr, 0, 0, dpr, 0, 0);
  g.clearRect(0, 0, cw, ch);
  const L = 8, Rr = cw - 8, T = 16, B = ch - 28;
  const y = (v) => B - (v + 0.1) / 1.5 * (B - T);
  const x = (t) => L + t / GT * (Rr - L);

  g.setLineDash([4, 6]); g.strokeStyle = 'rgba(255,255,255,0.18)'; g.lineWidth = 1;
  for (const v of [0, 1]) { g.beginPath(); g.moveTo(L, y(v)); g.lineTo(Rr, y(v)); g.stroke(); }
  g.setLineDash([]);
  g.fillStyle = '#6e6e73'; g.font = '500 11px "JetBrains Mono", monospace';
  g.textAlign = 'left'; g.fillText('target', L, y(1) - 6);
  g.fillText('0 s', L, ch - 8); g.textAlign = 'right'; g.fillText(`${GT} s`, Rr, ch - 8);

  // Critically damped reference.
  const ref = curve(+respIn.value, 1);
  g.strokeStyle = 'rgba(255,255,255,0.2)'; g.lineWidth = 1.5; g.beginPath();
  ref.forEach((v, i) => (i ? g.lineTo : g.moveTo).call(g, x(i / 120), y(v))); g.stroke();

  const pts = curve(+respIn.value, +dampIn.value);
  const grad = g.createLinearGradient(L, 0, Rr, 0);
  grad.addColorStop(0, '#2997ff'); grad.addColorStop(0.5, '#7d7aff'); grad.addColorStop(1, '#bf5af2');
  g.strokeStyle = grad; g.lineWidth = 3; g.lineJoin = 'round'; g.beginPath();
  pts.forEach((v, i) => (i ? g.lineTo : g.moveTo).call(g, x(i / 120), y(v))); g.stroke();

  if (labT >= 0 && labT <= GT) {
    const i = Math.min(pts.length - 1, Math.round(labT * 120));
    g.beginPath(); g.arc(x(labT), y(pts[i]), 6, 0, Math.PI * 2); g.fillStyle = '#fff'; g.fill();
    g.beginPath(); g.arc(x(labT), y(pts[i]), 12, 0, Math.PI * 2); g.fillStyle = 'rgba(125,122,255,0.3)'; g.fill();
  }
}

const lab = { w: new Spring(220, 0.34, 0.8, 0.1), h: new Spring(36, 0.34, 0.8, 0.1), r: new Spring(18, 0.34, 0.8, 0.05) };
let labOpen = false;
function labParams() {
  const r = +respIn.value, d = +dampIn.value;
  respOut.textContent = `${r.toFixed(2)} s`; dampOut.textContent = d.toFixed(2);
  Object.values(lab).forEach((s) => s.configure(r, d));
  drawGraph();
}
function morph() {
  labOpen = !labOpen;
  const maxW = Math.min(380, stage.clientWidth - 40);
  lab.w.target = labOpen ? maxW : 220;
  lab.h.target = labOpen ? 300 : 36;
  lab.r.target = labOpen ? 36 : 18;
  labT = 0;
  if (!labRunning) { labRunning = true; labLast = performance.now(); requestAnimationFrame(labFrame); }
}
let labRunning = false, labLast = 0;
function labFrame(now) {
  const dt = Math.min((now - labLast) / 1000, 0.05); labLast = now;
  Object.values(lab).forEach((s) => s.step(dt));
  pill.style.width = `${lab.w.value}px`;
  pill.style.height = `${Math.max(8, lab.h.value)}px`;
  pill.style.borderRadius = `${Math.max(2, lab.r.value)}px`;
  if (labT >= 0) labT += dt;
  drawGraph();
  if (Object.values(lab).every((s) => s.settled()) && labT > GT) { labRunning = false; labT = -1; drawGraph(); return; }
  requestAnimationFrame(labFrame);
}
respIn.addEventListener('input', labParams);
dampIn.addEventListener('input', labParams);
document.getElementById('morph').addEventListener('click', morph);
pill.addEventListener('click', morph);
document.getElementById('reset').addEventListener('click', () => { respIn.value = 0.34; dampIn.value = 0.8; labParams(); });
addEventListener('resize', drawGraph);
document.fonts.ready.then(labParams);
labParams();
