#!/usr/bin/env node
// Agent against manual mode on the 10 requests of docs/manual-vs-agent.md.
//
// Reads the planning sessions the api recorded (docs/contract/admin.md 5.17), pairs them with r01..r10 in the
// order the procedure prescribes (odd ids agent first, even ids manual first) and rewrites the "Results"
// and "Where the agent lost" sections of docs/manual-vs-agent.md. Times come from the server's own timestamps,
// never from this script.
//
//   ATP_ADMIN_TOKEN=<admin or observer access token> node scripts/manual-vs-agent.mjs \
//     --from 2026-12-28T01:00:00Z --to 2026-12-28T05:00:00Z --runner "Name" --seen no \
//     --why why.json [--log api.log] [--dry]
//
// ATP_API_URL defaults to the deployment. The token is read from the environment only and never written out.
// The raw events are the `plan session …` lines of the 20 sessions, read from the stored log
// (`GET /admin/logs?id=<session id>`, admin.md 5.18, kept 14 days); --log takes them from the api's stdout
// instead (e.g. `docker logs travel-api > api.log`).
// --why is a JSON object from request id to the reason the agent lost there, e.g. {"r04": "the model asked for
// the budget again, 2 more turns"}. Every request where the agent missed the target or needed more edits than
// manual must have one; when none did, the request with the highest ratio must. The script stops otherwise.

import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join, resolve } from 'node:path';

const REQUESTS = ['r01', 'r02', 'r03', 'r04', 'r05', 'r06', 'r07', 'r08', 'r09', 'r10'];
const TARGET = 0.5;
const DOC = join(dirname(fileURLToPath(import.meta.url)), '..', 'docs', 'manual-vs-agent.md');

function args(argv) {
  const out = {};
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (!a.startsWith('--')) throw new Error(`unexpected argument ${a}`);
    const key = a.slice(2);
    if (key === 'dry') out.dry = true;
    else {
      const v = argv[++i];
      if (v === undefined) throw new Error(`--${key} needs a value`);
      out[key] = v;
    }
  }
  return out;
}

function fail(message) {
  console.error(`manual-vs-agent: ${message}`);
  process.exit(1);
}

/** The order of the 20 saves: odd ids agent then manual, even ids manual then agent. */
export function expectedOrder() {
  return REQUESTS.flatMap((id, i) =>
    i % 2 === 0
      ? [
          { id, mode: 'agent' },
          { id, mode: 'manual' },
        ]
      : [
          { id, mode: 'manual' },
          { id, mode: 'agent' },
        ],
  );
}

export function median(values) {
  const s = [...values].sort((a, b) => a - b);
  if (s.length === 0) return null;
  const m = Math.floor(s.length / 2);
  return s.length % 2 ? s[m] : (s[m - 1] + s[m]) / 2;
}

/** Violations blocked on the way to Save, as docs/manual-vs-agent.md defines them per mode. */
export function blocked(session) {
  const own = session.violationsBlocked + session.violationsSeen;
  return session.mode === 'agent' ? own + session.agentViolationsBlocked : own;
}

/** Pairs saved sessions (oldest first) with the requests; throws when the order does not match. */
export function pair(sessions) {
  const order = expectedOrder();
  if (sessions.length !== order.length) {
    throw new Error(
      `expected ${order.length} saved sessions in the window, found ${sessions.length}`,
    );
  }
  const rows = new Map(REQUESTS.map((id) => [id, {}]));
  order.forEach((slot, i) => {
    const s = sessions[i];
    if (s.mode !== slot.mode) {
      throw new Error(
        `save ${i + 1} (${slot.id}) should be ${slot.mode}, the session ${s.id} is ${s.mode}`,
      );
    }
    rows.get(slot.id)[slot.mode] = s;
  });
  return REQUESTS.map((id) => {
    const { agent, manual } = rows.get(id);
    return { id, agent, manual, ratio: agent.elapsedMs / manual.elapsedMs };
  });
}

const secs = (ms) => (ms / 1000).toFixed(1);

/** Requests where the agent was slower than the target or needed more edits than manual. */
export function lostRows(rows) {
  return rows.filter((r) => r.ratio > TARGET || r.agent.edits > r.manual.edits);
}

/**
 * The "Where the agent lost" section. The rubric wants at least one request with its reason: the lost ones, or,
 * when the agent never lost, the one where it came closest. Throws when a reason is missing.
 */
export function renderLost(rows, why) {
  const lost = lostRows(rows);
  const closest = [...rows].sort((a, b) => b.ratio - a.ratio)[0];
  const shown = lost.length ? lost : closest ? [closest] : [];
  const missing = shown.filter((r) => typeof why[r.id] !== 'string' || !why[r.id].trim());
  if (missing.length) {
    throw new Error(`--why needs a reason for ${missing.map((r) => r.id).join(', ')}`);
  }
  const out = [];
  if (!lost.length) {
    out.push(
      `The agent met the target and needed no more edits than manual on all ten; the closest was ${closest.id}.`,
      '',
    );
  }
  for (const r of shown) {
    out.push(
      `- **${r.id}**: agent ${secs(r.agent.elapsedMs)} s against manual ${secs(r.manual.elapsedMs)} s ` +
        `(${r.ratio.toFixed(2)}), edits ${r.agent.edits} / ${r.manual.edits}, ` +
        `blocked ${blocked(r.agent)} / ${blocked(r.manual)}. Why: ${why[r.id].trim()}`,
    );
  }
  return out.join('\n');
}

export function render(rows, { runner, seen, from, to, rawLines }) {
  const ratios = rows.map((r) => r.ratio);
  const med = median(ratios);
  const medAgent = median(rows.map((r) => r.agent.elapsedMs / 1000));
  const medManual = median(rows.map((r) => r.manual.elapsedMs / 1000));
  const met = med <= TARGET;
  const lost = lostRows(rows);
  const out = [];
  out.push(
    `Run by **${runner}** (had seen the requests before: ${seen}), sessions opened between ${from} and ${to}.`,
    'Written by `scripts/manual-vs-agent.mjs` from `GET /admin/plan-sessions` (admin.md 5.17).',
    '',
    '| Id | Agent (s) | Manual (s) | Agent ÷ manual | Blocked agent / manual | Edits agent / manual | Agent session | Manual session |',
    '| --- | --- | --- | --- | --- | --- | --- | --- |',
  );
  for (const r of rows) {
    out.push(
      `| ${r.id} | ${secs(r.agent.elapsedMs)} | ${secs(r.manual.elapsedMs)} | ${r.ratio.toFixed(2)} | ` +
        `${blocked(r.agent)} / ${blocked(r.manual)} | ${r.agent.edits} / ${r.manual.edits} | ` +
        `\`${r.agent.id}\` | \`${r.manual.id}\` |`,
    );
  }
  out.push(
    '',
    `- Median of the ten agent ÷ manual ratios: **${med.toFixed(2)}** (target ≤ ${TARGET}): ` +
      `**${met ? 'met' : 'not met'}**.`,
    `- Median time to Save: agent ${medAgent.toFixed(1)} s, manual ${medManual.toFixed(1)} s ` +
      `(ratio of medians ${(medAgent / medManual).toFixed(2)}).`,
    `- Requests where the agent did worse than the target or needed more edits: ` +
      (lost.length ? lost.map((r) => r.id).join(', ') : 'none') +
      ' (explained in "Where the agent lost").',
    '',
    '### Raw events',
    '',
  );
  if (rawLines.length) {
    out.push('```json', ...rawLines, '```');
  } else {
    out.push('_No `plan session` line was found for these sessions._');
  }
  return out.join('\n');
}

/** Replaces the body of the section `## <heading>` (up to the next "## " heading). */
export function replaceSection(doc, heading, body) {
  const marker = `\n## ${heading}\n`;
  const start = doc.indexOf(marker);
  if (start < 0) throw new Error(`no "## ${heading}" section in docs/manual-vs-agent.md`);
  const bodyStart = start + marker.length;
  const next = doc.indexOf('\n## ', bodyStart);
  return doc.slice(0, bodyStart) + '\n' + body + '\n' + (next < 0 ? '' : doc.slice(next));
}

export const replaceResults = (doc, body) => replaceSection(doc, 'Results', body);

const isSessionLine = (ids) => (j) =>
  String(j.message).startsWith('plan session') && ids.has(j.fields?.session_id);

async function main() {
  const a = args(process.argv.slice(2));
  const token = process.env.ATP_ADMIN_TOKEN;
  const api = (process.env.ATP_API_URL ?? 'https://ai-travel-api.duyitlor.dev').replace(/\/$/, '');
  if (!token) fail('set ATP_ADMIN_TOKEN to an admin or observer access token');
  for (const k of ['from', 'to', 'runner', 'seen', 'why']) if (!a[k]) fail(`--${k} is required`);
  let why;
  try {
    why = JSON.parse(readFileSync(a.why, 'utf8'));
  } catch (e) {
    fail(`--why ${a.why}: ${e.message}`);
  }
  const from = Date.parse(a.from);
  const to = Date.parse(a.to);
  if (Number.isNaN(from) || Number.isNaN(to) || from >= to)
    fail('--from and --to must be ISO times, from < to');
  const hours = Math.ceil((Date.now() - from) / 3_600_000);
  if (hours > 168) fail('the window starts more than 168 h ago: 5.17 only looks back 7 days');

  const res = await fetch(`${api}/admin/plan-sessions?hours=${Math.max(1, hours)}`, {
    headers: { Authorization: `Bearer ${token}` },
  });
  if (!res.ok) fail(`GET /admin/plan-sessions answered ${res.status}`);
  const body = await res.json();
  const saved = body.sessions
    .filter((s) => s.savedAt !== null && s.mode !== null)
    .filter((s) => {
      const t = Date.parse(s.openedAt);
      return t >= from && t <= to;
    })
    .sort((x, y) => Date.parse(x.openedAt) - Date.parse(y.openedAt));

  let rows;
  try {
    rows = pair(saved);
  } catch (e) {
    console.error(saved.map((s) => `${s.openedAt} ${s.mode} ${s.id}`).join('\n'));
    fail(e.message);
  }

  let lostText;
  try {
    lostText = renderLost(rows, why);
  } catch (e) {
    fail(e.message);
  }

  const ids = new Set(saved.map((s) => s.id));
  const wanted = isSessionLine(ids);
  let rawLines;
  if (a.log) {
    rawLines = readFileSync(a.log, 'utf8')
      .split(/\r?\n/)
      .filter((line) => {
        if (!line.startsWith('{')) return false;
        try {
          return wanted(JSON.parse(line));
        } catch {
          return false;
        }
      });
  } else {
    // The stored log (admin.md 5.18): every line naming the session id, newest first.
    const found = [];
    for (const s of saved) {
      const logs = await fetch(`${api}/admin/logs?id=${s.id}&hours=${Math.max(1, hours)}`, {
        headers: { Authorization: `Bearer ${token}` },
      });
      if (!logs.ok) fail(`GET /admin/logs?id=${s.id} answered ${logs.status}`);
      for (const l of (await logs.json()).lines) {
        if (wanted(l)) found.push({ time: l.time, line: JSON.stringify(l) });
      }
    }
    rawLines = found.sort((x, y) => Date.parse(x.time) - Date.parse(y.time)).map((x) => x.line);
  }

  const text = render(rows, { runner: a.runner, seen: a.seen, from: a.from, to: a.to, rawLines });
  if (a.dry) {
    console.log(text, '\n\n## Where the agent lost\n\n' + lostText);
    return;
  }
  const doc = replaceSection(
    replaceResults(readFileSync(DOC, 'utf8'), text),
    'Where the agent lost',
    lostText,
  );
  writeFileSync(DOC, doc);
  console.log(`wrote the results of ${rows.length} requests to docs/manual-vs-agent.md`);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) {
  main().catch((e) => fail(e.message));
}
