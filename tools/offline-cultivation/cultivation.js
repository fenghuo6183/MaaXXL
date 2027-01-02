  // Only a perfect finish can grant this. Older saves recorded the union of
  // multiple games, and also set bit 4 for max bond, so neither proves a win.
  function syncCardUnlock(ch) {
    if (!TABLES.cards[ch.id]) return false;
    var unlocked = !!ch.femdom && ch.femdom.perfectRound === true;
    ch.flag = (unlocked ? ch.flag | 16 : ch.flag & ~16) >>> 0;
    return unlocked;
  }

  function recordAnswers(ch, played) {
    var answers = TABLES.cards[ch.id] || [];
    var cards = ch.femdom.cards || (ch.femdom.cards = []);
    var correct = 0;
    for (var i = 0; i < answers.length; i++) {
      var id = answers[i];
      if (played.indexOf(id) < 0) continue;
      correct++;
      var card = null;
      for (var j = 0; j < cards.length; j++) {
        if (cards[j].id === id) { card = cards[j]; break; }
      }
      if (!card) {
        card = {id: id};
        cards.push(card);
      }
      card.opened = 1;
      card.played = 1;
    }
    // Count distinct answer IDs submitted in this one three-round game.
    if (played.length === 3 && correct === 3) ch.femdom.perfectRound = true;
    syncCardUnlock(ch);
    return correct;
  }

  function startCultivation(G, idx, skip) {
    var room = findBound(G.yiff.bound, idx);
    var id = room && room.charId;
    var answers = TABLES.cards[id];
    var remaining = G.yiff.remainTimes || 0;
    var exp = 0, cards = [];
    if (id && answers && remaining > 0) {
      var ch = G.chars && G.chars[id];
      var complete = ch && syncCardUnlock(ch);
      if (skip > 0 && complete) {
        var count = Math.min(skip, remaining);
        remaining -= count;
        exp = count * 20000; // original build's three-correct result per PLAY
        awardBoundExp(G, ch, exp);
      } else if (!skip && !complete) {
        remaining--;
        G.yiff.activeRound = {idx: idx, charId: id};
        cards = answers;
      }
      // A stale draw after completion is not consent to spend PLAY on a skip.
      G.yiff.remainTimes = remaining;
    }
    var result = cat(fVar(1, idx), fVar(2, remaining));
    for (var i = 0; i < cards.length; i++) result = cat(result, fVar(3, cards[i]));
    return cat(result, fVar(4, exp));
  }

  function takeRound(yiff, idx, charId) {
    var round = yiff.activeRound;
    if (!round || round.idx !== idx || round.charId !== charId) return false;
    delete yiff.activeRound;
    return true;
  }
