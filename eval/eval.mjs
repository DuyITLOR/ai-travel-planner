#!/usr/bin/env node
// AI Travel Planner plan checker. Node >= 22, no dependencies.
//
//   node eval.mjs --data <dir> --requests <file.jsonl> --plans <file.jsonl> --tools <file.jsonl>
//                 [--json <summary.json>] [--cap-reading lowest|own]
//   node eval.mjs --data <dir> --check-data
//
// It re-checks every plan on its own, from the data files. It never reads the cost a
// plan states except to compare it with the cost it worked out itself.
//
// Exit codes: 0 = the bar is met, 1 = the bar is missed, 2 = invalid input (bad data
// folder, bad requests file, a file that does not exist). The last line printed is
// always `PASS` or `FAIL (<reasons>)`.
import { readFileSync, existsSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const BAR = {
  maxOverBudgetPlans: 0,
  maxPlansWithViolations: 0,
  minToolStructure: 0.8, // tool calls with the correct structure, at least
  p90SecondsBelow: 60, // p90 of `seconds`, strictly below
  maxToolCalls: 12, // per plan, at most
  maxSeconds: 90, // per plan, at most
};
const RULES = {
  rainAbovePercent: 60, // an outdoor stop is refused above this, 60 itself is allowed
  forecastDays: 7, // asOf itself is day 1, so asOf + 6 is the last day covered
  stopMayEndAtClosing: true, // a stop ending exactly at closing time is inside opening hours
  minStopsPerDay: 1, // every requested date needs at least this many stops
  requireItemPerMember: true, // at a place with no ticket, each member must choose an item
};
const CAP_READINGS = new Set(['lowest', 'own']);
const WEEKDAYS = ['sun', 'mon', 'tue', 'wed', 'thu', 'fri', 'sat'];
const INDIVIDUAL_MEMBER = 'me';

// ---------------------------------------------------------------- small helpers
const isObj = (x) => x !== null && typeof x === 'object' && !Array.isArray(x);
const isStr = (x) => typeof x === 'string' && x.length > 0;
const isMoney = (x) => Number.isSafeInteger(x) && x >= 0;
const vnd = (n) => `${n.toLocaleString('en-US')} VND`;
const pct = (x) => `${(x * 100).toFixed(1)}%`;

function dayNumber(s) {
  // days since the epoch for a real ISO date, else null ("2026-02-31" is not one)
  if (typeof s !== 'string' || !/^\d{4}-\d{2}-\d{2}$/.test(s)) return null;
  const ms = Date.parse(`${s}T00:00:00Z`);
  if (Number.isNaN(ms) || new Date(ms).toISOString().slice(0, 10) !== s) return null;
  return ms / 86400000;
}
const isDate = (s) => dayNumber(s) !== null;
const weekday = (s) => WEEKDAYS[new Date(`${s}T00:00:00Z`).getUTCDay()];

function minutes(s) {
  if (typeof s !== 'string') return null;
  if (s === '24:00') return 1440;
  const m = /^([01]\d|2[0-3]):([0-5]\d)$/.exec(s);
  return m ? Number(m[1]) * 60 + Number(m[2]) : null;
}
const isTime = (s) => minutes(s) !== null;
const hhmm = (n) => `${String(Math.floor(n / 60)).padStart(2, '0')}:${String(n % 60).padStart(2, '0')}`;

function readText(path) {
  return readFileSync(path, 'utf8').replace(/^﻿/, ''); // a BOM from a Windows editor is not an error
}

function usage(msg) {
  if (msg) console.error(`error: ${msg}`);
  console.error('usage: node eval.mjs --data <dir> --requests <file> --plans <file> --tools <file> [--json <file>] [--cap-reading lowest|own]');
  console.error('       node eval.mjs --data <dir> --check-data');
  console.log('FAIL (usage)');
  process.exit(2);
}

function parseArgs(argv) {
  const out = {};
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--help' || a === '-h') usage();
    if (a === '--check-data') { out.checkData = true; continue; }
    if (!['--data', '--requests', '--plans', '--tools', '--json', '--cap-reading'].includes(a)) usage(`unknown argument ${a}`);
    if (i + 1 >= argv.length) usage(`${a} needs a value`);
    out[a.slice(2)] = argv[++i];
  }
  if (!out.data) usage('--data is required');
  if (!out.checkData && (!out.requests || !out.plans)) usage('--requests and --plans are required');
  out.capReading = out['cap-reading'] ?? 'lowest';
  if (!CAP_READINGS.has(out.capReading)) usage('--cap-reading must be lowest or own');
  return out;
}

// Fatal input problems are collected, printed together, then exit 2.
const errors = [];
const err = (m) => errors.push(m);
function bailIfErrors(what) {
  if (!errors.length) return;
  console.error(`\n${what}: ${errors.length} error(s)`);
  for (const e of errors.slice(0, 50)) console.error(`  - ${e}`);
  if (errors.length > 50) console.error(`  ... and ${errors.length - 50} more`);
  console.log(`FAIL (${what}: ${errors.length} error(s))`);
  process.exit(2);
}

function readJsonFile(path) {
  if (!existsSync(path)) { err(`${path} not found`); return null; }
  try { return JSON.parse(readText(path)); } catch (e) { err(`${path}: not valid JSON (${e.message})`); return null; }
}

// ------------------------------------------------------------------- data folder
function parseHours(hours, where) {
  if (hours === null || hours === undefined) return null; // unknown: the place cannot be a candidate
  if (!isObj(hours)) { err(`${where}: "hours" must be an object or null`); return null; }
  const out = {};
  for (const d of WEEKDAYS) {
    const list = hours[d];
    if (!Array.isArray(list)) { err(`${where}: "hours.${d}" must be a list ([] means closed that day)`); return null; }
    const parsed = [];
    for (const iv of list) {
      const o = Array.isArray(iv) && iv.length === 2 ? minutes(iv[0]) : null;
      const c = Array.isArray(iv) && iv.length === 2 ? minutes(iv[1]) : null;
      if (o === null || c === null || o >= c) { err(`${where}: "hours.${d}" has a bad interval ${JSON.stringify(iv)}, expected ["HH:MM","HH:MM"] with open before close`); return null; }
      parsed.push([o, c]);
    }
    parsed.sort((a, b) => a[0] - b[0]);
    const merged = [];
    for (const iv of parsed) {
      const last = merged.at(-1);
      if (last && iv[0] <= last[1]) last[1] = Math.max(last[1], iv[1]);
      else merged.push([...iv]);
    }
    out[d] = merged;
  }
  return out;
}

// The product owners' shared data (places.json, menu_items.json, travel_time_matrix.json)
// is read as it is published, and turned into the shapes checked below:
// - the cost of a stop is the menu items chosen, nothing else: the entry ticket is a menu
//   item of kind "ticket" ("Vào cửa", 0 VND when free), so `ticket_price_vnd` is not added
//   on top of it, and every member must choose an item at every stop (NO_ITEM);
// - a closing time past midnight ("26:00") is split: the place is open until 24:00 that day
//   and from 00:00 to 02:00 the next day;
// - the starting point of a request is a place id, a node of travel_time_matrix.json.
let FILES = { menu: 'menu.json', travel: 'travel.json' }; // names used in messages
const SHARED_DAYS = ['mon', 'tue', 'wed', 'thu', 'fri', 'sat', 'sun'];
function sharedHours(h, where) {
  if (h === null || h === undefined) return null;
  if (!isObj(h)) { err(`${where}: "opening_hours" must be an object or null`); return null; }
  const out = Object.fromEntries(SHARED_DAYS.map((d) => [d, []]));
  const t = (s) => {
    const m = typeof s === 'string' ? /^(\d\d):([0-5]\d)$/.exec(s) : null;
    const v = m ? Number(m[1]) * 60 + Number(m[2]) : null;
    return v !== null && v <= 2880 ? v : null;
  };
  SHARED_DAYS.forEach((d, i) => {
    if (!Array.isArray(h[d])) { err(`${where}: "opening_hours.${d}" must be a list`); return; }
    for (const iv of h[d]) {
      const o = Array.isArray(iv) ? t(iv[0]) : null, c = Array.isArray(iv) ? t(iv[1]) : null;
      if (o === null || c === null || o >= c || o >= 1440) { err(`${where}: "opening_hours.${d}" has a bad interval ${JSON.stringify(iv)}`); continue; }
      out[d].push([hhmm(o), c >= 1440 ? '24:00' : hhmm(c)]);
      if (c > 1440) out[SHARED_DAYS[(i + 1) % 7]].push(['00:00', c >= 2880 ? '24:00' : hhmm(c - 1440)]);
    }
  });
  return out;
}

function readSharedData(root) {
  const rawPlaces = readJsonFile(join(root, 'places.json'));
  const rawMenu = readJsonFile(join(root, 'menu_items.json'));
  const rawMatrix = readJsonFile(join(root, 'travel_time_matrix.json'));
  const rawWeather = readJsonFile(join(root, 'weather.json'));
  bailIfErrors('invalid data');
  const meta = existsSync(join(root, 'dataset.json')) ? readJsonFile(join(root, 'dataset.json'))
    : { name: 'AI Travel Planner shared data (product owners)', fictional: false };
  const places = Array.isArray(rawPlaces) ? rawPlaces.map((p, i) => {
    if (!isObj(p)) return p;
    const where = `places.json[${i}]${p.id ? ` (${p.id})` : ''}`;
    const src = Array.isArray(p.sources) && isObj(p.sources[0]) ? p.sources[0].url : null;
    return { id: p.id, name: p.name, type: p.category, district: p.district, setting: p.indoor_outdoor,
      source: isStr(src) ? src : 'product owners', checkedOn: p.checked_at, ticketPrice: 0,
      entryPrice: p.ticket_price_vnd ?? null, hours: sharedHours(p.opening_hours, where) };
  }) : rawPlaces;
  const menu = Array.isArray(rawMenu) ? rawMenu.map((m) => (isObj(m)
    ? { id: m.item_id, place: m.place_id, name: m.name, kind: m.kind, price: m.price_vnd } : m)) : rawMenu;
  const travel = isObj(rawMatrix) ? { nodes: rawMatrix.place_ids, minutes: rawMatrix.minutes } : rawMatrix;
  return { meta, rawPlaces: places, rawMenu: menu, rawTravel: travel, rawWeather };
}

function readOwnData(root) {
  const meta = readJsonFile(join(root, 'dataset.json'));
  const rawPlaces = readJsonFile(join(root, 'places.json'));
  const rawMenu = readJsonFile(join(root, 'menu.json'));
  const rawTravel = readJsonFile(join(root, 'travel.json'));
  const rawWeather = readJsonFile(join(root, 'weather.json'));
  bailIfErrors('invalid data');
  return { meta, rawPlaces, rawMenu, rawTravel, rawWeather };
}

function loadData(dir) {
  const root = resolve(dir);
  const shared = existsSync(join(root, 'menu_items.json'));
  if (shared) FILES = { menu: 'menu_items.json', travel: 'travel_time_matrix.json' };
  const { meta, rawPlaces, rawMenu, rawTravel, rawWeather } = shared ? readSharedData(root) : readOwnData(root);
  bailIfErrors('invalid data');

  if (!isObj(meta) || !isStr(meta.name) || typeof meta.fictional !== 'boolean') err('dataset.json: needs "name" (string) and "fictional" (true or false)');

  const places = new Map();
  if (!Array.isArray(rawPlaces)) err('places.json: expected a list');
  else rawPlaces.forEach((p, i) => {
    const where = `places.json[${i}]${isObj(p) && p.id ? ` (${p.id})` : ''}`;
    if (!isObj(p)) return err(`${where}: expected an object`);
    if (!isStr(p.id)) return err(`${where}: bad "id"`);
    if (places.has(p.id)) return err(`${where}: duplicate id`);
    for (const k of ['name', 'type', 'district', 'source']) if (!isStr(p[k])) err(`${where}: "${k}" must be a non-empty string`);
    if (p.setting !== 'indoor' && p.setting !== 'outdoor') err(`${where}: "setting" must be indoor or outdoor`);
    if (!isDate(p.checkedOn)) err(`${where}: "checkedOn" must be a real date, YYYY-MM-DD`);
    if (p.ticketPrice !== null && p.ticketPrice !== undefined && !isMoney(p.ticketPrice)) err(`${where}: "ticketPrice" must be a whole number of VND, or null when unknown`);
    places.set(p.id, { ...p, ticketPrice: p.ticketPrice ?? null, openHours: parseHours(p.hours, where), menu: [] });
  });

  const items = new Map();
  if (!Array.isArray(rawMenu)) err(`${FILES.menu}: expected a list`);
  else rawMenu.forEach((m, i) => {
    const where = `${FILES.menu}[${i}]${isObj(m) && m.id ? ` (${m.id})` : ''}`;
    if (!isObj(m)) return err(`${where}: expected an object`);
    if (!isStr(m.id)) return err(`${where}: bad "id"`);
    if (items.has(m.id)) return err(`${where}: duplicate id`);
    if (!isStr(m.name)) err(`${where}: "name" must be a non-empty string`);
    if (!isMoney(m.price)) err(`${where}: "price" must be a whole number of VND`);
    if (!places.has(m.place)) return err(`${where}: "place" ${JSON.stringify(m.place)} is not in places.json`);
    items.set(m.id, m);
    places.get(m.place).menu.push(m);
  });

  const travel = new Map();
  if (!isObj(rawTravel) || !Array.isArray(rawTravel.nodes) || !Array.isArray(rawTravel.minutes)) err(`${FILES.travel}: needs "nodes" (list) and "minutes" (square table)`);
  else {
    const { nodes, minutes: table } = rawTravel;
    if (new Set(nodes).size !== nodes.length || !nodes.every(isStr)) err(`${FILES.travel}: "nodes" must be unique, non-empty strings`);
    if (table.length !== nodes.length) err(`${FILES.travel}: "minutes" has ${table.length} rows for ${nodes.length} nodes`);
    nodes.forEach((from, r) => {
      const row = table[r];
      if (!Array.isArray(row) || row.length !== nodes.length) return err(`${FILES.travel}: row ${r} (${from}) must have ${nodes.length} values`);
      const m = new Map();
      nodes.forEach((to, c) => {
        const v = row[c];
        if (v !== null && !(Number.isFinite(v) && v >= 0)) err(`${FILES.travel}: ${from} to ${to} must be minutes >= 0, or null when there is no route`);
        m.set(to, v);
      });
      travel.set(from, m);
    });
  }

  const weather = new Map();
  if (!isObj(rawWeather) || !isObj(rawWeather.days)) err('weather.json: needs "days" (an object keyed by date)');
  else for (const [date, d] of Object.entries(rawWeather.days)) {
    if (!isDate(date)) { err(`weather.json: "${date}" is not a real date`); continue; }
    if (!isObj(d) || !Array.isArray(d.rain) || d.rain.length !== 24) { err(`weather.json: ${date}: "rain" must have 24 values, one per hour`); continue; }
    if (!d.rain.every((v) => v === null || (Number.isFinite(v) && v >= 0 && v <= 100))) { err(`weather.json: ${date}: each rain value must be 0..100 or null`); continue; }
    weather.set(date, d);
  }
  bailIfErrors('invalid data');

  // A place missing its hours, its ticket price or its menu cannot be a candidate.
  for (const p of places.values()) {
    const why = [];
    if (!p.openHours) why.push('opening hours unknown');
    if (p.ticketPrice === null) why.push('ticket price unknown');
    if (p.menu.length === 0) why.push('no menu');
    p.notCandidate = why.join(', ');
  }
  return { root, meta, places, items, travel, weather, shared };
}

// ------------------------------------------------------------------------ requests
function loadRequests(path, ds) {
  if (!existsSync(path)) { err(`${path} not found`); bailIfErrors('invalid requests'); }
  const reqs = new Map();
  readText(path).split('\n').forEach((raw, i) => {
    if (!raw.trim()) return;
    const where = `requests line ${i + 1}`;
    let r;
    try { r = JSON.parse(raw); } catch (e) { return err(`${where}: not valid JSON (${e.message})`); }
    if (!isObj(r)) return err(`${where}: expected a JSON object`);
    if (!isStr(r.id)) return err(`${where}: bad "id"`);
    if (reqs.has(r.id)) return err(`${where}: duplicate id ${r.id}`);
    if (!isDate(r.asOf)) return err(`${where}: "asOf" must be a real date`);
    if (!Array.isArray(r.dates) || !r.dates.length || !r.dates.every(isDate) || new Set(r.dates).size !== r.dates.length) return err(`${where}: "dates" must be a non-empty list of different real dates`);
    if (r.dates.some((d) => dayNumber(d) < dayNumber(r.asOf))) return err(`${where}: a date comes before "asOf"`);
    const from = minutes(r.hours?.from), to = minutes(r.hours?.to);
    if (from === null || to === null || from >= to) return err(`${where}: "hours" must be {"from":"HH:MM","to":"HH:MM"} with from before to`);
    if (!ds.travel.has(r.startingPoint)) return err(`${where}: "startingPoint" ${JSON.stringify(r.startingPoint)} is not a node in ${FILES.travel}`);
    const b = r.budget;
    let members;
    if (!isObj(b)) return err(`${where}: "budget" must be an object`);
    if (b.kind === 'individual') {
      if (!isMoney(b.amount)) return err(`${where}: an individual budget needs "amount", whole VND`);
      members = [{ id: INDIVIDUAL_MEMBER, cap: null }];
    } else if (b.kind === 'group') {
      if (!isMoney(b.total)) return err(`${where}: a group budget needs "total", whole VND`);
      if (!Array.isArray(b.members) || !b.members.length) return err(`${where}: a group budget needs "members"`);
      if (!b.members.every((m) => isObj(m) && isStr(m.id) && (m.cap === undefined || m.cap === null || isMoney(m.cap)))) return err(`${where}: each member needs "id", and "cap" when set must be whole VND`);
      if (new Set(b.members.map((m) => m.id)).size !== b.members.length) return err(`${where}: member ids must be different`);
      members = b.members.map((m) => ({ id: m.id, cap: m.cap ?? null }));
    } else return err(`${where}: "budget.kind" must be individual or group`);
    if (!isObj(r.interests)) return err(`${where}: "interests" must map each member to a list`);
    for (const m of members) if (!Array.isArray(r.interests[m.id]) || !r.interests[m.id].every(isStr)) return err(`${where}: "interests.${m.id}" must be a list of strings`);
    // Inside the forecast window the rain rule has to be decidable, so the data must cover it.
    for (const d of r.dates) {
      if (!inForecast(r, d)) continue;
      const day = ds.weather.get(d);
      if (!day) { err(`${where}: weather.json has no rain for ${d}, which is inside the forecast window`); continue; }
      for (let h = Math.floor(from / 60); h < Math.ceil(to / 60); h++) {
        if (day.rain[h] === null || day.rain[h] === undefined) { err(`${where}: weather.json has no rain for ${d} hour ${h}, which is inside the forecast window`); break; }
      }
    }
    reqs.set(r.id, { ...r, members, fromMin: from, toMin: to });
  });
  if (!reqs.size) err(`${path}: no requests`);
  bailIfErrors('invalid requests');
  return reqs;
}

function inForecast(req, date) {
  const offset = dayNumber(date) - dayNumber(req.asOf);
  return offset >= 0 && offset < RULES.forecastDays;
}

// ----------------------------------------------------------------- shape of a stop
function stopProblems(s) {
  if (!isObj(s)) return ['a stop must be an object'];
  const out = [];
  if (!isDate(s.date)) out.push(`"date" ${JSON.stringify(s.date)} is not a real YYYY-MM-DD date`);
  if (!isStr(s.place)) out.push('"place" must be a place id');
  const a = minutes(s.start), b = minutes(s.end);
  if (a === null) out.push(`"start" ${JSON.stringify(s.start)} is not HH:MM`);
  if (b === null) out.push(`"end" ${JSON.stringify(s.end)} is not HH:MM`);
  if (a !== null && b !== null && a >= b) out.push(`"start" ${s.start} is not before "end" ${s.end}`);
  if (!Array.isArray(s.items)) out.push('"items" must be a list ([] when nothing is chosen)');
  else s.items.forEach((e, i) => {
    const w = `items[${i}]`;
    if (!isObj(e)) return out.push(`${w} must be an object`);
    if (!isStr(e.item)) out.push(`${w}: "item" must be a menu item id`);
    if (e.qty !== undefined && !(Number.isSafeInteger(e.qty) && e.qty >= 1)) out.push(`${w}: "qty" ${JSON.stringify(e.qty)} must be a whole number >= 1`);
    if (e.for !== undefined) {
      if (!Array.isArray(e.for) || !e.for.length || !e.for.every(isStr)) out.push(`${w}: "for" must be a non-empty list of member ids`);
      else if (new Set(e.for).size !== e.for.length) out.push(`${w}: "for" lists a member twice`);
    }
  });
  return out;
}

// ------------------------------------------------------------- the seven tool calls
const isStops = (x) => Array.isArray(x) && x.every((s) => stopProblems(s).length === 0);
const between = (lo, hi) => (x) => Number.isInteger(x) && x >= lo && x <= hi;
const TOOL_ARGS = {
  get_profile: { required: { member: isStr }, optional: {} },
  search_places: {
    required: {},
    optional: { type: isStr, district: isStr, setting: (x) => x === 'indoor' || x === 'outdoor', date: isDate, time: isTime, priceLevel: between(1, 4) },
  },
  get_menu: { required: { place: isStr }, optional: {} },
  get_travel_time: { required: { from: isStr, to: isStr }, optional: {} },
  get_weather: { required: { date: isDate }, optional: { hour: between(0, 23) } },
  compute_cost: { required: { stops: isStops }, optional: {} },
  validate_plan: { required: { stops: isStops }, optional: {} },
};

function toolCallProblem(c) {
  if (!isStr(c.requestId)) return '"requestId" is missing';
  if (!(Number.isInteger(c.seq) && c.seq >= 1)) return '"seq" must be a whole number >= 1';
  const spec = Object.hasOwn(TOOL_ARGS, c.tool) ? TOOL_ARGS[c.tool] : null;
  if (!spec) return `unknown tool ${JSON.stringify(c.tool)}`;
  if (typeof c.args === 'string') return `${c.tool}: the model's arguments are not valid JSON`;
  if (!isObj(c.args)) return `${c.tool}: "args" must be an object`;
  for (const k of Object.keys(spec.required)) if (!Object.hasOwn(c.args, k)) return `${c.tool}: missing argument "${k}"`;
  for (const [k, v] of Object.entries(c.args)) {
    const check = Object.hasOwn(spec.required, k) ? spec.required[k] : Object.hasOwn(spec.optional, k) ? spec.optional[k] : null;
    if (!check) return `${c.tool}: unknown argument "${k}"`;
    if (!check(v)) return `${c.tool}: argument "${k}" has the wrong type or format: ${JSON.stringify(v).slice(0, 60)}`;
  }
  return null;
}

function loadToolLog(path, reqs) {
  if (!existsSync(path)) { err(`${path} not found`); bailIfErrors('invalid tool log'); }
  const log = { total: 0, correct: 0, perRequest: new Map(), problems: [] };
  readText(path).split('\n').forEach((raw, i) => {
    if (!raw.trim()) return;
    log.total++;
    let c;
    const bad = (request, call, message) => log.problems.push({ request, call, rule: 'TOOL_STRUCTURE', message });
    try { c = JSON.parse(raw); } catch (e) { return bad(`log line ${i + 1}`, null, `not valid JSON (${e.message})`); }
    if (!isObj(c)) return bad(`log line ${i + 1}`, null, 'expected a JSON object');
    const known = reqs.has(c.requestId);
    if (known) log.perRequest.set(c.requestId, (log.perRequest.get(c.requestId) ?? 0) + 1);
    const problem = !isStr(c.requestId) || known ? toolCallProblem(c) : `unknown request ${JSON.stringify(c.requestId)}`;
    if (problem) return bad(known ? c.requestId : `log line ${i + 1}`, Number.isInteger(c.seq) ? c.seq : null, problem);
    log.correct++;
  });
  return log;
}

// ------------------------------------------------------------------ checking a plan
function limitOf(req, member, capReading) {
  // Returns the amount a member may spend, and how to explain it.
  if (req.budget.kind === 'individual') return { limit: req.budget.amount, rule: 'OVER_AMOUNT', what: `the individual amount, ${vnd(req.budget.amount)}` };
  const caps = req.members.map((m) => m.cap).filter((c) => c !== null);
  if (!caps.length) return null; // no caps at all: only the group total binds
  if (capReading === 'own' && member.cap !== null) return { limit: member.cap, rule: 'OVER_CAP', what: `this member's own cap, ${vnd(member.cap)}` };
  const lowest = Math.min(...caps);
  const own = member.cap !== null ? `own cap ${vnd(member.cap)}` : 'no cap of their own';
  return { limit: lowest, rule: 'OVER_CAP', what: `the lowest cap in the group, ${vnd(lowest)} (${own})` };
}

function checkPlan(plan, req, ds, opts, add) {
  // 1. Shape. A plan the schema refuses never reaches the validator, as in the brief.
  const memberIds = new Set(req.members.map((m) => m.id));
  let shapeOk = true;
  const schema = (stop, message) => { shapeOk = false; add({ stop, rule: 'SCHEMA', message }); };
  if (!Array.isArray(plan.stops)) schema(null, '"stops" must be a list');
  else plan.stops.forEach((s, i) => {
    for (const m of stopProblems(s)) schema(i + 1, m);
    if (isObj(s) && Array.isArray(s.items)) for (const e of s.items) {
      if (isObj(e) && Array.isArray(e.for)) for (const who of e.for) if (!memberIds.has(who)) schema(i + 1, `"for" names ${JSON.stringify(who)}, not a member of this request`);
    }
  });
  if (!isObj(plan.perPersonCost)) schema(null, '"perPersonCost" must map each member to an amount');
  else for (const [k, v] of Object.entries(plan.perPersonCost)) {
    if (!memberIds.has(k)) schema(null, `"perPersonCost" names ${JSON.stringify(k)}, not a member of this request`);
    else if (!isMoney(v)) schema(null, `"perPersonCost.${k}" must be whole VND`);
  }
  if (!(Number.isInteger(plan.toolCalls) && plan.toolCalls >= 0)) schema(null, '"toolCalls" must be a whole number >= 0');
  if (!(Number.isFinite(plan.seconds) && plan.seconds >= 0)) schema(null, '"seconds" must be a number >= 0');
  if (!shapeOk) return null;

  // 2. Limits of the run.
  const logged = opts.log ? (opts.log.perRequest.get(plan.requestId) ?? 0) : null;
  const calls = Math.max(plan.toolCalls, logged ?? 0);
  if (calls > BAR.maxToolCalls) add({ stop: null, rule: 'TOOL_LIMIT', message: `${calls} tool calls, the limit is ${BAR.maxToolCalls}` });
  if (plan.seconds > BAR.maxSeconds) add({ stop: null, rule: 'TIME_LIMIT', message: `${plan.seconds} s, the limit is ${BAR.maxSeconds} s` });
  if (logged !== null && logged !== plan.toolCalls) add({ stop: null, rule: 'TOOL_COUNT_MISMATCH', message: `the plan states ${plan.toolCalls} tool calls, the log has ${logged}` });

  // 3. Each stop, in time order. Reports use the number the stop has in the plan as written.
  const stops = plan.stops
    .map((s, i) => ({ ...s, n: i + 1, a: minutes(s.start), b: minutes(s.end), place0: ds.places.get(s.place) }))
    .sort((x, y) => dayNumber(x.date) - dayNumber(y.date) || x.a - y.a || x.n - y.n);
  const label = (s) => `${s.place}${s.place0 ? ` ${s.place0.name}` : ''}, ${s.date} ${s.start}-${s.end}`;

  const spent = new Map(req.members.map((m) => [m.id, 0]));
  const breakdown = new Map(req.members.map((m) => [m.id, []]));
  let costComplete = true;

  for (const s of stops) {
    const stopAdd = (rule, message, member = null) => add({ stop: s.n, member, rule, message: `(${label(s)}) ${message}` });
    const dateOk = req.dates.includes(s.date);
    if (!dateOk) stopAdd('OUTSIDE_REQUEST', `${s.date} is not one of the requested dates ${req.dates.join(', ')}`);
    else if (s.a < req.fromMin || s.b > req.toMin) stopAdd('OUTSIDE_REQUEST', `the requested hours are ${req.hours.from}-${req.hours.to}`);

    const p = s.place0;
    if (!p) {
      stopAdd('PLACE_NOT_FOUND', `no place with id ${JSON.stringify(s.place)} in places.json`);
      costComplete = false;
      continue;
    }
    if (p.notCandidate) stopAdd('PLACE_NOT_CANDIDATE', `this place cannot be a candidate: ${p.notCandidate}`);

    if (p.openHours) {
      const day = weekday(s.date);
      const today = p.openHours[day];
      const fits = today.some(([o, c]) => o <= s.a && (RULES.stopMayEndAtClosing ? s.b <= c : s.b < c));
      if (!fits) {
        const open = today.map(([o, c]) => `${hhmm(o)}-${hhmm(c)}`).join(', ');
        stopAdd('CLOSED', today.length ? `open ${open} on ${day}, and the stop does not fit inside one of those periods` : `closed on ${day}`);
      }
    }

    if (p.setting === 'outdoor' && inForecast(req, s.date)) {
      const rain = ds.weather.get(s.date)?.rain;
      const wet = [];
      if (rain) for (let h = Math.floor(s.a / 60); h < Math.ceil(s.b / 60); h++) if (rain[h] > RULES.rainAbovePercent) wet.push(`${h}:00 ${rain[h]}%`);
      if (wet.length) stopAdd('RAIN', `outdoor stop with chance of rain above ${RULES.rainAbovePercent}%: ${wet.join(', ')}`);
    }

    // Cost: the ticket is paid by every member at every stop, then the items chosen.
    const addCost = (who, amount, what) => { spent.set(who, spent.get(who) + amount); breakdown.get(who).push(`stop ${s.n} ${what} ${vnd(amount)}`); };
    if (p.ticketPrice === null) costComplete = false;
    else if (p.ticketPrice > 0) for (const id of memberIds) addCost(id, p.ticketPrice, 'ticket');
    const chose = new Set();
    for (const e of s.items) {
      const who = e.for ?? [...memberIds];
      for (const id of who) chose.add(id);
      const item = ds.items.get(e.item);
      if (!item) { stopAdd('ITEM_NOT_FOUND', `no menu item with id ${JSON.stringify(e.item)} in ${FILES.menu}`); costComplete = false; continue; }
      if (item.place !== s.place) { stopAdd('ITEM_NOT_FOUND', `menu item ${e.item} belongs to ${item.place}, not to this place`); costComplete = false; continue; }
      for (const id of who) addCost(id, item.price * (e.qty ?? 1), e.item);
    }
    if (RULES.requireItemPerMember && !p.notCandidate && p.ticketPrice === 0) {
      for (const id of memberIds) if (!chose.has(id)) stopAdd('NO_ITEM', `member ${id} chooses nothing at a place with no ticket, so the plan shows no spending for them here`, id);
    }
  }

  // 4. Travel time. Each day starts from the starting point at the start of the requested hours.
  for (const date of new Set(stops.map((s) => s.date))) {
    let prevNode = req.startingPoint, prevEnd = req.fromMin, prevLabel = `the starting point ${req.startingPoint}`, first = true;
    for (const s of stops.filter((x) => x.date === date)) {
      if (!s.place0) { prevNode = null; first = false; continue; }
      if (prevNode !== null && !(first && s.a < req.fromMin)) {
        const need = ds.travel.get(prevNode)?.get(s.place);
        const gap = s.a - prevEnd;
        const say = (m) => add({ stop: s.n, rule: 'TRAVEL_TIME', message: `(${label(s)}) ${m}` });
        if (need === null || need === undefined) say(`${FILES.travel} has no travel time from ${prevLabel} to ${s.place}`);
        else if (gap < 0) say(`starts ${-gap} min before ${prevLabel} ends`);
        else if (need > gap) say(`${need} min by motorbike from ${prevLabel}, but the gap is ${gap} min`);
      }
      prevNode = s.place; prevEnd = s.b; prevLabel = `stop ${s.n} (${s.place})`; first = false;
    }
  }

  // 5. Every requested date needs a stop, or a plan with nothing in it would pass every rule.
  for (const d of req.dates) {
    const n = stops.filter((s) => s.date === d).length;
    if (n < RULES.minStopsPerDay) add({ stop: null, rule: 'EMPTY_DAY', date: d, message: `${n} stop(s) on ${d}, at least ${RULES.minStopsPerDay} needed` });
  }

  // 6. Money, recomputed from the data. The stated cost is only ever compared.
  for (const m of req.members) {
    const lim = limitOf(req, m, opts.capReading);
    const got = spent.get(m.id);
    if (lim && got > lim.limit) add({ stop: null, member: m.id, rule: lim.rule, message: `member ${m.id} spends ${vnd(got)}, over ${lim.what}: ${breakdown.get(m.id).join('; ')}` });
  }
  const sum = [...spent.values()].reduce((a, b) => a + b, 0);
  if (req.budget.kind === 'group' && sum > req.budget.total) {
    add({ stop: null, rule: 'OVER_TOTAL', message: `the group spends ${vnd(sum)}, over the group total ${vnd(req.budget.total)}: ${req.members.map((m) => `${m.id} ${vnd(spent.get(m.id))}`).join(', ')}` });
  }
  if (costComplete) for (const m of req.members) {
    const said = Object.hasOwn(plan.perPersonCost, m.id) ? plan.perPersonCost[m.id] : undefined;
    if (said === undefined) add({ stop: null, member: m.id, rule: 'COST_MISMATCH', message: `the plan states no cost for member ${m.id}; the data gives ${vnd(spent.get(m.id))}` });
    else if (said !== spent.get(m.id)) add({ stop: null, member: m.id, rule: 'COST_MISMATCH', message: `the plan states ${vnd(said)} for member ${m.id}; the data gives ${vnd(spent.get(m.id))}` });
  }
  return { spent, stops: stops.length };
}

function p90(values) {
  // nearest rank
  if (!values.length) return null;
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.ceil(0.9 * sorted.length) - 1];
}

// --------------------------------------------------------------- --check-data mode
function checkDataMode(ds) {
  const places = [...ds.places.values()];
  const candidates = places.filter((p) => !p.notCandidate);
  console.log(`Data check · ${ds.root} · ${ds.meta.name}`);
  if (ds.meta.fictional) console.log('*** FICTIONAL DATA: this folder is a test fixture, not the dev set. ***');
  console.log(`${places.length} places, ${candidates.length} can be candidates; ${ds.items.size} menu items; ${ds.travel.size} travel-time nodes; ${ds.weather.size} days of weather\n`);
  const warn = [];
  for (const p of places) {
    if (p.notCandidate) warn.push(`${p.id} ${p.name}: cannot be a candidate: ${p.notCandidate}`);
    // Product owners' decision 1: places to eat, drink or shop list 3 to 8 items; a sight may list fewer.
    const needs3 = !ds.shared || ['restaurant', 'street_food', 'cafe', 'nightlife', 'shopping_mall'].includes(p.type);
    if (p.menu.length && ((needs3 && p.menu.length < 3) || p.menu.length > 8)) warn.push(`${p.id} ${p.name}: ${p.menu.length} menu items, the brief says 3 to 8`);
    if (!ds.travel.has(p.id)) warn.push(`${p.id} ${p.name}: not a node in ${FILES.travel}`);
    else for (const q of places) if (ds.travel.has(q.id) && ds.travel.get(p.id).get(q.id) === null) warn.push(`${p.id} to ${q.id}: no travel time`);
  }
  console.log(`Warnings (${warn.length})`);
  for (const w of warn) console.log(`  ${w}`);
  console.log('');
  console.log('PASS');
  process.exit(0);
}

// --------------------------------------------------------------------------- main
const args = parseArgs(process.argv.slice(2));
const ds = loadData(args.data);
if (args.checkData) checkDataMode(ds);
const reqs = loadRequests(resolve(args.requests), ds);
if (!existsSync(resolve(args.plans))) { err(`${resolve(args.plans)} not found`); bailIfErrors('invalid plans'); }
const log = args.tools ? loadToolLog(resolve(args.tools), reqs) : null;

const violations = [];
const firstLine = new Map();
const results = new Map();
const addLine = (request, rule, message) => violations.push({ request, stop: null, member: null, date: null, rule, message });

readText(resolve(args.plans)).split('\n').forEach((raw, i) => {
  if (!raw.trim()) return;
  const where = `line ${i + 1}`;
  let plan;
  try { plan = JSON.parse(raw); } catch (e) { return addLine(where, 'MALFORMED_LINE', `not valid JSON (${e.message})`); }
  if (!isObj(plan)) return addLine(where, 'MALFORMED_LINE', 'expected a JSON object');
  if (typeof plan.requestId !== 'string' || !reqs.has(plan.requestId)) return addLine(where, 'UNKNOWN_REQUEST', `"requestId" ${JSON.stringify(plan.requestId)} is not in the requests file`);
  if (firstLine.has(plan.requestId)) return addLine(plan.requestId, 'DUPLICATE_PLAN', `${where} repeats the plan at line ${firstLine.get(plan.requestId)}`);
  firstLine.set(plan.requestId, i + 1);
  const req = reqs.get(plan.requestId);
  const add = (v) => violations.push({ request: plan.requestId, stop: v.stop ?? null, member: v.member ?? null, date: v.date ?? null, rule: v.rule, message: v.message });
  const res = checkPlan(plan, req, ds, { log, capReading: args.capReading }, add);
  results.set(plan.requestId, { plan, res });
});

for (const id of reqs.keys()) if (!results.has(id)) addLine(id, 'MISSING_PLAN', 'no plan for this request; a missing plan is a failure, not a skip');

// ---------------------------------------------------------------- metrics and report
const OVER = new Set(['OVER_AMOUNT', 'OVER_CAP', 'OVER_TOTAL']);
const planOf = (v) => (reqs.has(v.request) ? v.request : `(${v.request})`);
const overBudgetPlans = new Set(violations.filter((v) => OVER.has(v.rule)).map(planOf)).size;
const badPlans = new Set(violations.map(planOf)).size;
const seconds = [...results.values()].filter(({ res }) => res).map(({ plan }) => plan.seconds);
const toolCallsAll = [...results.values()].filter(({ res }) => res).map(({ plan }) => plan.toolCalls);
const p90Value = p90(seconds);
const slowest = seconds.length ? Math.max(...seconds) : null;
const mostCalls = toolCallsAll.length ? Math.max(...toolCallsAll, ...(log ? log.perRequest.values() : [])) : null;
const toolRate = log && log.total ? log.correct / log.total : null;

console.log(`AI Travel Planner eval · data ${ds.root} · ${ds.meta.name}`);
console.log(`requests ${resolve(args.requests)} · plans ${resolve(args.plans)} · tool log ${log ? resolve(args.tools) : 'NOT GIVEN'} · cap reading: ${args.capReading}`);
if (ds.meta.fictional) console.log('\n*** FICTIONAL DATA: this folder is a test fixture, not the dev set. A result here says nothing about real places. ***');
console.log(`\n${reqs.size} requests, ${results.size} plans read\n`);

console.log('Plans');
console.log(`  ${'request'.padEnd(12)} ${'stops'.padStart(5)} ${'calls'.padStart(5)} ${'seconds'.padStart(8)} ${'violations'.padStart(10)}  cost per person, from the data`);
for (const id of reqs.keys()) {
  const r = results.get(id);
  const n = violations.filter((v) => v.request === id).length;
  if (!r) { console.log(`  ${id.padEnd(12)} ${'-'.padStart(5)} ${'-'.padStart(5)} ${'-'.padStart(8)} ${String(n).padStart(10)}  no plan`); continue; }
  if (!r.res) { console.log(`  ${id.padEnd(12)} ${'-'.padStart(5)} ${'-'.padStart(5)} ${'-'.padStart(8)} ${String(n).padStart(10)}  refused by the schema`); continue; }
  const costs = [...r.res.spent].map(([m, c]) => `${m} ${c.toLocaleString('en-US')}`).join(', ');
  console.log(`  ${id.padEnd(12)} ${String(r.res.stops).padStart(5)} ${String(r.plan.toolCalls).padStart(5)} ${String(r.plan.seconds).padStart(8)} ${String(n).padStart(10)}  ${costs}`);
}

console.log(`\nViolations (${violations.length})`);
for (const v of violations) console.log(`  ${v.request}${v.stop ? ` stop ${v.stop}` : ''} [${v.rule}] ${v.message}`);

if (log) {
  console.log(`\nTool calls with the wrong structure (${log.problems.length} of ${log.total})`);
  for (const t of log.problems) console.log(`  ${t.request}${t.call ? ` call ${t.call}` : ''} [${t.rule}] ${t.message}`);
}

const reasons = [];
const row = (label, value, ok, target) => {
  const mark = ok === null ? 'n/a ' : ok ? 'ok  ' : 'FAIL';
  console.log(`  ${label.padEnd(36)} ${String(value).padEnd(18)} ${mark}  (target ${target})`);
};
console.log('\nThe bar');
const okOver = overBudgetPlans <= BAR.maxOverBudgetPlans;
row('plans over a cap or the group total', overBudgetPlans, okOver, `= ${BAR.maxOverBudgetPlans}`);
const okBad = badPlans <= BAR.maxPlansWithViolations;
row('plans with any violation', badPlans, okBad, `= ${BAR.maxPlansWithViolations}`);
const okTool = log !== null && toolRate !== null && toolRate >= BAR.minToolStructure;
row('tool calls with correct structure', log ? (toolRate === null ? 'no calls logged' : `${pct(toolRate)} (${log.correct}/${log.total})`) : 'NO LOG GIVEN', okTool, `>= ${pct(BAR.minToolStructure)}`);
const okP90 = p90Value === null ? null : p90Value < BAR.p90SecondsBelow;
row('time for one plan, p90', p90Value === null ? 'no plans' : `${p90Value} s`, okP90, `< ${BAR.p90SecondsBelow} s`);
row('slowest plan', slowest === null ? 'no plans' : `${slowest} s`, slowest === null ? null : slowest <= BAR.maxSeconds, `<= ${BAR.maxSeconds} s`);
row('most tool calls in a plan', mostCalls === null ? 'no plans' : mostCalls, mostCalls === null ? null : mostCalls <= BAR.maxToolCalls, `<= ${BAR.maxToolCalls}`);
console.log('\nNot scored here');
console.log('  time to a saved schedule against doing it by hand: you measure and report this in PA#5');
console.log('  fit to interests, variety, how many stops beyond one a day: this eval only says a plan is valid, not that it is good');

if (!okBad) {
  const count = new Map();
  for (const v of violations) count.set(v.rule, (count.get(v.rule) ?? 0) + 1);
  reasons.push(`${badPlans} plan(s) with violations: ${[...count].map(([r, n]) => `${r} x${n}`).join(', ')}`);
}
if (!log) reasons.push('NO_TOOL_LOG: pass --tools, the tool-call bar cannot be measured without it');
else if (!okTool) reasons.push(`TOOL_STRUCTURE: ${toolRate === null ? 'no tool calls logged' : `${pct(toolRate)} < ${pct(BAR.minToolStructure)}`}`);
if (okP90 === false) reasons.push(`P90_TIME: ${p90Value} s is not below ${BAR.p90SecondsBelow} s`);

if (args.json) {
  writeFileSync(args.json, JSON.stringify({
    dataset: { name: ds.meta.name, fictional: ds.meta.fictional },
    capReading: args.capReading,
    requests: reqs.size, plansRead: results.size,
    metrics: { overBudgetPlans, plansWithViolations: badPlans, toolStructure: log ? { correct: log.correct, total: log.total, rate: toolRate } : null, p90Seconds: p90Value, slowestSeconds: slowest, mostToolCalls: mostCalls },
    bar: BAR, rules: RULES,
    violations, toolProblems: log ? log.problems : null,
    pass: reasons.length === 0, reasons,
  }, null, 2) + '\n');
}

console.log('');
console.log(reasons.length ? `FAIL (${reasons.join('; ')})` : 'PASS');
process.exit(reasons.length ? 1 : 0);
