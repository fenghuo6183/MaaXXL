// Pure offline business logic for the standalone 1.7.3 backend.
// Returning null delegates to the existing backend. [] is an empty protobuf.
function guildRoute(ctx) {
  // The native lobby probes this URL on a fresh save. The suffix is opaque.
  if (ctx.method === 'GET' && /^\/g\/guild\/save\/[0-9]+$/.test(ctx.path) &&
      !ctx.state.guild && (!ctx.body || ctx.body.length === 0)) {
    // Test an explicit protobuf default instead of a zero-byte response.
    return [8, 0];
  }
  switch (ctx.path) {
    case '/g/guild':
    case '/g/guild/info':
    case '/g/guild/applieds':
    case '/g/guild/search':
    case '/g/guild/recommend':
    case '/g/guild/simple_info':
    case '/g/guild/member/list':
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
