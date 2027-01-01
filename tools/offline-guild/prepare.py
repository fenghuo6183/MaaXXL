"""Extend only the source of the standalone offline backend for the 1.7.3 update."""
from hashlib import sha256
from pathlib import Path

SCRIPT_HASH = "510efdaf7dc483a69b0c70a585b887bf123c31df2229e2a8e30df9408b7c5a64"


def add_guild(source: bytes) -> bytes:
    if sha256(source).hexdigest() != SCRIPT_HASH:
        raise ValueError("需要离线更新版 1.7.3 的原始业务脚本")
    module = Path(__file__).with_name("guild.js").read_bytes()
    edits = (
        (b"if(typeof adventureRoute==='function') handlers.push(adventureRoute);",
         b"handlers.push(guildRoute);\r\n  "),
        (b"if (p === '/g/mission') return handleMissionGet(ctx, adv);",
         b"syncGuildMissions(ctx.state, adv.mission, DATA.missions, adv.mission.dayKey);\r\n    "),
        (b"adv.mission.claimed[String(mid)] = 1;",
         b"if (!canClaimGuildMission(ctx.state, m, adv.mission.dayKey)) continue;\r\n      "),
        (b"if (type === 2 || type === 6) return keys.nextDayUnix;",
         b"if (type === 8) return keys.nextDayUnix;\r\n    "),
        (b"rst.refreshTimes = (rst.refreshTimes || 0) + 1;",
         b"if (typeof guildRotateStore === 'function') guildRotateStore(rst, TABLES.goods);\r\n      "),
    )
    for anchor, before in edits:
        if source.count(anchor) != 1:
            raise ValueError("离线业务入口不唯一，原件未改动")
        source = source.replace(anchor, before + anchor)
    return source + b"\r\n" + module + b"\r\n"
