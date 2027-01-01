'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const {guildRoute} = require('./guild.js');

test('new offline save has no guild or pending applications', () => {
  const state = {};
  for (const path of ['/g/guild', '/g/guild/applieds']) {
    assert.deepEqual(guildRoute({path, state, body: []}), []);
  }
  assert.deepEqual(state, {});
});

test('unrelated requests, unknown actions and donations are not acknowledged', () => {
  const state = {};
  for (const path of ['/g/mission', '/g/guild/donate', '/g/guild/unknown', '/g/guild/new']) {
    assert.equal(guildRoute({path, state, body: []}), null);
  }
  assert.deepEqual(state, {});
});

test('guild tasks follow the packaged daily cutover, refuse early claims and survive a restart', () => {
  const {enterGuild, syncGuildMissions, canClaimGuildMission} = require('./guild.js');
  const tasks = [[12001,8,0,0,301,0,3,12001], [12002,8,0,0,301,0,5,12002]];
  const mission = {progress: {99: 4}, claimed: {99: 1}};
  const day = '2027-01-01';
  const profile = {guild: {id: 1, members: [10,20,30,40,50], self: 10}};
  assert.equal(canClaimGuildMission({}, tasks[0], day), false);
  assert.equal(enterGuild(profile, day), true);
  assert.equal(enterGuild(profile, day), false);
  assert.equal(canClaimGuildMission(profile, tasks[0], day), false);
  assert.equal(enterGuild(profile, day, 99), false);
  assert.equal(enterGuild(profile, day, 20), true);
  assert.equal(enterGuild(profile, day, 30), true);
  syncGuildMissions(profile, mission, tasks, day);
  assert.deepEqual(mission.progress, {99:4,12001:3,12002:3});
  assert.equal(canClaimGuildMission(profile, tasks[0], day), true);
  assert.equal(canClaimGuildMission(profile, tasks[1], day), false);
  mission.claimed[12001] = 1;
  const restored = JSON.parse(JSON.stringify(profile));
  assert.equal(enterGuild(restored, day), false);
  syncGuildMissions(restored, mission, tasks, day);
  assert.equal(mission.claimed[12001], 1);
  assert.equal(enterGuild(restored, '2026-12-31'), false);
  syncGuildMissions(restored, mission, tasks, '2026-12-31');
  assert.equal(mission.claimed[12001], 1);
  assert.equal(canClaimGuildMission(restored, tasks[0], '2026-12-31'), false);
  syncGuildMissions(restored, mission, tasks, '2027-01-02');
  assert.deepEqual(mission.claimed, {99:1});
  assert.deepEqual(mission.progress, {99:4,12001:0,12002:0});
  assert.equal(enterGuild(restored,'2027-01-02'),true);
  assert.equal(canClaimGuildMission(restored, tasks[0], '2027-01-02'),false);
});

function readVarint(buf, pos) {
  let r = 0, sh = 0;
  while (pos < buf.length) {
    const b = buf[pos++];
    r |= (b & 0x7f) << sh;
    if (!(b & 0x80)) break;
    sh += 7;
  }
  return [r >>> 0, pos];
}
function parse(buf) {
  const out = {};
  let pos = 0;
  while (pos < buf.length) {
    let tag; [tag, pos] = readVarint(buf, pos);
    const f = tag >> 3, w = tag & 7;
    if (w === 0) { let v; [v, pos] = readVarint(buf, pos); out[f] = v; }
    else if (w === 2) { let len; [len, pos] = readVarint(buf, pos); out[f] = Array.from(buf.slice(pos, pos + len)); pos += len; }
    else throw new Error('unexpected wire type ' + w);
  }
  return out;
}
function decode(ctx) {
  const state = ctx.state;
  return parse(ctx.guildRouteOut);
}

test('entering the mock guild from a fresh offline save returns a valid GuildSaveResponse', () => {
  const state = {};
  const out = guildRoute({path:'/g/guild/save/0', state, method:'GET', body:[]});
  assert.ok(Array.isArray(out) && out.length > 20);
  const top = parse(out);
  assert.ok(Array.isArray(top[1]), 'field 1 must be the length-delimited Guild message');
  const guild = parse(Buffer.from(top[1]));
  assert.equal(guild[1], 900001);
  assert.equal(guild[6], 582266753);
  assert.equal(guild[8], 1);
  assert.equal(guild[21], 1);
  assert.equal(guild[19], 10000, 'mascot must be a packed Spine character so GuildMain finishes loading');
  assert.equal(Buffer.from(guild[3]).toString('utf8'), 'XXL模拟公会');
  assert.ok(Buffer.from(guild[4]).toString('utf8').length > 0);
  assert.ok(Array.isArray(guild[5]));
  const icon = parse(Buffer.from(guild[5]));
  assert.equal(icon[1], 1);
  assert.equal(icon[2], 1);
  assert.equal(Array.isArray(guild[12]), true);
  const member = parse(Buffer.from(guild[12]));
  assert.equal(member[1], 582266753);
  assert.equal(member[2], 1);
  assert.equal(state.guild.mock, true);
  assert.equal(state.guild.self, 582266753);
  assert.equal(state.guild.members.length, 15);
  assert.equal(state.guild.attendance.day, guildDayKeyForTest());
  assert.equal(state.guild.attendance.signed.length, 15);
});

function guildDayKeyForTest() {
  const shifted = new Date((Math.floor(Date.now() / 1000) + 3 * 3600) * 1000);
  return shifted.getUTCFullYear() + '-' + String(shifted.getUTCMonth() + 1).padStart(2, '0') + '-' + String(shifted.getUTCDate()).padStart(2, '0');
}

test('mock guild reuses persisted state and signs each member once per game day', () => {
  const state = {guild: {id:77, self:10, members:[10,20,30], mock:true, name:'持久公会', mascotId:0}};
  const a = guildRoute({path:'/g/guild/save/77', state, method:'GET', body:[]});
  const b = guildRoute({path:'/g/guild/save/77', state, method:'GET', body:[]});
  assert.deepEqual(a, b);
  const guild = parse(Buffer.from(parse(a)[1]));
  assert.equal(guild[1], 77);
  assert.equal(Buffer.from(guild[3]).toString('utf8'), '持久公会');
  assert.equal(state.guild.attendance.signed.length, 3);
  assert.equal(state.guild.attendance.signed.filter((x) => x === 10).length, 1);
  assert.equal(guild[19], 10000, 'saves written with mascot 0 are repaired on next load');
});

test('member list and recommendation use the same mock guild identity', () => {
  const state = {};
  guildRoute({path:'/g/guild/save/0', state, method:'GET', body:[]});
  const ml = parse(guildRoute({path:'/g/guild/member/list', state, method:'GET', body:[]}));
  assert.equal(ml[1], 0);
  const gm = parse(Buffer.from(ml[2]));
  assert.equal(gm[1], 582266753);
  assert.equal(gm[2], 1);
  const rec = parse(guildRoute({path:'/g/guild/recommend', state, method:'GET', body:[]}));
  const simple = parse(Buffer.from(rec[1]));
  assert.equal(simple[1], 900001);
  assert.equal(Buffer.from(simple[3]).toString('utf8'), 'XXL模拟公会');
});

test('malformed save paths and non-GET save requests are left to other handlers', () => {
  const state = {};
  for (const path of ['/g/guild/save/', '/g/guild/save/n', '/g/guild/save/-1', '/g/guild/save/3.5', '/g/guild/save/2/other']) {
    assert.equal(guildRoute({path, state, method:'GET', body:[]}), null);
  }
  assert.equal(guildRoute({path:'/g/guild/save/0', state, method:'POST', body:[]}), null);
  assert.deepEqual(state, {});
});

function parseAll(buf) {
  const out = [];
  let pos = 0;
  while (pos < buf.length) {
    let tag, len;
    [tag, pos] = readVarint(buf, pos);
    const f = tag >> 3, w = tag & 7;
    if (w === 0) {
      let v;
      [v, pos] = readVarint(buf, pos);
      out.push({f, w, v});
    } else if (w === 2) {
      [len, pos] = readVarint(buf, pos);
      out.push({f, w, v: Array.from(buf.slice(pos, pos + len))});
      pos += len;
    } else throw new Error('unexpected wire type ' + w);
  }
  return out;
}

function readBigVarint(buf, pos) {
  let r = 0n, sh = 0n;
  while (pos < buf.length) {
    const b = buf[pos++];
    r |= BigInt(b & 0x7f) << sh;
    if (!(b & 0x80)) break;
    sh += 7n;
  }
  return [r, pos];
}

test('guild save carries the five mission states so the task panel shows attendance progress', () => {
  const state = {};
  const out = guildRoute({path:'/g/guild/save/0', state, method:'GET', body:[]});
  const guild = parse(Buffer.from(parse(out)[1]));
  assert.ok(Array.isArray(guild[16]), 'Guild field 16 Mission is required by GuildData');
  const mission = parseAll(Buffer.from(guild[16]));
  const states = mission.filter((x) => x.f === 1).map((x) => parseAll(Buffer.from(x.v)));
  assert.deepEqual(states.map((s) => s.find((x) => x.f === 1).v), [12001,12002,12003,12004,12005]);
  const now = Math.floor(Date.now() / 1000);
  for (const s of states) {
    assert.equal(s.find((x) => x.f === 2).v, 15);
    const exp = s.find((x) => x.f === 3).v;
    assert.ok(exp > now && exp <= now + 86400 + 3600);
  }
  assert.ok(mission.some((x) => x.f === 2), 'Mission.Success field 2 is always present');
});

test('claimed guild missions move from in_progress into Mission.Success.Archive', () => {
  const state = {adventure: {mission: {claimed: {'12001': 1}}}};
  const out = guildRoute({path:'/g/guild/save/0', state, method:'GET', body:[]});
  const guild = parse(Buffer.from(parse(out)[1]));
  const mission = parseAll(Buffer.from(guild[16]));
  const ids = mission.filter((x) => x.f === 1).map((x) => parseAll(Buffer.from(x.v)).find((y) => y.f === 1).v);
  assert.deepEqual(ids, [12002,12003,12004,12005]);
  const success = mission.find((x) => x.f === 2);
  const archive = parseAll(Buffer.from(success.v)).find((x) => x.f === 1);
  assert.ok(archive, 'archive bitfield should be present after a claim');
  const [bits] = readBigVarint(Buffer.from(archive.v), 0);
  assert.equal(bits >> 48n, 250n);
  assert.equal(bits & 1n, 1n);
});
