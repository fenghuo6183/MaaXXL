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

test('native unjoined guild request reads only a numeric save path without payload', () => {
  const state = Object.freeze({items: Object.freeze({13: 20})});
  for (const path of ['/g/guild/save/0', '/g/guild/save/123456']) {
    assert.deepEqual(guildRoute({path, state, method: 'GET', body: []}), [8, 0]);
    assert.equal(guildRoute({path, state, method: 'GET', body: [8, 1]}), null);
    assert.equal(guildRoute({path, state, method: 'POST', body: []}), null);
    assert.equal(guildRoute({path, state, body: []}), null);
  }
  for (const suffix of ['', 'n', '-1', '3.5', '2/other', '12x', '1\n']) {
    assert.equal(guildRoute({path:'/g/guild/save/' + suffix, state, method: 'GET', body: []}), null);
  }
  assert.deepEqual(state, {items: {13:20}});
});
