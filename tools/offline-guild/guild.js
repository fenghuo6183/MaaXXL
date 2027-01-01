// Pure offline business logic for the standalone 1.7.3 backend.
// Returning null delegates to the existing backend. [] is an empty protobuf.
var GUILD_SELF_ID = 582266753;
var GUILD_ID = 900001;
// A real packed Spine character id (spine_character_10000_0 exists in the APK).
// GuildMain only reveals its UI after the mascot skeleton asset has loaded.
var GUILD_MASCOT_NPC_ID = 10000;

function guildDayKey(ts) {
  var shifted = new Date((ts + 3 * 3600) * 1000);
  var y = shifted.getUTCFullYear(), m = shifted.getUTCMonth() + 1, d = shifted.getUTCDate();
  return y + '-' + (m < 10 ? '0' : '') + m + '-' + (d < 10 ? '0' : '') + d;
}

function guildVarint(n) {
  if (n < 0) n = n + 4294967296;
  n = Math.floor(n) >>> 0;
  var out = [];
  while (true) {
    var b = n & 0x7f;
    n = n >>> 7;
    if (n) out.push(b | 0x80); else { out.push(b); break; }
  }
  return out;
}

function guildJoin() {
  var out = [];
  for (var i = 0; i < arguments.length; i++) {
    var part = arguments[i];
    for (var j = 0; j < part.length; j++) out.push(part[j]);
  }
  return out;
}

function guildField(no, value) {
  return guildJoin(guildVarint((no << 3) | 0), guildVarint(value));
}
function guildBytes(no, bytes) {
  return guildJoin(guildVarint((no << 3) | 2), guildVarint(bytes.length), bytes);
}
function guildReadVarint(buf, pos) {
  var r = 0, sh = 0;
  while (pos < buf.length) {
    var b = buf[pos++];
    r += (b & 0x7f) * Math.pow(2, sh);
    if (!(b & 0x80)) break;
    sh += 7;
    if (sh > 56) break;
  }
  return [r, pos];
}
function guildGetVar(buf, no, dflt) {
  if (!buf || !buf.length) return dflt;
  var pos = 0;
  while (pos < buf.length) {
    var tag; tag = guildReadVarint(buf, pos); pos = tag[1];
    var field = Math.floor(tag[0] / 8), wire = tag[0] & 7;
    if (wire === 0) {
      var v; v = guildReadVarint(buf, pos); pos = v[1];
      if (field === no) return v[0];
    } else if (wire === 2) {
      var l; l = guildReadVarint(buf, pos); pos = l[1];
      if (field === no) return dflt;
      pos += l[0];
    } else return dflt;
  }
  return dflt;
}
function guildGetPacked(buf, no, count) {
  var out = [], i;
  for (i = 0; i < count; i++) out.push(0);
  if (!buf || !buf.length) return out;
  var pos = 0, seen = 0;
  while (pos < buf.length) {
    var tag; tag = guildReadVarint(buf, pos); pos = tag[1];
    var field = Math.floor(tag[0] / 8), wire = tag[0] & 7;
    if (wire === 0) {
      var v; v = guildReadVarint(buf, pos); pos = v[1];
      if (field === no) { if (seen < count) out[seen] = v[0]; seen++; }
    } else if (wire === 2) {
      var l; l = guildReadVarint(buf, pos); pos = l[1];
      var end = pos + l[0];
      if (field === no && seen < count) {
        var p = pos;
        while (p < end && seen < count) {
          var n; n = guildReadVarint(buf, p); p = n[1]; out[seen++] = n[0];
        }
      }
      pos = end;
    } else return out;
  }
  return out;
}
function guildUtf8(value) {
  value = String(value == null ? '' : value);
  var out = [];
  for (var i = 0; i < value.length; i++) {
    var c = value.charCodeAt(i);
    if (c < 0x80) out.push(c);
    else if (c < 0x800) out.push(0xc0 | (c >> 6), 0x80 | (c & 0x3f));
    else if (c >= 0xd800 && c <= 0xdbff && i + 1 < value.length) {
      var c2 = value.charCodeAt(++i);
      var cp = 0x10000 + (((c & 0x3ff) << 10) | (c2 & 0x3ff));
      out.push(0xf0 | (cp >> 18), 0x80 | ((cp >> 12) & 0x3f), 0x80 | ((cp >> 6) & 0x3f), 0x80 | (cp & 0x3f));
    } else out.push(0xe0 | (c >> 12), 0x80 | ((c >> 6) & 0x3f), 0x80 | (c & 0x3f));
  }
  return out;
}
function guildStr(no, value) { return guildBytes(no, guildUtf8(value)); }
function guildPacked(no, values) {
  var out = [];
  for (var i = 0; i < values.length; i++) out = guildJoin(out, guildVarint(values[i]));
  return guildBytes(no, out);
}
function guildItemPb(id, qty) {
  return guildJoin(guildField(1, id), guildBytes(2, guildField(1, qty)));
}

// Only used by the mock guild. Items live in the adventure inventory (what the
// host persists and shows); growth's cache is kept in step when it exists.
function guildGrant(state, id, qty) {
  if (!state.adventure) state.adventure = {items: {}};
  if (!state.adventure.items) state.adventure.items = {};
  if (!state.adventure.dirtyItems) state.adventure.dirtyItems = {};
  var cur = Number(state.adventure.items[id] || 0);
  if (!isFinite(cur)) cur = 0;
  var next = cur + qty;
  state.adventure.items[id] = next;
  state.adventure.dirtyItems[id] = 1;
  if (state.growth && state.growth.items) {
    if (state.growth.items[id]) state.growth.items[id].qty = next;
    else state.growth.items[id] = {qty: next, unix: Math.floor(Date.now() / 1000)};
  }
  return next;
}
function guildItemQty(state, id) {
  return Number(state.adventure && state.adventure.items && state.adventure.items[id] || 0) || 0;
}

function guildDefaults(group, self) {
  if (typeof group.id !== 'number') group.id = GUILD_ID;
  if (typeof group.lv !== 'number') group.lv = 1;
  if (typeof group.exp !== 'number') group.exp = 0;
  if (typeof group.activity !== 'number') group.activity = 1000;
  if (typeof group.donatePoolLv !== 'number') group.donatePoolLv = 1;
  if (typeof group.version !== 'number') group.version = 1;
  if (typeof group.name !== 'string' || !group.name) group.name = 'XXL模拟公会';
  if (typeof group.bulletin !== 'string') group.bulletin = '欢迎来到模拟公会！每日签到、公会任务、许愿池都可领取材料。';
  if (!group.icon) group.icon = {iconId:1, frameId:1, iconMainColorId:2, iconSecondColorId:3, frameColorId:1, backgroundColorId:1};
  if (typeof group.signinNumber !== 'number') group.signinNumber = 0;
  if (typeof group.mascotId !== 'number' || group.mascotId <= 0) group.mascotId = GUILD_MASCOT_NPC_ID;
  if (typeof group.lastRenameUnix !== 'number') group.lastRenameUnix = 0;
  if (typeof group.self !== 'number') group.self = self;
  if (typeof group.createdAt !== 'number') group.createdAt = Math.floor(Date.now() / 1000);
  if (!group.pool) group.pool = {lv: group.donatePoolLv || 1, stars: [0, 0, 0, 0], todayDonatedCount: 0, dayKey: ''};
  if (!Array.isArray(group.pool.stars)) group.pool.stars = [0, 0, 0, 0];
  while (group.pool.stars.length < 4) group.pool.stars.push(0);
  if (typeof group.pool.todayDonatedCount !== 'number') group.pool.todayDonatedCount = 0;
  var dayKey = guildDayKey(Math.floor(Date.now() / 1000));
  if (group.pool.dayKey !== dayKey) { group.pool.dayKey = dayKey; group.pool.todayDonatedCount = 0; }
  if (!group.dungeon) group.dungeon = {};
  var dg = group.dungeon;
  if (dg.dayKey !== dayKey) { dg.dayKey = dayKey; dg.floors = {}; }
  if (typeof dg.eventId !== 'number') dg.eventId = group.createdAt;
  if (typeof dg.level !== 'number' || dg.level < 1) dg.level = 1;
  if (typeof dg.nowLevel !== 'number' || dg.nowLevel < 1) dg.nowLevel = dg.level;
  if (!Array.isArray(dg.mapIds) || !dg.mapIds.length) dg.mapIds = [10101, 10102, 10103];
  dg.state = 2;
  if (typeof dg.stateEndUnix !== 'number' || dg.stateEndUnix <= Math.floor(Date.now() / 1000)) {
    dg.stateEndUnix = guildNextDayUnix(Math.floor(Date.now() / 1000));
  }
  if (!Array.isArray(dg.starCounts)) dg.starCounts = [0, 0, 0, 0];
  while (dg.starCounts.length < 4) dg.starCounts.push(0);
  if (typeof dg.canDonateStar !== 'boolean') dg.canDonateStar = true;
  return group;
}

// Mock guild: the local player is the leader and 14 simulated members exist so
// the client's daily guild missions can reach their attendance tiers. Only the
// local player is emitted in Guild.Members because other members' profile data
// is not present in the offline save.
function guildEnsure(ctx) {
  var state = ctx.state;
  if (!state.guild) {
    var members = [GUILD_SELF_ID];
    for (var i = 1; i <= 14; i++) members.push(700000000 + i);
    state.guild = {id:GUILD_ID, self:GUILD_SELF_ID, members:members, mock:true,
      name:'XXL模拟公会', lv:1, exp:0, activity:1000, donatePoolLv:1, version:1,
      signinNumber:0, mascotId:GUILD_MASCOT_NPC_ID, lastRenameUnix:0,
      icon:{iconId:1, frameId:1, iconMainColorId:2, iconSecondColorId:3, frameColorId:1, backgroundColorId:1},
      createdAt:Math.floor(Date.now() / 1000)};
  }
  var group = state.guild;
  if (!Array.isArray(group.members) || group.members.length === 0) {
    group.members = [typeof group.self === 'number' ? group.self : GUILD_SELF_ID];
  }
  guildDefaults(group, GUILD_SELF_ID);
  // GuildWishPoolPanel.Open only keeps self entries that are star-full (or
  // have used all their daily donations). Older saves stored the wish with a
  // different star requirement; normalize it to the current requirement so
  // the panel can open and the wish can be claimed.
  if (group.wish && Number(group.wish.itemId) > 0) {
    var wishReq = guildRequiredStars(group.wish.itemId);
    var wishStars = Array.isArray(group.wish.stars) ? group.wish.stars : [];
    // The client's GuildWishItem.SetData loops over starCounts and writes
    // starCountTexts[i]; there are only three star texts (blue/purple/yellow),
    // so four entries throw IndexOutOfRange during Open and leave a black
    // screen. Keep exactly three star counts.
    var wishFull = wishStars.length === 3;
    for (var wi = 0; wishFull && wi < 3; wi++) {
      if (Number(wishStars[wi]) !== wishReq) wishFull = false;
    }
    if (!wishFull) group.wish.stars = [wishReq, wishReq, wishReq];
    var wishDay = guildDayKey(Math.floor(Date.now() / 1000));
    if (group.wish.dayKey !== wishDay) { group.wish.dayKey = wishDay; group.wish.todayDonatedCount = 0; }
  }
  // Guild.Members only emits the local player, so the sign-in progress is
  // always 1/1. Normalize older saves that stored the full mock roster size.
  group.signinNumber = 1;
  var energyDay = guildDayKey(Math.floor(Date.now() / 1000));
  if (group.energyDay !== energyDay) {
    group.energyDay = energyDay;
    var energyNow = guildItemQty(state, 29);
    if (energyNow < 150) guildGrant(state, 29, 150 - energyNow);
  }
  if (group.mock) {
    var day = guildDayKey(Math.floor(Date.now() / 1000));
    for (var j = 0; j < group.members.length; j++) enterGuild(state, day, group.members[j]);
  }
  return group;
}

function guildIconPb(icon) {
  return guildJoin(
    guildField(1, icon.iconId || 1), guildField(2, icon.frameId || 1),
    guildField(3, icon.iconMainColorId || 2), guildField(4, icon.iconSecondColorId || 3),
    guildField(5, icon.frameColorId || 1), guildField(6, icon.backgroundColorId || 1));
}

function guildMemberPb(id, title, activity, weekActivity) {
  return guildJoin(guildField(1, id), guildField(2, title),
    guildField(3, activity), guildField(4, weekActivity));
}

function guildNextDayUnix(now) {
  var shifted = new Date((now + 3 * 3600) * 1000);
  return Date.UTC(shifted.getUTCFullYear(), shifted.getUTCMonth(), shifted.getUTCDate() + 1) / 1000 - 3 * 3600;
}

function guildVarint64Pair(hi, lo) {
  hi = hi >>> 0;
  lo = lo >>> 0;
  var out = [];
  while (true) {
    var b = lo & 0x7f;
    var nlo = ((lo >>> 7) | ((hi & 0x7f) << 25)) >>> 0;
    var nhi = hi >>> 7;
    hi = nhi;
    lo = nlo;
    if ((hi | lo) !== 0) b |= 0x80;
    out.push(b);
    if ((hi | lo) === 0) break;
  }
  return out;
}

// Mission.Success.Archive uses MissionStateData.IsMissionReceivedReward's
// bit layout: group=(id-1)/48 in the high 16 bits, bit=(id-1)%48 in the low 48.
function guildArchivesPb(claimed) {
  var groups = {};
  for (var k in claimed) {
    if (!Object.prototype.hasOwnProperty.call(claimed, k) || !claimed[k]) continue;
    var id = parseInt(k, 10);
    if (!(id >= 1)) continue;
    var g = Math.floor((id - 1) / 48), bit = (id - 1) % 48;
    var pair = groups[g];
    if (!pair) { pair = [(g << 16) >>> 0, 0]; groups[g] = pair; }
    if (bit < 32) pair[1] = (pair[1] | (1 << bit)) >>> 0;
    else pair[0] = (pair[0] | (1 << (bit - 32))) >>> 0;
  }
  var keys = Object.keys(groups).map(function (x) { return parseInt(x, 10); }).sort(function (a, b) { return a - b; });
  if (!keys.length) return [];
  var body = [];
  for (var i = 0; i < keys.length; i++) {
    var p = groups[keys[i]];
    body = guildJoin(body, guildVarint64Pair(p[0], p[1]));
  }
  return guildBytes(1, body);
}

// Guild field 16 carries the guild mission list read by GuildData. Without it
// the native mission panel renders every tier as 0/N and disables claiming.
function guildMissionPb(state) {
  var now = Math.floor(Date.now() / 1000);
  var day = guildDayKey(now);
  var count = guildCount(state, day);
  var mission = (state.adventure && state.adventure.mission) || {};
  var claimed = mission.claimed || {};
  var ids = [12001, 12002, 12003, 12004, 12005];
  var out = [];
  for (var i = 0; i < ids.length; i++) {
    var id = ids[i];
    if (claimed[String(id)]) continue;
    out = guildJoin(out, guildBytes(1, guildJoin(guildField(1, id), guildField(2, count), guildField(3, guildNextDayUnix(now)))));
  }
  out = guildJoin(out, guildBytes(2, guildArchivesPb(claimed)));
  return out;
}

function guildPb(group, state) {
  var self = group.self;
  var wishInfo = guildWishInfo(group);
  var wishField = wishInfo ? guildBytes(18, wishInfo) : [];
  var dungeonField = guildBytes(22, guildDungeonInfoPb(group));
  var out = guildJoin(
    guildField(1, group.id),
    guildStr(3, group.name),
    guildStr(4, group.bulletin),
    guildBytes(5, guildIconPb(group.icon)),
    guildField(6, self),
    guildField(8, group.lv),
    guildField(9, group.exp),
    guildField(10, group.activity),
    guildField(11, 1),
    guildBytes(12, guildMemberPb(self, 1, group.activity, group.activity)),
    guildField(15, group.version),
    guildBytes(16, guildMissionPb(state || {})),
    guildField(17, group.signinNumber),
    guildField(19, group.mascotId),
    guildField(20, group.lastRenameUnix),
    guildField(21, group.donatePoolLv),
    wishField,
    dungeonField);
  return out;
}

function guildRequiredStars(itemId) {
  var id = Number(itemId) || 0;
  // The four blank shard items map rarity 1..4 to the client's star table.
  if (id >= 30001 && id <= 30004) return [5, 10, 20, 50][id - 30001];
  if (id >= 10000 && id < 20000) {
    var bucket = Math.floor(id / 100) % 10;
    if (bucket === 0) return 3;
    if (bucket === 2) return 5;
    if (bucket === 3) return 10;
    if (bucket === 4) return 20;
  }
  return 5;
}
function guildWishInfo(group) {
  var w = group.wish;
  if (!w || !(Number(w.itemId) > 0)) return [];
  var req = guildRequiredStars(w.itemId);
  var stars = Array.isArray(w.stars) && w.stars.length === 3 ? w.stars.slice() : [req, req, req];
  while (stars.length < 3) stars.push(req);
  return guildJoin(
    guildField(1, group.self), guildField(2, w.itemId),
    guildPacked(3, stars), guildField(4, w.todayDonatedCount || 0));
}
function guildPoolPb(group) {
  var pool = group.pool || {lv: group.donatePoolLv || 1, stars: [0, 0, 0, 0], todayDonatedCount: 0};
  var stars = Array.isArray(pool.stars) ? pool.stars.slice() : [0, 0, 0, 0];
  while (stars.length < 4) stars.push(0);
  return guildJoin(
    guildField(1, pool.lv || group.donatePoolLv || 1),
    guildPacked(2, stars), guildField(3, pool.todayDonatedCount || 0));
}
function guildDungeonInfoPb(group) {
  var d = group.dungeon || {};
  var mapIds = Array.isArray(d.mapIds) && d.mapIds.length ? d.mapIds : [10101];
  var stars = Array.isArray(d.starCounts) ? d.starCounts.slice() : [0, 0, 0, 0];
  while (stars.length < 4) stars.push(0);
  var member = guildJoin(guildField(1, group.self), guildField(2, d.todayDonateStar || 0));
  return guildJoin(
    guildField(1, d.eventId || group.createdAt || 1),
    guildField(2, d.level || 1),
    guildPacked(3, mapIds),
    guildField(4, 1),
    guildField(5, d.stateEndUnix || guildNextDayUnix(Math.floor(Date.now() / 1000))),
    guildPacked(6, stars),
    guildBytes(8, member),
    guildField(9, 1),
    guildField(10, d.nowLevel || d.level || 1));
}

var GUILD_SIGNIN_REWARDS = [[30012, 10], [21005, 5], [13, 100]];
// The client has no separate sign-in request: entering the guild with a
// non-empty signin_reward list opens GuildSignInPanel. Grant once per day.
function guildSignin(group, state) {
  var day = guildDayKey(Math.floor(Date.now() / 1000));
  if (group.signinDay === day) return [];
  group.signinDay = day;
  // Guild.Members only emits the local member, so sign-in progress is 1/1.
  group.signinNumber = 1;
  var given = [];
  for (var i = 0; i < GUILD_SIGNIN_REWARDS.length; i++) {
    var id = GUILD_SIGNIN_REWARDS[i][0], qty = GUILD_SIGNIN_REWARDS[i][1];
    guildGrant(state, id, qty);
    given.push([id, qty]);
  }
  return given;
}
function guildRepItemsPb(no, items, state) {
  var out = [];
  for (var i = 0; i < items.length; i++) {
    var id = items[i][0], qty = state ? guildItemQty(state, id) : items[i][1];
    out = guildJoin(out, guildBytes(no, guildItemPb(id, qty)));
  }
  return out;
}

var GUILD_DUNGEON_COLS = 5, GUILD_DUNGEON_ROWS = 5;
// Objects come from the game's DungeonObjData table (id -> Kind): 1 is the
// 2x2 boss, 2 a mob, 5 the entry, 6 the next-floor gate, 12 a reward chest.
var GUILD_DUNGEON_LAYOUT = {
  '0,0': [901, [0]],
  '2,0': [911, [0]],
  '4,0': [901, [0]],
  '2,2': [1, []],
  '0,4': [911, [0]],
  '2,4': [901, [0]],
  '4,4': [911, [0]]
};
// Rewards are keyed by cell. Both 901 and 911 are verified Kind 12 chest
// objects, so no unknown object ids reach the client grid analyzer. The
// daily reset in guildDefaults lets every chest be claimed again.
var GUILD_DUNGEON_CHESTS = {
  '0,0': [30012, 100], '2,0': [21005, 5], '4,0': [21002, 2],
  '0,4': [21016, 3], '2,4': [30011, 5], '4,4': [21001, 5]
};
function guildDungeonFloorState(group, floor) {
  var d = group.dungeon || {};
  if (!d.floors) d.floors = {};
  var key = String(floor || 1);
  if (!d.floors[key]) d.floors[key] = {version: 1, done: {}};
  return d.floors[key];
}
function guildDungeonCellPb(x, y, objectId, args, version) {
  var cell = guildJoin(guildField(1, x), guildField(2, y), guildField(3, objectId), guildField(5, version));
  for (var i = 0; i < args.length; i++) cell = guildJoin(cell, guildField(4, args[i]));
  return cell;
}
function guildDungeonFloorPb(group, floor) {
  floor = Number(floor) || 1;
  if (floor < 1 || floor > 9) floor = 1;
  var d = group.dungeon || {};
  var mapIds = Array.isArray(d.mapIds) && d.mapIds.length ? d.mapIds : [10101];
  var mapId = mapIds[(floor - 1) % mapIds.length];
  var fs = guildDungeonFloorState(group, floor);
  // The client iterates only the provided cells and writes them into a [row,col]
  // array; missing cells stay null and grid analysis throws. Emit every cell.
  var cells = [];
  for (var cy = 0; cy < GUILD_DUNGEON_ROWS; cy++) {
    for (var cx = 0; cx < GUILD_DUNGEON_COLS; cx++) {
      var spec = GUILD_DUNGEON_LAYOUT[cx + ',' + cy] || [0, []];
      var args = spec[1].slice();
      if (GUILD_DUNGEON_CHESTS[cx + ',' + cy]) args[0] = fs.done[cx + ',' + cy] ? 1 : 0;
      cells = guildJoin(cells, guildBytes(4, guildDungeonCellPb(cx, cy, spec[0], args, fs.version)));
    }
  }
  var grid = guildJoin(guildField(1, mapId), guildField(2, GUILD_DUNGEON_ROWS), guildField(3, GUILD_DUNGEON_COLS), cells);
  return guildJoin(
    guildBytes(1, grid), guildField(2, 0), guildField(3, floor));
}

function guildWishRoute(ctx, group, body) {
  var state = ctx.state, w = group.wish;
  var day = guildDayKey(Math.floor(Date.now() / 1000));
  switch (ctx.path) {
    case '/g/guild/wish': {
      if (ctx.method === 'DELETE') {
        group.wish = null;
        return guildField(1, 1);
      }
      var infos = guildWishInfo(group);
      // GuildWishPoolPanel.Open indexes datas[0] after AddRange(response.infos);
      // an empty list leaves a black screen. Always include the local member's
      // slot, even when no wish item has been chosen yet.
      if (!infos.length) infos = guildJoin(guildField(1, group.self));
      return guildJoin(guildField(1, 1),
        guildBytes(2, infos),
        guildBytes(3, guildPoolPb(group)));
    }
    case '/g/guild/wish/log':
      return guildJoin(guildField(1, 1), guildField(2, 0));
    case '/g/guild/wish/post': {
      var itemId = guildGetVar(body, 1, 0);
      if (!(itemId > 0)) return guildField(1, 2);
      var req = guildRequiredStars(itemId);
      // Simulated guild members immediately fill the wish so the local
      // player can try the full make -> receive loop offline.
      group.wish = {itemId: itemId, stars: [req, req, req], todayDonatedCount: 0, dayKey: day};
      return guildField(1, 1);
    }
    case '/g/guild/wish/receive': {
      if (!w || !(Number(w.itemId) > 0)) return guildField(1, 2);
      var id = Number(w.itemId);
      var qty = id >= 10000 && id < 20000 ? 5 : 1;
      guildGrant(state, id, qty);
      group.wish = null;
      return guildJoin(guildField(1, 1),
        guildBytes(2, guildItemPb(id, qty)),
        guildBytes(3, guildItemPb(id, guildItemQty(state, id))));
    }
    case '/g/guild/wish/donate': {
      var playerId = guildGetVar(body, 1, 0);
      var counts = guildGetPacked(body, 2, 4);
      if (playerId === group.self && group.wish) {
        var req = guildRequiredStars(group.wish.itemId);
        group.wish.stars = [req, req, req];
        group.wish.todayDonatedCount = (group.wish.todayDonatedCount || 0) + 1;
      }
      var wi = guildWishInfo(group);
      return guildJoin(guildField(1, 1), wi.length ? guildBytes(2, wi) : [],
        guildBytes(3, guildItemPb(0, 0)), guildBytes(4, guildItemPb(0, 0)));
    }
    case '/g/guild/pool/donate': {
      var donate = guildGetPacked(body, 1, 4);
      var pool = group.pool;
      if (!pool.stars) pool.stars = [0, 0, 0, 0];
      var starItems = [14, 15, 16];
      var finalItems = [];
      for (var i = 0; i < 3; i++) {
        var n = Math.max(0, Number(donate[i]) || 0);
        if (n > 0) {
          pool.stars[i] = (pool.stars[i] || 0) + n;
          guildGrant(state, starItems[i], -n);
          finalItems.push(guildBytes(3, guildItemPb(starItems[i], guildItemQty(state, starItems[i]))));
        }
      }
      pool.todayDonatedCount = (pool.todayDonatedCount || 0) + 1;
      var total = 0;
      for (var k = 0; k < pool.stars.length; k++) total += Number(pool.stars[k]) || 0;
      pool.lv = 1 + Math.floor(total / 20);
      group.donatePoolLv = pool.lv;
      return guildJoin(guildField(1, 1), guildBytes(4, guildPoolPb(group)),
        guildJoin.apply(null, finalItems.length ? finalItems : [guildBytes(3, [])]));
    }
    default:
      return null;
  }
}

function guildDungeonRoute(ctx, group, body) {
  var path = ctx.path;
  var m;
  if (ctx.method === 'GET' && (m = /^\/g\/guild\/dungeon\/floor(?:\/(\d*))?\/?$/.exec(path))) {
    return guildDungeonFloorPb(group, m[1] || 1);
  }
  if (ctx.method === 'GET' && /^\/g\/guild\/dungeon\/log\/\d+$/.test(path)) {
    return guildField(2, 0);
  }
  if ((m = /^\/g\/guild\/dungeon\/cell(?:\/\d*)?\/?$/.exec(path)) && path !== '/g/guild/dungeon/cell/reveal') {
    return guildRouteDungeonCell(ctx, group, m[1], body);
  }
  switch (path) {
    case '/g/guild/dungeon/cell/reveal':
      return guildRouteDungeonCell(ctx, group, null, body);
    case '/g/guild/dungeon/rewards':
      return guildField(2, 0);
    case '/g/guild/dungeon/boss/simulate':
      return guildField(3, 0);
    case '/g/guild/dungeon/battle/finish':
      return guildField(3, 0);
    case '/g/guild/dungeon/stats':
      return guildJoin(guildField(1, 0), guildField(2, 1));
    case '/g/guild/dungeon/buy/energy':
      return guildField(1, 0);
    case '/g/guild/dungeon/sync':
      return guildField(3, 0);
    case '/g/guild/dungeon/target':
    case '/g/guild/dungeon/target/cancel':
      return guildField(1, 0);
    case '/g/guild/dungeon/star':
      return guildJoin(guildPacked(1, [0, 0, 0, 0]), guildField(2, 0), guildField(3, 1));
    default:
      return null;
  }
}
function guildRouteDungeonCell(ctx, group, floorFromPath, body) {
  var path = ctx.path;
  if (path === '/g/guild/dungeon/cell/reveal') {
    var rx = guildGetVar(body, 1, 0), ry = guildGetVar(body, 2, 0), rf = guildGetVar(body, 3, 1);
    var rfs = guildDungeonFloorState(group, rf);
    // Reveal any object hidden behind an unknown tile of the fixed layout.
    var rspec = GUILD_DUNGEON_LAYOUT[rx + ',' + ry] || [0, []];
    var rargs = rspec[1].slice();
    if (GUILD_DUNGEON_CHESTS[rx + ',' + ry]) rargs[0] = rfs.done[rx + ',' + ry] ? 1 : 0;
    var rcell = guildDungeonCellPb(rx, ry, rspec[0], rargs, rfs.version);
    return guildJoin(guildBytes(1, rcell), guildField(3, 0), guildField(4, rfs.version));
  }
  var x = guildGetVar(body, 1, 0), y = guildGetVar(body, 2, 0);
  var floor = guildGetVar(body, 3, 1) || Number(floorFromPath) || 1;
  var fs = guildDungeonFloorState(group, floor);
  var spec = GUILD_DUNGEON_LAYOUT[x + ',' + y] || [0, []];
  var objectId = spec[0];
  var key = x + ',' + y;
  var chest = GUILD_DUNGEON_CHESTS[key];
  if (chest && !fs.done[key]) {
    fs.done[key] = 1;
    fs.version += 1;
    var itemId = chest[0], qty = chest[1];
    guildGrant(ctx.state, itemId, qty);
    var cell = guildDungeonCellPb(x, y, objectId, [1], fs.version);
    return guildJoin(
      guildBytes(1, cell),
      guildBytes(2, guildItemPb(itemId, guildItemQty(ctx.state, itemId))),
      guildField(3, fs.version), guildField(4, 0),
      guildBytes(6, guildItemPb(itemId, qty)));
  }
  var args = spec[1].slice();
  if (chest) args[0] = fs.done[key] ? 1 : 0;
  var updated = guildDungeonCellPb(x, y, objectId, args, fs.version);
  return guildJoin(guildBytes(1, updated), guildField(3, fs.version), guildField(4, 0));
}

function guildSimplePb(group) {
  return guildJoin(
    guildField(1, group.id), guildBytes(2, guildIconPb(group.icon)),
    guildStr(3, group.name), guildStr(4, group.bulletin),
    guildField(5, group.lv), guildField(6, 1), guildField(7, group.activity),
    guildStr(8, group.name), guildField(10, 0), guildField(11, group.donatePoolLv));
}

function guildRoute(ctx) {
  var path = ctx.path;
  if (ctx.method === 'GET' && /^\/g\/guild\/save\/[0-9]+$/.test(path) && (!ctx.body || ctx.body.length === 0)) {
    var group = guildEnsure(ctx);
    var rewards = guildSignin(group, ctx.state);
    var finalItems = rewards.slice();
    var hasEnergy = false;
    for (var ri = 0; ri < finalItems.length; ri++) if (finalItems[ri][0] === 29) hasEnergy = true;
    if (!hasEnergy) finalItems.push([29, 0]);
    return guildJoin(guildBytes(1, guildPb(group, ctx.state)),
      guildRepItemsPb(2, rewards, null),
      guildRepItemsPb(3, finalItems, ctx.state));
  }
  if (path === '/g/guild/wish' || path.indexOf('/g/guild/wish/') === 0 || path === '/g/guild/pool/donate') {
    // The client claims a fulfilled wish with GET /g/guild/wish/receive,
    // while make/donate use POST. Keep receive method-agnostic.
    if ((path === '/g/guild/wish/post' || path === '/g/guild/wish/donate' || path === '/g/guild/pool/donate') && ctx.method !== 'POST') return null;
    return guildWishRoute(ctx, guildEnsure(ctx), ctx.body || []);
  }
  if (path.indexOf('/g/guild/dungeon/') === 0) {
    return guildDungeonRoute(ctx, guildEnsure(ctx), ctx.body || []);
  }
  switch (path) {
    case '/g/guild/recommend':
    case '/g/guild/search': {
      var g = guildEnsure(ctx);
      return guildBytes(1, guildSimplePb(g));
    }
    case '/g/guild/member/list': {
      var gm = guildEnsure(ctx);
      return guildJoin(guildField(1, 0), guildBytes(2, guildMemberPb(gm.self, 1, gm.activity, gm.activity)));
    }
    case '/g/guild':
    case '/g/guild/info':
    case '/g/guild/applieds':
    case '/g/guild/simple_info':
      return [];
    default:
      return null;
  }
}
// The profile's ledger can be newer than the selected guild's attendance
// after a guild change and clock rollback. Never reopen a settled day.
function isClosedGuildDay(state, day) {
  var mission = state.adventure && state.adventure.mission;
  return !!(mission && mission.guildDay && mission.guildDay > day);
}

// The standalone host commits this data along with adventure.mission and items.
// Only members with a recorded visit count toward the attendance thresholds.
function guildDay(state, day) {
  if (isClosedGuildDay(state, day)) return null;
  var group = state.guild;
  if (!group || !Array.isArray(group.members) ||
      group.members.indexOf(group.self) === -1 || !/^\d{4}-\d\d-\d\d$/.test(day)) return null;
  if (!group.attendance || group.attendance.day < day) {
    group.attendance = {day: day, signed: []};
  }
  var entry = group.attendance;
  if (entry.day !== day || !Array.isArray(entry.signed)) return null;
  return entry;
}

function enterGuild(state, day, member) {
  var group = state.guild;
  if (!group) return false;
  if (member === undefined) member = group.self;
  if (!Array.isArray(group.members) || group.members.indexOf(member) === -1) return false;
  var entry = guildDay(state, day);
  if (!entry || entry.signed.indexOf(member) !== -1) return false;
  entry.signed.push(member);
  return true;
}

function guildCount(state, day) {
  var group = state.guild, entry = group && group.attendance;
  if (!entry || entry.day !== day || !Array.isArray(group.members) ||
      !Array.isArray(entry.signed) || group.members.indexOf(group.self) === -1) return 0;
  return entry.signed.filter(function (id, i, list) {
    return list.indexOf(id) === i && group.members.indexOf(id) !== -1;
  }).length;
}

function syncGuildMissions(state, mission, tasks, day) {
  if (mission.guildDay && mission.guildDay > day) return;
  if (!guildDay(state, day)) return;
  var count = guildCount(state, day);
  for (var i = 0; i < tasks.length; ++i) {
    var task = tasks[i];
    if (task[1] !== 8 || task[4] !== 301) continue;
    if (mission.guildDay && mission.guildDay < day) delete mission.claimed[task[0]];
    mission.progress[task[0]] = count;
  }
  mission.guildDay = day;
}

// The host's existing claim ledger handles repeats and awards items atomically.
function canClaimGuildMission(state, task, day) {
  if (task[1] !== 8) return true;
  if (isClosedGuildDay(state, day)) return false;
  return task[4] === 301 && task[6] > 0 && guildCount(state, day) >= task[6];
}

// Called from growth's store refresh branch (wired in prepare.py). Rotate each
// product to a different goods row of the same group so a paid refresh shows
// new wares while keeping productId/groupId and the original purchase logic.
function guildRotateStore(rst, groups) {
  if (!rst || !Array.isArray(rst.products) || !groups) return;
  var turn = Math.max(1, Number(rst.refreshTimes) || 1);
  var used = {};
  for (var i = 0; i < rst.products.length; i++) {
    var p = rst.products[i];
    var list = groups[String(p.groupId)];
    if (!Array.isArray(list) || !list.length) continue;
    var ids = [];
    for (var j = 0; j < list.length; j++) {
      var id = list[j] && list[j][0];
      if (id > 0 && ids.indexOf(id) === -1) ids.push(id);
    }
    if (ids.length < 2) continue;
    ids.sort(function (a, b) { return a - b; });
    var gu = used[String(p.groupId)] || (used[String(p.groupId)] = {});
    var step = (turn * 3 + Number(p.productId || 0) * 5 + Number(p.groupId || 0)) % ids.length;
    var pick = -1;
    for (var k = 0; k < ids.length; k++) {
      var c = ids[(step + k) % ids.length];
      if (c !== p.itemId && !gu[c]) { pick = c; break; }
    }
    if (pick < 0) {
      for (var k2 = 0; k2 < ids.length; k2++) {
        var c2 = ids[(step + k2) % ids.length];
        if (!gu[c2]) { pick = c2; break; }
      }
    }
    if (pick < 0) pick = ids[step];
    p.itemId = pick;
    gu[pick] = true;
  }
}

if (typeof module === 'object' && module.exports) {
  module.exports = {guildRoute: guildRoute, enterGuild: enterGuild,
    syncGuildMissions: syncGuildMissions, canClaimGuildMission: canClaimGuildMission,
    guildRotateStore: guildRotateStore, guildGrant: guildGrant};
}
