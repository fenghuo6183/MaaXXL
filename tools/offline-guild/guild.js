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
    guildField(21, group.donatePoolLv));
  return out;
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
    return guildBytes(1, guildPb(group, ctx.state));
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

if (typeof module === 'object' && module.exports) {
  module.exports = {guildRoute: guildRoute, enterGuild: enterGuild,
    syncGuildMissions: syncGuildMissions, canClaimGuildMission: canClaimGuildMission};
}
