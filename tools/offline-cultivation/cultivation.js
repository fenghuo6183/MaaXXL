  // The client reads bit 4 of the character flags to display the skip button.
  function syncCardUnlock(ch) {
    var answers = TABLES.cards[ch.id], cards = ch.femdom && ch.femdom.cards;
    if (!answers || answers.length !== 3 || !cards) return false;
    var opened = {};
    for (var i = 0; i < cards.length; i++) {
      var card = cards[i];
      if (card && card.opened) opened[card.id] = true;
    }
    for (var j = 0; j < answers.length; j++) {
      if (!opened[answers[j]]) return false;
    }
    ch.flag = (ch.flag | 16) >>> 0;
    return true;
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
      var ch = charState(G, id);
      var complete = syncCardUnlock(ch);
      if (skip > 0 && (ch.flag & 16)) {
        var count = Math.min(skip, remaining);
        remaining -= count;
        exp = count * 20000; // original build's three-correct result per PLAY
        awardBoundExp(G, ch, exp);
      } else if (!skip && !complete) {
        remaining--;
        cards = answers;
      }
      // A stale draw after completion is not consent to spend PLAY on a skip.
      G.yiff.remainTimes = remaining;
    }
    var result = cat(fVar(1, idx), fVar(2, remaining));
    for (var i = 0; i < cards.length; i++) result = cat(result, fVar(3, cards[i]));
    return cat(result, fVar(4, exp));
  }
