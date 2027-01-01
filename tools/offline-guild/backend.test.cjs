const assert = require('node:assert/strict');
const codec = adventureRoute._pb;
let state = {};
let now = Date.UTC(2027,0,1,20,59);
Date.now = () => now;
function send(path, body) {
  const ctx = {state, path, url:path, body:body || []};
  return codec.decode(adventureRoute(ctx));
}
function claim(ids) {
  return send('/g/mission/complete', codec.fPackedVar(1, ids));
}
const ids = [12001,12002,12003,12004,12005];
send('/g/mission');
const balance = () => state.adventure.items[13] || 0;
const before = balance();
claim(ids);
assert.equal(balance(),before, 'must not grant guild currency before joining');
state.guild = {id:1,members:Array.from({length:15},(_,i)=>i+1),self:1};
const day='2027-01-01';
for(let i=1;i<=3;i++) enterGuild(state,day,i);
send('/g/mission');
assert.equal(state.adventure.mission.progress[12001],3);
claim(ids);
assert.equal(balance(), before+50, 'first tier');
state=JSON.parse(JSON.stringify(state));
claim(ids);
assert.equal(balance(),before+50,'duplicate after reload');
for(let i=4;i<=15;i++) enterGuild(state,day,i);
claim(ids);
assert.equal(balance(),before+350,'new tiers only');
now+=120000;
send('/g/mission');
claim(ids);
assert.equal(balance(),before+350,'no new visits after reset');
for(let i=1;i<=3;i++) enterGuild(state,'2027-01-02',i);
claim(ids);
assert.equal(balance(),before+400,'next day after 05:00');
now-=120000;
claim(ids);
assert.equal(balance(),before+400,'clock rollback');
// A different guild can have valid attendance on the old date. The reward
// ledger belongs to the same offline profile even after a save/reload.
state.guild = {id:2, members:[1,2,3,4,5], self:1,
  attendance:{day, signed:[1,2,3,4,5]}};
state=JSON.parse(JSON.stringify(state));
claim([12002]);
assert.equal(balance(),before+400,'switching guilds must not reopen yesterday after rollback');
state.guild = {id:3, members:[1,2,3,4,5], self:1};
assert.equal(enterGuild(state,day),false,'new guild must not accept backdated attendance');
assert.equal(state.guild.attendance,undefined,'rollback must not initialize the attendance record');
now+=120000;
for(let i=1;i<=5;i++) enterGuild(state,'2027-01-02',i);
claim([12001,12002,12002]);
assert.equal(balance(),before+460,'restored date grants the new five-member tier once');
state=JSON.parse(JSON.stringify(state));
claim(ids);
assert.equal(balance(),before+460,'restart after guild change');
console.log('PASS packaged adventure module, item 13 deltas 0, 50, 50, 350, 350, 400, 400, 400, 460, 460');
