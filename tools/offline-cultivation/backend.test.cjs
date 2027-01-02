// Only the standalone growth module runs here. No Android host or real saves.
const assert = require('node:assert/strict');
const path = '/g/yiff/femdom/';
const [first, other] = Object.keys(data.cards).map(Number);
const [a, b, c] = data.cards[first];
const opened = id => ({id, opened: 1, played: 1});

function stateFor(id, cards, idx = 0, remainTimes = 4) {
  const ch = {id, flag: 68, femdom: {lv: 1, exp: 0, cards}, rune: {}, skins: [0], skillLv: []};
  return {growth: {inited: true, chars: {[id]: ch},
    yiff: {bound: [{idx, charId: id}], remainTimes, purchaseTimes: 0}}};
}

function send(state, endpoint, body = []) {
  const logs = [];
  const output = growthRoute({state, path: endpoint, body, login: [26, 0],
    glog: message => logs.push(message)});
  assert(!logs.some(s => s.includes('ERR')), logs.join('\n'));
  assert(Array.isArray(output) && output.length, endpoint);
  return output;
}

const codec = adventureRoute._pb;
function fields(bytes, number, sub = false) {
  const entries = codec.pbAll(codec.decode(bytes), number);
  return entries.filter(e => e.w === (sub ? 2 : 0)).map(e => e.v);
}

function loginFlag(state) {
  const bag = fields(send(state, '/g/loginres'), 3, true)[0];
  const character = fields(bag, 2, true)[0];
  return fields(character, 2)[0];
}

function finish(state, picks, idx = 0) {
  return send(state, path + 'finish', [8, idx, ...codec.fPackedVar(2, picks)]);
}

function draw(state, idx = 0) {
  const result = send(state, path + 'start', [8, idx]);
  const id = state.growth.yiff.bound.find(r => r.idx === idx).charId;
  assert.deepEqual(fields(result, 3), data.cards[id], 'manual play must still deal cards');
}

function skip(state, times = 1, idx = 0) {
  return send(state, path + 'start', [8, idx, 16, times]);
}

function assertLocked(state, idx = 0) {
  const remaining = state.growth.yiff.remainTimes;
  const before = JSON.stringify(state.growth.chars);
  const result = skip(state, 1, idx);
  assert.deepEqual(fields(result, 3), []);
  assert.deepEqual(fields(result, 4), [0], 'premature skip must grant no experience');
  assert.equal(state.growth.yiff.remainTimes, remaining);
  assert.equal(JSON.stringify(state.growth.chars), before);
}

const wrong = Object.keys(data.cardType).map(Number)
  .find(id => ![a, b, c].includes(id) && data.cardType[id] === data.cardType[a]);
assert(wrong);
const progress = stateFor(first, []);
draw(progress);
assert.deepEqual(fields(finish(progress, [a, b, wrong]), 2), [15000]);
assert.equal(loginFlag(progress), 68);
draw(progress);
assert.deepEqual(fields(finish(progress, [wrong, wrong, c]), 2), [10000]);
assert.deepEqual(progress.growth.chars[first].femdom.cards, [a, b, c].map(opened));
assert.equal(loginFlag(progress), 68, 'two incomplete games must not unlock acceleration');
assertLocked(progress);
draw(progress);
finish(progress, [a, b, c]);
assert.equal(progress.growth.chars[first].flag, 84, 'one perfect game unlocks immediately');
assert.equal(loginFlag(JSON.parse(JSON.stringify(progress))), 84);

const ids = Object.keys(data.cards).map(Number);
assert.equal(ids.length, 55);
for (const id of ids) {
  const answers = data.cards[id];
  assert.equal(new Set(answers).size, 3);
  const misses = Object.keys(data.cardType).map(Number).filter(k => !answers.includes(k));
  for (let mask = 0; mask < 8; mask++) {
    const idx = mask % 3;
    const state = stateFor(id, [], idx);
    draw(state, idx);
    const picks = answers.map((card, i) => mask & (1 << i) ? card : misses[i]);
    const result = finish(state, picks, idx);
    const correct = picks.filter(card => answers.includes(card)).length;
    assert.deepEqual(fields(result, 2), [5000 + 5000 * correct]);
    assert.equal(fields(result, 4, true).length, correct);
    const expected = mask === 7 ? 84 : 68;
    assert.equal(state.growth.chars[id].flag, expected);
    assert.equal(loginFlag(state), expected);
    const restored = JSON.parse(JSON.stringify(state));
    assert.equal(loginFlag(restored), expected);
    if (mask === 7) {
      const manual = send(restored, path + 'start', [8, idx]);
      assert.deepEqual(fields(manual, 3), []);
      assert.equal(restored.growth.yiff.remainTimes, 3);
      const batch = skip(restored, 2, idx);
      assert.deepEqual(fields(batch, 3), []);
      assert.deepEqual(fields(batch, 4), [40000]);
      assert.deepEqual(fields(batch, 2), [1]);
      assert.equal(restored.growth.yiff.remainTimes, 1);
      assert.equal(restored.growth.yiff.purchaseTimes, 0);
      assert.equal(loginFlag(restored), 84);
    } else {
      assertLocked(restored, idx);
      draw(restored, idx);
    }
  }
}

for (const cards of [[], [opened(a), opened(b), {id: c, opened: 1, played: 0}],
                     [a, b, c].map(opened), data.cards[other].map(opened)]) {
  const old = stateFor(first, cards);
  const ch = old.growth.chars[first];
  ch.flag = 84;
  ch.femdom.lv = data.boundLv[3].length;
  const previous = JSON.stringify(ch.femdom);
  assert.equal(loginFlag(old), 68, 'clear the earlier false unlock and preserve other bits');
  assert.equal(JSON.stringify(ch.femdom), previous);
  assertLocked(old);
  draw(old);
  finish(old, [a, b, wrong]);
  assert.equal(ch.flag, 68, 'max bond does not grant acceleration');
  assertLocked(old);
}

const stale = stateFor(first, []);
stale.growth.chars[first].flag |= 16;
assert.deepEqual(fields(skip(stale), 4), [0], 'ignore stale flag even before login');
assert.equal(stale.growth.yiff.remainTimes, 4);
for (const picks of [[a, a, c], [a, b], [a, b, c, wrong], [a, b, 0]]) {
  const state = stateFor(first, []);
  draw(state);
  finish(state, picks);
  assert.equal(loginFlag(state), 68);
  assertLocked(state);
}

const replay = stateFor(first, []);
finish(replay, [a, b, c]);
assert.equal(loginFlag(replay), 68, 'no valid start');
draw(replay);
finish(replay, [a, b, wrong]);
finish(replay, [a, b, c]);
assert.equal(loginFlag(replay), 68, 'cannot settle the same play twice');
draw(replay);
replay.growth.yiff.bound[0].charId = other;
finish(replay, data.cards[other]);
assert.equal(loginFlag(replay), 68);
assertLocked(replay);

const limited = stateFor(first, [], 2, 2);
draw(limited, 2);
finish(limited, [c, a, b], 2);
assert.equal(loginFlag(limited), 84);
assert.deepEqual(fields(skip(limited, 3, 2), 4), [20000]);
assert.equal(limited.growth.yiff.remainTimes, 0);
assert.deepEqual(fields(skip(limited, 1, 2), 4), [0]);
assert.equal(limited.growth.yiff.remainTimes, 0);
const missing = stateFor(first, []);
const before = JSON.stringify(missing);
send(missing, path + 'start', [8, 1]);
assert.equal(JSON.stringify(missing), before);
console.log('PASS 55 partners x 8 round outcomes, split games, legacy flags, reload, duplicates, room and PLAY limits');
