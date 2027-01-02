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

function finish(state, picks) {
  return send(state, path + 'finish', codec.fPackedVar(2, picks));
}

const complete = stateFor(first, [a, b, c].map(opened));
const batch = send(complete, path + 'start', [16, 2]);
assert.deepEqual(fields(batch, 3), [], 'accelerating a complete set must not draw cards');
assert.deepEqual(fields(batch, 4), [40000]);
assert.deepEqual(fields(batch, 2), [2]);
assert.equal(complete.growth.yiff.remainTimes, 2);
assert.equal(complete.growth.yiff.purchaseTimes, 0);
assert.equal(complete.growth.chars[first].flag, 84);

const ids = Object.keys(data.cards).map(Number);
assert.equal(ids.length, 55);
for (const id of ids) {
  const answers = data.cards[id];
  assert.equal(new Set(answers).size, 3);
  for (let mask = 0; mask < 8; mask++) {
    const cards = answers.filter((_, i) => mask & (1 << i)).map(opened);
    const state = stateFor(id, cards, mask % 3);
    assert.equal(loginFlag(state), mask === 7 ? 84 : 68);
    assert.equal(loginFlag(JSON.parse(JSON.stringify(state))), mask === 7 ? 84 : 68);
    const before = JSON.stringify(state);
    const manual = send(state, path + 'start', [8, mask % 3]);
    if (mask === 7) {
      assert.deepEqual(fields(manual, 3), []);
      assert.equal(JSON.stringify(state), before, 'stale draw consumes nothing');
    } else {
      assert.deepEqual(fields(manual, 3), answers);
      assert.equal(state.growth.yiff.remainTimes, 3);
    }
  }
}
const wrong = Object.keys(data.cardType).map(Number)
  .find(id => id !== a && ![b,c].includes(id) && data.cardType[id] === data.cardType[a]);
assert(wrong);
const progress = stateFor(first, []);
const ch = progress.growth.chars[first];
assert.deepEqual(fields(finish(progress, [a, a, wrong]), 2), [10000]);
assert.deepEqual(ch.femdom.cards, [opened(a)]);
assert.equal(loginFlag(progress), 68);
finish(progress, [b]);
assert.equal(loginFlag(progress), 68);
const last = finish(progress, [c]);
assert.equal(ch.flag, 84, 'third distinct answer must persist immediately');
assert.equal(fields(last, 4, true).length, 3);
assert.deepEqual(ch.femdom.cards, [a,b,c].map(opened));
assert.equal(loginFlag(JSON.parse(JSON.stringify(progress))), 84);

for (const cards of [
  [opened(a), opened(a), opened(b), opened(wrong), {id: c, opened: 0, played: 1}],
  data.cards[other].map(opened),
]) {
  const partial = stateFor(first, cards);
  assert.equal(loginFlag(partial), 68);
  const before = JSON.stringify(partial);
  assert.deepEqual(fields(send(partial, path + 'start', [16, 1]), 3), []);
  assert.equal(JSON.stringify(partial), before);
}
const legacy = stateFor(first, [opened(a), opened(b), {id: c, opened: 1, played: 0}]);
assert.equal(loginFlag(legacy), 84, 'preserve cards already opened by the original build');
const empty = stateFor(first, [a,b,c].map(opened), 1, 0);
const emptyResult = send(empty, path + 'start', [8, 1, 16, 1]);
assert.deepEqual(fields(emptyResult, 4), [0]);
assert.equal(empty.growth.chars[first].femdom.exp, 0);
const limited = stateFor(first, [a,b,c].map(opened), 2, 1);
const limitedResult = send(limited, path + 'start', [8, 2, 16, 3]);
assert.deepEqual(fields(limitedResult, 4), [20000]);
assert.deepEqual(fields(limitedResult, 2), [0]);
const missing = stateFor(first, []);
const before = JSON.stringify(missing);
send(missing, path + 'start', [8, 1]);
assert.equal(JSON.stringify(missing), before);
console.log('PASS 55 partners x 8 subsets, reload, finish, stale draw, skip, room and PLAY limits');
