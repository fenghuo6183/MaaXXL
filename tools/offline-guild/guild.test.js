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
function countFields(buf, want) {
  let pos = 0, n = 0;
  while (pos < buf.length) {
    let tag; [tag, pos] = readVarint(buf, pos);
    const f = tag >> 3, w = tag & 7;
    if (w === 0) { let v; [v, pos] = readVarint(buf, pos); }
    else if (w === 2) { let len; [len, pos] = readVarint(buf, pos); if (f === want) n++; pos += len; }
    else throw new Error('unexpected wire type ' + w);
  }
  return n;
}
function fieldBytes(buf, want) {
  const out = [];
  let pos = 0;
  while (pos < buf.length) {
    let tag; [tag, pos] = readVarint(buf, pos);
    const f = tag >> 3, w = tag & 7;
    if (w === 0) { let v; [v, pos] = readVarint(buf, pos); }
    else if (w === 2) { let len; [len, pos] = readVarint(buf, pos); if (f === want) out.push(buf.slice(pos, pos + len)); pos += len; }
    else throw new Error('unexpected wire type ' + w);
  }
  return out;
}
function intFields(buf, want) {
  const out = [];
  let pos = 0;
  while (pos < buf.length) {
    let tag; [tag, pos] = readVarint(buf, pos);
    const f = tag >> 3, w = tag & 7;
    if (w === 0) { let v; [v, pos] = readVarint(buf, pos); if (f === want) out.push(v); }
    else if (w === 2) { let len; [len, pos] = readVarint(buf, pos); pos += len; }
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
  assert.deepEqual(parse(a)[1], parse(b)[1], 'guild payload is unchanged on the next visit');
  assert.ok(Array.isArray(parse(a)[2]), 'first visit of the day carries sign-in rewards');
  assert.equal(parse(b)[2], undefined, 'sign-in rewards are not repeated on the same day');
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

function packedInts(buf) {
  const out = []; let pos = 0;
  while (pos < buf.length) { let v; [v, pos] = readVarint(buf, pos); out.push(v); }
  return out;
}

test('entering the guild awards sign-in materials once per day and sends reward + final counts', () => {
  const state = {};
  const firstRaw = guildRoute({path:'/g/guild/save/0', state, method:'GET', body:[]});
  const firstAll = parseAll(Buffer.from(firstRaw));
  const first = parse(Buffer.from(firstRaw));
  const guild = parse(Buffer.from(first[1]));
  assert.equal(guild[17], 1, 'signin_number matches the emitted member list');
  const rewards = firstAll.filter(x => x.f === 2);
  assert.equal(rewards.length, 3);
  const finalItems = firstAll.filter(x => x.f === 3);
  assert.equal(finalItems.length, 4, 'three sign-in rewards plus daily escape energy');
  assert.equal(state.adventure.items[29], 150);
  assert.equal(state.adventure.items[30012], 10);
  assert.equal(state.adventure.items[21005], 5);
  assert.equal(state.adventure.items[13], 100);
  const second = parse(guildRoute({path:'/g/guild/save/0', state, method:'GET', body:[]}));
  assert.equal(second[2], undefined);
  assert.equal(state.adventure.items[30012], 10, 'no duplicate award on re-entry');
  const restored = JSON.parse(JSON.stringify(state));
  assert.equal(parse(guildRoute({path:'/g/guild/save/0', state:restored, method:'GET', body:[]}))[2], undefined);
});

test('wish pool can make, inspect and receive a filled wish, then clears it', () => {
  const state = {};
  let top = parse(guildRoute({path:'/g/guild/wish', state, method:'GET', body:[]}));
  assert.equal(top[1], 1);
  let emptyInfo = parse(Buffer.from(top[2]));
  assert.equal(emptyInfo[1], 582266753, 'empty self slot keeps the member entry');
  assert.equal(emptyInfo[2], undefined, 'no item chosen yet');
  assert.ok(Array.isArray(top[3]), 'pool state is present');
  const pool = parse(Buffer.from(top[3]));
  assert.equal(pool[1], 1);
  let res = parse(guildRoute({path:'/g/guild/wish/post', state, method:'POST', body:guildFieldForTest(1, 10001)}));
  assert.equal(res[1], 1);
  top = parse(guildRoute({path:'/g/guild/wish', state, method:'GET', body:[]}));
  const info = parse(Buffer.from(top[2]));
  assert.equal(info[1], 582266753);
  assert.equal(info[2], 10001);
  assert.deepEqual(packedInts(Buffer.from(info[3])), [3, 3, 3]);
  res = parse(guildRoute({path:'/g/guild/wish/receive', state, method:'POST', body:[]}));
  assert.equal(res[1], 1);
  assert.equal(state.adventure.items[10001], 5);
  assert.ok(Array.isArray(res[2]) && Array.isArray(res[3]), 'get_items and final_items are both encoded');
  res = parse(guildRoute({path:'/g/guild/wish/receive', state, method:'POST', body:[]}));
  assert.notEqual(res[1], 1, 'an empty wish cannot be received twice');
  top = parse(guildRoute({path:'/g/guild/wish', state, method:'GET', body:[]}));
  emptyInfo = parse(Buffer.from(top[2]));
  assert.equal(emptyInfo[1], 582266753, 'self slot stays for the next wish');
  assert.equal(emptyInfo[2], undefined, 'self wish is gone after receiving');
});

function guildFieldForTest(no, value) {
  const out = []; let n = value;
  const tag = (no << 3) | 0;
  const enc = (x) => { const r = []; do { let b = x & 0x7f; x >>>= 7; if (x) b |= 0x80; r.push(b); } while (x); return r; };
  out.push(...enc(tag), ...enc(n)); return out;
}

test('pool donation consumes stars and raises the pool record', () => {
  const state = {adventure:{items:{14:999,15:999,16:999}}};
  guildRoute({path:'/g/guild/save/0', state, method:'GET', body:[]});
  const body = [0x0a, 0x03, 0x02, 0x03, 0x01]; // field 1 packed [2,3,1]
  const res = parse(guildRoute({path:'/g/guild/pool/donate', state, method:'POST', body}));
  assert.equal(res[1], 1);
  assert.equal(state.adventure.items[14], 997);
  assert.equal(state.adventure.items[15], 996);
  assert.equal(state.adventure.items[16], 998);
  const pool = parse(Buffer.from(res[4]));
  assert.deepEqual(packedInts(Buffer.from(pool[2])), [2,3,1,0]);
  assert.equal(state.guild.pool.todayDonatedCount, 1);
});

test('guild save exposes an unlocked dungeon and floor endpoint returns a valid GridMap', () => {
  const state = {};
  const saveRaw = guildRoute({path:'/g/guild/save/0', state, method:'GET', body:[]});
  const top = parse(Buffer.from(saveRaw));
  const guild = parse(Buffer.from(top[1]));
  const dungeon = parse(Buffer.from(guild[22]));
  assert.equal(dungeon[4], 1, 'dungeon state 1 opens the playable GuildDungeon UI; state 2 is settlement');
  assert.deepEqual(packedInts(Buffer.from(dungeon[3])), [10101, 10102, 10103]);
  assert.ok(dungeon[5] > Math.floor(Date.now()/1000));
  const floor = parse(guildRoute({path:'/g/guild/dungeon/floor/1', state, method:'GET', body:[]}));
  assert.equal(floor[2], 0, 'dungeon responses use code 0 for success');
  assert.equal(floor[3], 1);
  const floorDefault = parse(guildRoute({path:'/g/guild/dungeon/floor/', state, method:'GET', body:[]}));
  assert.equal(floorDefault[2], 0, 'initial dungeon entry requests floor/ without an index');
  assert.equal(floorDefault[3], 1);
  const grid = parse(Buffer.from(floor[1]));
  assert.equal(grid[1], 10101);
  assert.equal(grid[2], 5);
  assert.equal(grid[3], 5);
  assert.equal(countFields(Buffer.from(floor[1]), 4), 25, 'every grid cell must be present or grid analysis throws on a null cell');
  const cellBufs = fieldBytes(Buffer.from(floor[1]), 4);
  const cells = cellBufs.map((raw) => parse(Buffer.from(raw)));
  const at = (x, y) => cells.find((c) => c[1] === x && c[2] === y);
  const rawAt = (x, y) => cellBufs[cells.findIndex((c) => c[1] === x && c[2] === y)];
  assert.equal(at(2, 2)[3], 1, 'entry marker object');
  assert.equal(at(0, 0)[3], 901, 'reward chest object');
  assert.equal(at(2, 0)[3], 911, 'second known reward chest object');
  assert.equal(at(4, 0)[3], 901, 'reward chest object');
  assert.equal(at(0, 4)[3], 911, 'reward chest object');
  assert.equal(at(2, 4)[3], 901, 'reward chest object');
  assert.equal(at(4, 4)[3], 911, 'reward chest object');
  assert.deepEqual(intFields(rawAt(4, 0), 4), [0]);
  assert.equal(at(1, 2)[3], 0, 'unused cell stays walkable empty');
  assert.equal(state.adventure.items[29], 150, 'daily guild entry tops up escape energy');
  const final = parseAll(Buffer.from(saveRaw)).filter(x => x.f === 3).map(x => parse(Buffer.from(x.v)));
  assert.ok(final.some((item) => item[1] === 29), 'save response pushes energy to item bag');
  const stats = parse(guildRoute({path:'/g/guild/dungeon/stats', state, method:'GET', body:[]}));
  assert.equal(stats[1], 0, 'stats code 0 keeps the panel open');
});

test('blank shard wishes use their client rarity star requirements', () => {
  const state = {};
  guildRoute({path:'/g/guild/save/0', state, method:'GET', body:[]});
  for (const [id, stars] of [[30001, 5], [30002, 10], [30003, 20], [30004, 50]]) {
    let res = parse(guildRoute({path:'/g/guild/wish/post', state, method:'POST', body:guildFieldForTest(1, id)}));
    assert.equal(res[1], 1);
    let top = parse(guildRoute({path:'/g/guild/wish', state, method:'GET', body:[]}));
    let info = parse(Buffer.from(top[2]));
    assert.equal(info[2], id);
    assert.deepEqual(packedInts(Buffer.from(info[3])), [stars, stars, stars]);
    res = parse(guildRoute({path:'/g/guild/wish/receive', state, method:'POST', body:[]}));
    assert.equal(res[1], 1);
    assert.equal(state.adventure.items[id], 1);
  }
});

test('older saves with an unfilled wish are normalized to claimable stars', () => {
  const state = {guild:{wish:{itemId:30004, stars:[5,5,5,5], todayDonatedCount:0, dayKey:'2027-01-01'}}};
  guildRoute({path:'/g/guild/wish', state, method:'GET', body:[]});
  assert.deepEqual(state.guild.wish.stars, [50,50,50]);
  const res = parse(guildRoute({path:'/g/guild/wish/receive', state, method:'POST', body:[]}));
  assert.equal(res[1], 1);
  assert.equal(state.adventure.items[30004], 1);
});

test('store refresh rotation changes goods within each group without duplicates', () => {
  const {guildRotateStore} = require('./guild.js');
  const groups = {'11': Array.from({length:9},(_,i)=>[2000+i,1,1,10]), '12': Array.from({length:12},(_,i)=>[3000+i,1,1,10])};
  const rst = {storeId:'1', refreshTimes:6, products:[{productId:0,groupId:11,itemId:2000},{productId:1,groupId:11,itemId:2001},{productId:2,groupId:12,itemId:3000}]};
  guildRotateStore(rst, groups);
  const a = rst.products.map(p => p.itemId);
  assert.notEqual(a[0], 2000); assert.notEqual(a[1], 2001); assert.notEqual(a[2], 3000);
  assert.notEqual(a[0], a[1], 'same-group products do not duplicate');
  rst.refreshTimes = 7; guildRotateStore(rst, groups);
  const b = rst.products.map(p => p.itemId);
  assert.notDeepEqual(b, a, 'another refresh produces another combination');
  assert.ok(groups['11'].some(g => g[0] === b[0]));
});
