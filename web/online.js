'use strict';
(() => {
  const endpoint = '/api/online';
  const roomPattern = /^[a-f0-9]{32}$/;
  const tokenPattern = /^[a-f0-9]{64}$/;
  const sides = ['White', 'Black'];
  const phases = ['lobby', 'playing', 'paused', 'reconnecting', 'finished'];
  const retryDelays = [500, 1000, 2000, 4000, 5000, 5000, 5000, 5000];
  const authTimeout = 7000;
  const pingInterval = 5000;
  const pongTimeout = 5000;
  const maxPending = 64;
  const el = id => document.getElementById(id);
  const ui = Object.fromEntries([
    'panel', 'title', 'detail', 'status', 'seats', 'white', 'black', 'white-state', 'black-state',
    'link', 'invite', 'copy', 'feedback', 'offline', 'create', 'create-label', 'create-note',
    'board-status', 'reload', 'eyebrow-label', 'join', 'ready', 'pause', 'resume',
    'rematch', 'retry', 'resign', 'leave', 'confirm', 'close',
  ].map(id => [id, el(`online-${id}`)]));
  const trigger = el('online');
  const canvas = el('canvas');
  const stage = el('stage');

  // Credentials are kept in this closure and room-scoped storage, never in the
  // public bridge or in links. Per-socket state (including seq) is disposable.
  let session = null;
  let connection = null;
  let connectionId = 0;
  let retryTimer;
  let countdownTimer;
  let creating = null;
  let suspended = false;
  let surface = null;
  let screen = null;
  let feedback = '';
  let blocked = false;
  let offlineChosen = false;
  const boardAvailable = () => offlineChosen || !!session?.started;
  const inbox = [];
  let boardFocusFrom = null;

  function enqueue(value, stateKey, coalescible = false) {
    const entry = { type: value.type, blocked: value.blocked, json: JSON.stringify(value), stateKey, coalescible };
    const tail = inbox.at(-1);
    if (coalescible && tail?.coalescible && tail.stateKey === stateKey) {
      inbox[inbox.length - 1] = entry;
      return;
    }
    inbox.push(entry);
    if (inbox.length <= maxPending) return;

    // If rendering stalls even while interactive, shed superseded snapshots first,
    // then superseded notices. An endless stream of distinct transitions can't
    // all fit: keep the latest board/reset, notice, gate and input interruption.
    let drop = inbox.findIndex((item, i) => item.stateKey && item.stateKey === inbox[i + 1]?.stateKey);
    if (drop < 0) drop = inbox.findIndex((item, i) => item.type === 'error' && inbox[i + 1]?.type === 'error');
    if (drop < 0) {
      const keep = ['state', 'offline', 'error', 'block'].map(type => inbox.findLastIndex(item => item.type === type));
      keep.push(inbox.findLastIndex(item => item.type === 'block' && item.blocked));
      drop = inbox.findIndex((_, i) => !keep.includes(i));
    }
    inbox.splice(drop, 1);
  }
  function take() {
    const entry = inbox.shift();
    if (entry) return entry.json;
    if (boardAvailable()) Module.presentBoard();
    return '';
  }

  function enqueueState(s, link) {
    // Each view is a full snapshot. Only replace adjacent snapshots from the
    // same socket with unchanged controls; clock/countdown updates can skip.
    const key = JSON.stringify([
      link.id, s.side, s.round, s.phase, s.ack, blocked, s.pauseBy, s.forfeit, s.remainingMs !== null,
      ...sides.flatMap(side => [s.connected[side], s.ready[side], s.rematch[side]]),
    ]);
    enqueue({ ...s, blocked }, key, blocked || stage.dataset.state !== 'ready');
  }

  const foreground = () => !suspended && !document.hidden;
  const online = () => navigator.onLine !== false;
  const authenticated = () => connection?.authed && connection.ws.readyState === WebSocket.OPEN;
  const opponent = side => side === 'White' ? 'Black' : 'White';
  const activeRound = s => !!s && s.phase !== 'lobby' && s.phase !== 'finished';
  const seatKey = 'chess3.online.seat.v1';
  const inviteRoom = () => {
    const value = location.hash.slice(6);
    return location.hash.startsWith('#join=') && roomPattern.test(value) ? value : null;
  };
  const inviteUrl = room => new URL(`/#join=${room}`, location.href).href;
  function setRoomHash(room) {
    const url = new URL(location.href);
    url.hash = room ? `join=${room}` : '';
    if (url.href !== location.href) history.replaceState(history.state, '', url.href);
  }
  function newToken() {
    return Array.from(crypto.getRandomValues(new Uint8Array(32)), byte => byte.toString(16).padStart(2, '0')).join('');
  }
  function forgetSeat() {
    try { sessionStorage.removeItem(seatKey); }
    catch { /* Leaving still works without access to storage. */ }
  }
  function seatOnReload(room) {
    if (!room || performance.getEntriesByType?.('navigation')[0]?.type !== 'reload') return null;
    try {
      const saved = JSON.parse(sessionStorage.getItem(seatKey));
      if (saved?.room === room && typeof saved.token === 'string' && tokenPattern.test(saved.token)) return saved.token;
    } catch { /* The Join action explains storage failures. */ }
    return null;
  }

  function nextScreen() {
    const s = session?.state;
    if (!session) return surface;
    if (surface === 'leave') return 'leave';
    if (session.failure) return surface || (session.started && s?.phase !== 'finished') ? 'ended' : null;
    if (!authenticated()) {
      return surface || (session.started && s?.phase !== 'finished') ? 'connecting' : null;
    }
    if (surface === 'resign' && activeRound(s)) return 'resign';
    if (s.phase === 'reconnecting' || s.phase === 'paused') return s.phase;
    if (!surface) return null;
    return s.phase === 'lobby' ? 'lobby' : 'match';
  }

  function setText(element, text) {
    if (element.textContent !== text) element.textContent = text;
  }
  function showButton(id, label, disabled = false) {
    const button = ui[id];
    button.hidden = !label;
    if (label) setText(id === 'create' ? ui['create-label'] : button, label);
    button.disabled = disabled;
  }
  function pauseAction(s) {
    if (s.phase === 'paused' || (s.phase === 'playing' && s.pauseBy === s.side)) return 'resume';
    if (s.phase === 'playing') return 'pause';
    return null;
  }
  function pauseStatus(s) {
    if (!s.pauseBy) return '';
    return s.pauseBy === s.side ? 'Pause requested' : `${s.pauseBy} requests a pause`;
  }
  function rematchStatus(s) {
    if (s.rematch[s.side]) return 'Rematch offered';
    return s.rematch[opponent(s.side)] ? `${opponent(s.side)} offers a rematch` : '';
  }
  function stripText(s) {
    if (session.failure) return 'Room unavailable';
    if (!authenticated()) return !online() ? 'Network offline' : s ? `${s.side} · Reconnecting` : 'Connecting…';
    const peerHere = s.connected[opponent(s.side)];
    if (s.phase === 'lobby') return `${s.side} · ${peerHere ? 'Lobby' : 'Waiting for friend'}`;
    if (s.phase === 'paused') return `${s.side} · Paused`;
    if (s.phase === 'reconnecting') return `${s.side} · Friend reconnecting`;
    if (s.phase === 'finished') {
      return `${s.side} · ${rematchStatus(s) || (s.forfeit ? `${s.forfeit} disconnected` : 'Round ended')}`;
    }
    return `${s.side} · ${pauseStatus(s) || (peerHere ? 'Connected' : 'Friend offline')}`;
  }

  function render() {
    clearTimeout(countdownTimer);
    const previous = screen;
    const active = document.activeElement;
    const focusOwned = active === document.body || active === canvas || ui.panel.contains(active);
    const s = session?.state;
    screen = nextScreen();
    document.body.toggleAttribute('data-online-room', !!session);
    ui.status.hidden = !session;
    if (session) setText(ui.status, stripText(s));
    setText(trigger, session ? 'Match' : 'Online');
    trigger.setAttribute('aria-expanded', String(!!screen));

    if (!screen) {
      if (ui.panel.open) {
        ui.panel.close();
        if (focusOwned) offerBoardFocus();
      }
      return;
    }

    const choosing = screen === 'choose';
    ui.panel.dataset.screen = screen;
    ui.offline.hidden = !choosing;
    ui['create-note'].hidden = !choosing;
    setText(ui['eyebrow-label'], choosing ? 'Real-time hex chess' : 'Kingslayer / Online');
    if (choosing) ui.create.setAttribute('aria-describedby', 'online-create-note');
    else ui.create.removeAttribute('aria-describedby');
    syncBoardStatus();
    let title, detail;
    const buttons = {};
    const showSeats = ['lobby', 'match', 'paused', 'reconnecting'].includes(screen);
    const showLink = screen === 'lobby' && s.side === 'White';
    switch (screen) {
      case 'choose':
        title = 'KINGSLAYER';
        detail = 'Two kings. No turns. One survivor.';
        buttons.create = [creating ? 'Creating room…' : 'Play online', !!creating];
        break;
      case 'start':
        title = 'Play a friend';
        detail = 'Create a private room and share the invite. The countdown begins when both players are ready.';
        buttons.create = [creating ? 'Creating room…' : 'Create room', !!creating];
        buttons.close = ['Back to board'];
        break;
      case 'invite':
        title = 'A friend invited you';
        detail = 'Take the Black seat. The match begins after both players are ready.';
        buttons.join = ['Join as Black'];
        buttons.close = ['Back'];
        break;
      case 'invalid':
        title = 'That invite is incomplete';
        detail = 'Ask your friend for the full invite link, or start a new room.';
        buttons.close = ['Back'];
        break;
      case 'lobby':
        title = 'The lobby';
        detail = s.connected[opponent(s.side)] ? 'When both seats are ready, the three-second countdown begins.' :
          s.side === 'White' ? 'Share this link to invite your friend to the Black seat.' : 'Waiting for White to return.';
        buttons.ready = [s.ready[s.side] ? 'Ready ✓' : 'Ready', s.ready[s.side]];
        buttons.leave = ['Leave room'];
        if (offlineChosen) buttons.close = ['Close'];
        break;
      case 'match':
        title = s.phase === 'finished' ? 'After the round' : 'Match controls';
        if (s.phase === 'finished') {
          detail = s.rematch[s.side] ? 'Waiting for your friend to accept the rematch.' :
            s.rematch[opponent(s.side)] ? 'Your friend is ready for another round.' : 'Play again from the same seats, or leave to choose another mode.';
          buttons.rematch = [s.rematch[s.side] ? 'Rematch offered ✓' : s.rematch[opponent(s.side)] ? 'Accept rematch' : 'Offer rematch', s.rematch[s.side]];
        } else {
          const pause = pauseAction(s);
          detail = pauseStatus(s);
          detail = detail ? `${detail}. Play continues until both players agree.` : 'Opening this panel does not stop the clock. Pause only by agreement.';
          if (pause === 'resume') buttons.resume = ['Withdraw pause request'];
          if (pause === 'pause') buttons.pause = [s.pauseBy ? 'Accept pause' : 'Request pause'];
          buttons.resign = ['Resign'];
        }
        buttons.leave = ['Leave room'];
        buttons.close = ['Back to board'];
        break;
      case 'paused':
        title = 'Match paused';
        detail = 'The shared clock is stopped. Either player can resume the match.';
        buttons.resume = ['Resume match'];
        buttons.resign = ['Resign'];
        buttons.leave = ['Leave room'];
        break;
      case 'connecting':
        title = session.started ? 'Reconnecting you' : 'Connecting to the room';
        detail = online() ? 'Your seat is saved. We’ll rejoin the room automatically.' : 'Your seat is saved. Reconnection will start when you’re back online.';
        buttons.leave = ['Leave room'];
        if (boardAvailable() && (!session.started || s?.phase === 'finished')) buttons.close = ['Close'];
        break;
      case 'reconnecting': {
        title = 'Waiting for your friend';
        const elapsed = performance.now() - session.receivedAt;
        const left = s.remainingMs === null ? null : Math.max(0, Math.ceil((s.remainingMs - elapsed) / 1000));
        detail = left === null ? 'The match is on hold while they reconnect.' : left === 0 ? 'The reconnect window has ended. Waiting for the result…' :
          `The match is on hold. Your friend has ${left} ${left === 1 ? 'second' : 'seconds'} to reconnect.`;
        if (left && foreground()) {
          const toNextSecond = s.remainingMs - elapsed - (left - 1) * 1000;
          countdownTimer = setTimeout(render, Math.max(50, toNextSecond + 1));
        }
        buttons.resign = ['Resign'];
        buttons.leave = ['Leave room'];
        break;
      }
      case 'ended':
        title = 'Room unavailable';
        detail = session.failure.message;
        if (session.failure.retryable) buttons.retry = ['Retry connection'];
        buttons.leave = ['Back to mode selection'];
        if (boardAvailable() && (!session.started || s?.phase === 'finished')) buttons.close = ['Close'];
        break;
      case 'resign':
        title = `Resign as ${s.side}?`;
        detail = `${opponent(s.side)} wins immediately. You’ll stay in the room and can offer a rematch.`;
        buttons.confirm = ['Confirm resignation'];
        buttons.close = ['Cancel'];
        break;
      case 'leave': {
        title = 'Leave the room?';
        detail = activeRound(s) ? (authenticated() ? 'Leaving an active match counts as resignation. You’ll return to mode selection.' :
          'You’re disconnected. Leaving now will give up your saved seat; the reconnect window will still apply.') :
          s?.phase === 'lobby' && s.side === 'White' ? 'This closes the lobby for both players.' :
          'You’ll give up your saved seat and return to mode selection.';
        buttons.confirm = ['Confirm leave'];
        buttons.close = ['Cancel'];
        break;
      }
    }
    setText(ui.title, title);
    setText(ui.detail, detail);
    ui.seats.hidden = !showSeats;
    if (showSeats) {
      for (const side of sides) {
        const id = side.toLowerCase();
        setText(ui[id], s.side === side ? `${side} · You` : side);
        setText(ui[`${id}-state`], !s.connected[side] ? 'Not connected' : s.phase === 'lobby' && s.ready[side] ? 'Ready' : 'Connected');
      }
    }
    ui.link.hidden = !showLink;
    const link = showLink ? inviteUrl(session.room) : '';
    if (ui.invite.value !== link) ui.invite.value = link;
    ui.feedback.hidden = !feedback;
    setText(ui.feedback, feedback);
    for (const id of ['create', 'join', 'ready', 'pause', 'resume', 'rematch', 'retry', 'resign', 'leave', 'confirm', 'close']) {
      showButton(id, ...(buttons[id] || []));
    }
    const opening = !ui.panel.open;
    if (opening) {
      boardFocusFrom = null;
      ui.panel.showModal();
    }
    if (opening || (focusOwned && (screen !== previous || active?.hidden || active?.disabled))) {
      ui.title.focus({ preventScroll: true });
    }
  }

  function syncBoardStatus() {
    const state = stage.dataset.state;
    ui['board-status'].hidden = state === 'ready';
    ui.reload.hidden = state !== 'error';
    setText(ui['board-status'], state === 'error' ? el('interlude-detail').textContent : 'Preparing the board…');
  }

  function offerBoardFocus() {
    // Closing a native dialog may restore focus to its opener first. If we
    // must wait for the tab or board to be ready, respect any later focus move.
    boardFocusFrom = document.activeElement;
    maybeFocusBoard();
  }
  function maybeFocusBoard() {
    if (!boardFocusFrom) return;
    if (ui.panel.open || (document.activeElement !== boardFocusFrom && document.activeElement !== document.body)) {
      boardFocusFrom = null;
    } else if (boardAvailable() && foreground() && document.hasFocus() && stage.dataset.state === 'ready') {
      boardFocusFrom = null;
      canvas.focus({ preventScroll: true });
    }
  }
  function publishBlock() {
    const next = !boardAvailable() || !!screen || !!(session?.started && (!authenticated() || connection.verifying || !foreground()));
    if (next !== blocked) {
      blocked = next;
      enqueue({ type: 'block', blocked });
    }
  }
  function update() {
    Module.setBoardAvailable(boardAvailable());
    render();
    publishBlock();
  }
  function present(mode, message = '') {
    surface = mode;
    feedback = message;
    update();
  }

  function cancelCreation() {
    if (!creating) return;
    creating.abort();
    creating = null;
  }
  function closePanel() {
    if (screen === 'leave' || screen === 'resign') return present('room');
    if (screen === 'invite' || screen === 'invalid') return resetRoom(true);
    if (ui.close.hidden || !boardAvailable()) return;
    cancelCreation();
    present(null);
  }
  function chooseOffline() {
    if (screen !== 'choose') return;
    cancelCreation();
    offlineChosen = true;
    enqueue({ type: 'offline' }); // Start a fresh board with the full countdown.
    present(null);
  }

  async function createRoom() {
    if (session || creating || !['choose', 'start'].includes(screen)) return;
    const pending = new AbortController();
    creating = pending;
    feedback = '';
    update();
    const deadline = setTimeout(() => pending.abort(), 12_000);
    try {
      const token = newToken();
      const response = await fetch(endpoint, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ token }),
        mode: 'same-origin', redirect: 'error', cache: 'no-store', signal: pending.signal,
      });
      if (response.status !== 201) throw new Error();
      const { room } = await response.json();
      if (typeof room !== 'string' || !roomPattern.test(room)) throw new Error();
      if (creating !== pending) return;
      creating = null;
      claim(room, token);
    } catch {
      if (creating !== pending) return;
      creating = null;
      present(offlineChosen ? 'start' : 'choose', 'Couldn’t create a room. Online play may be unavailable here.');
    } finally {
      clearTimeout(deadline);
    }
  }

  function claim(room, token) {
    try {
      sessionStorage.setItem(seatKey, JSON.stringify({ room, token }));
    } catch {
      feedback = 'Allow session storage so this tab can restore your seat.';
      update();
      return;
    }
    setRoomHash(room);
    startSession(room, token);
  }
  function startSession(room, token) {
    session = { room, token, state: null, receivedAt: 0, started: false, attempts: 0, failure: null };
    present('room');
    connect();
  }
  function joinRoom() {
    const room = inviteRoom();
    if (!room || session || screen !== 'invite') return;
    try {
      claim(room, newToken());
    } catch {
      present('invite', 'Couldn’t generate a private seat token. Reload the page and try again.');
    }
  }

  function retire(link = connection) {
    if (!link || link !== connection) return;
    connection = null;
    clearTimeout(link.deadline);
    clearTimeout(link.heartbeat);
    clearTimeout(link.pongDeadline);
    link.ws.close();
  }
  function lost(link) {
    if (link !== connection) return;
    retire(link);
    if (surface === 'resign' || (surface === 'room' && activeRound(session?.state))) surface = null;
    update();
    scheduleRetry();
  }
  function scheduleRetry() {
    clearTimeout(retryTimer);
    if (!session || session.failure || !foreground() || !online()) return;
    const delay = retryDelays[session.attempts++];
    if (delay === undefined) {
      session.failure = { message: 'We couldn’t reach the room. It may have closed, or the network may be unavailable.', retryable: true };
      update();
      return;
    }
    retryTimer = setTimeout(connect, delay);
  }

  function connect() {
    clearTimeout(retryTimer);
    if (!session || session.failure || connection || !foreground() || !online()) return;
    const url = new URL(endpoint, location.href);
    url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
    url.searchParams.set('room', session.room);
    let ws;
    try { ws = new WebSocket(url.href); }
    catch { scheduleRetry(); return; }
    const link = { id: ++connectionId, ws, authed: false, seq: 0, nonce: 0, waitingFor: null, verifying: false };
    connection = link;
    link.deadline = setTimeout(() => lost(link), authTimeout);
    ws.addEventListener('open', () => {
      if (connection === link) writeFrame(link, { type: 'hello', v: 1, token: session.token });
    });
    ws.addEventListener('message', event => receive(link, event.data));
    ws.addEventListener('close', event => {
      if (link !== connection) return;
      // A newer tab with this seat should not fight us in a reconnect loop.
      if (event.code === 4001 || event.code === 4004) {
        roomFailed(event.code === 4001 ? 'This seat was opened in another tab.' : 'The room has closed.');
      } else lost(link);
    });
    ws.addEventListener('error', () => lost(link));
  }

  function writeFrame(link, message) {
    if (!link || link !== connection || link.ws.readyState !== WebSocket.OPEN) return false;
    let json;
    try { json = JSON.stringify(message); } catch { return false; }
    try { link.ws.send(json); return true; }
    catch { lost(link); return false; }
  }
  function stopHeartbeat(link) {
    clearTimeout(link.heartbeat);
    clearTimeout(link.pongDeadline);
    link.waitingFor = null;
  }
  function armHeartbeat(link) {
    if (foreground()) link.heartbeat = setTimeout(() => ping(link), pingInterval);
  }
  function ping(link) {
    if (link !== connection || !link.authed || !foreground()) return;
    if (link.ws.readyState !== WebSocket.OPEN) return lost(link);
    stopHeartbeat(link);
    link.waitingFor = ++link.nonce;
    if (writeFrame(link, { type: 'ping', nonce: link.waitingFor })) {
      link.pongDeadline = setTimeout(() => lost(link), pongTimeout);
    }
  }

  // The game view stays opaque to JS. Forward only v1 envelope fields so the
  // bridge never exposes socket/auth internals.
  function readState(frame) {
    const { type, v, room, side, round, phase, connected, ready, pauseBy, rematch, remainingMs, forfeit, ack, view } = frame;
    const flags = value => sides.every(seat => typeof value?.[seat] === 'boolean');
    if (v !== 1 || room !== session.room || !sides.includes(side) || !phases.includes(phase) ||
        !Number.isSafeInteger(round) || round < 1 || !Number.isSafeInteger(ack) || ack < 0 ||
        !flags(connected) || !flags(ready) || !flags(rematch) ||
        (pauseBy !== null && !sides.includes(pauseBy)) || (forfeit !== null && !sides.includes(forfeit)) ||
        (remainingMs !== null && (!Number.isFinite(remainingMs) || remainingMs < 0)) ||
        (phase === 'lobby' ? view !== null : !view || typeof view !== 'object')) return null;
    return { type, v, room, side, round, phase, connected, ready, pauseBy, rematch, remainingMs, forfeit, ack, view };
  }
  function roomFailed(message) {
    session.failure = { message, retryable: false };
    feedback = '';
    if (surface === 'resign' || surface === 'leave') surface = 'room';
    retire();
    update();
  }
  function receive(link, raw) {
    if (link !== connection || typeof raw !== 'string') return;
    let frame;
    try { frame = JSON.parse(raw); } catch { return; }
    if (frame?.type === 'pong' && link.authed && link.waitingFor !== null && frame.nonce === link.waitingFor) {
      stopHeartbeat(link);
      if (link.verifying) {
        link.verifying = false;
        update();
      }
      armHeartbeat(link);
    } else if (frame?.type === 'error') {
      const message = (typeof frame.message === 'string' && frame.message.trim() ? frame.message : 'The room rejected that action.')
        .replaceAll(session.token, '[redacted]');
      if (frame.fatal === true) {
        roomFailed(message);
      } else if (link.authed) {
        if (screen) {
          feedback = message;
          render();
        }
        if (session.started) enqueue({ type: 'error', message });
      }
    } else if (frame?.type === 'state') {
      const s = readState(frame);
      if (!s) return;
      if (!link.authed) {
        clearTimeout(link.deadline);
        link.authed = true;
        armHeartbeat(link);
      }
      const previous = session.state;
      session.attempts = 0;
      session.state = s;
      session.receivedAt = performance.now();
      if (s.phase !== 'lobby') {
        const roundStarted = !session.started || s.round !== previous?.round;
        const finished = s.phase === 'finished' && previous?.phase !== 'finished';
        const resumed = s.phase === 'playing' && ['paused', 'reconnecting'].includes(previous?.phase);
        if (roundStarted || finished || (resumed && surface === 'room')) {
          surface = null;
          feedback = '';
          if (roundStarted && !ui.panel.open && document.activeElement === document.body) offerBoardFocus();
        }
        session.started = true;
      }
      update();
      if (s.phase !== 'lobby') enqueueState(s, link);
    }
  }

  function resetRoom(explicitLeave, destination = 'choose') {
    clearTimeout(retryTimer);
    if (explicitLeave) {
      if (authenticated()) writeFrame(connection, { type: 'leave' });
      setRoomHash(null);
    }
    forgetSeat();
    retire();
    if (session?.started || offlineChosen) {
      enqueue({ type: 'offline' });
      // Offline resets the game's gate along with the board, even if JS was already blocked.
      enqueue({ type: 'block', blocked: true });
      blocked = true;
    }
    session = null;
    offlineChosen = false;
    present(destination);
  }

  function canSend() { return authenticated() && foreground(); }
  function send(command, confirmedResign = false) {
    if (!canSend() || !command || typeof command !== 'object' || Array.isArray(command)) return 0;
    const s = session.state;
    if (confirmedResign ? !activeRound(s) : s.phase !== 'playing' || blocked) return 0;
    const link = connection;
    const seq = link.seq + 1;
    if (!Number.isSafeInteger(seq) || !writeFrame(link, { type: 'command', round: s.round, seq, command })) return 0;
    link.seq = seq;
    return seq;
  }
  const resign = () => send({ op: 'resign' }, true);
  function roomAction(type) {
    if (!canSend()) return false;
    const sent = writeFrame(connection, { type });
    if (sent && feedback) { feedback = ''; render(); }
    return sent;
  }
  function openPanel() {
    if (session) present('room');
    else if (offlineChosen && !screen) present('start');
  }
  function askLeave() {
    if (!session) return;
    if (session.failure) resetRoom(true);
    else present('leave');
  }
  function control(action) {
    const s = session?.state;
    switch (action) {
      case 'menu': openPanel(); break;
      case 'pause': {
        const type = s && pauseAction(s);
        if (type) roomAction(type);
        break;
      }
      case 'rematch':
        if (s?.phase === 'finished' && !s.rematch[s.side]) roomAction('rematch');
        break;
      case 'resign': resign(); break;
      case 'leave': askLeave(); break;
    }
  }

  trigger.addEventListener('click', openPanel);
  ui.offline.addEventListener('click', chooseOffline);
  ui.create.addEventListener('click', createRoom);
  ui.reload.addEventListener('click', () => location.reload());
  ui.join.addEventListener('click', joinRoom);
  ui.ready.addEventListener('click', () => {
    const s = session?.state;
    if (s?.phase === 'lobby' && !s.ready[s.side]) roomAction('ready');
  });
  for (const action of ['pause', 'resume']) {
    ui[action].addEventListener('click', () => {
      if (session?.state && pauseAction(session.state) === action) roomAction(action);
    });
  }
  ui.rematch.addEventListener('click', () => control('rematch'));
  ui.resign.addEventListener('click', () => present('resign'));
  ui.leave.addEventListener('click', askLeave);
  ui.close.addEventListener('click', closePanel);
  ui.confirm.addEventListener('click', () => {
    if (screen === 'leave') resetRoom(true);
    else if (screen === 'resign') {
      if (resign()) present(null);
      else { feedback = 'The connection isn’t ready. Try again when you’re back online.'; update(); }
    }
  });
  ui.retry.addEventListener('click', () => {
    if (!session?.failure?.retryable) return;
    session.failure = null;
    session.attempts = 0;
    present('room');
    connect();
  });
  ui.panel.addEventListener('cancel', event => { event.preventDefault(); closePanel(); });
  ui.copy.addEventListener('click', async () => {
    const current = session;
    const value = ui.invite.value;
    try {
      await navigator.clipboard.writeText(value);
      if (session === current && screen === 'lobby') feedback = 'Invite copied.';
    } catch {
      if (session === current && screen === 'lobby') {
        ui.invite.select();
        feedback = 'Link selected. Copy it to send to your friend.';
      }
    }
    render();
  });

  function syncForeground() {
    if (!session) return;
    if (!foreground()) {
      clearTimeout(retryTimer);
      if (connection?.authed) {
        stopHeartbeat(connection);
        connection.verifying = true;
      }
      update();
    } else if (connection?.authed) {
      connection.verifying = true;
      update();
      ping(connection);
    } else connect();
  }
  document.addEventListener('visibilitychange', () => { syncForeground(); maybeFocusBoard(); });
  document.addEventListener('focusin', maybeFocusBoard);
  window.addEventListener('focus', maybeFocusBoard);
  new MutationObserver(() => { syncBoardStatus(); maybeFocusBoard(); }).observe(stage, { attributeFilter: ['data-state'] });
  window.addEventListener('pagehide', () => {
    suspended = true;
    clearTimeout(retryTimer);
    retire(); // Refresh/navigation is a disconnect, not an explicit leave.
    update();
  });
  window.addEventListener('pageshow', () => {
    if (!suspended) return;
    suspended = false;
    syncForeground();
  });
  window.addEventListener('offline', () => {
    clearTimeout(retryTimer);
    if (connection) lost(connection);
    else if (session) update();
  });
  window.addEventListener('online', syncForeground);

  function loadInvite() {
    const room = inviteRoom();
    if (room && session?.room === room) return;
    cancelCreation();
    const inviteScreen = room ? 'invite' : location.hash.startsWith('#join=') ? 'invalid' : null;
    if (session || (!inviteScreen && ['invite', 'invalid'].includes(screen))) {
      return resetRoom(false, inviteScreen || 'choose');
    }
    present(inviteScreen || (offlineChosen ? null : 'choose'));
  }
  window.addEventListener('hashchange', loadInvite);
  globalThis.ChessOnline = Object.freeze({ take, send: command => send(command), control });
  trigger.hidden = false;
  // Read credentials once, on a document reload only. A new tab may receive a
  // copy of the opener's sessionStorage; discard it before that tab can reload.
  const room = inviteRoom();
  const saved = seatOnReload(room);
  if (saved) startSession(room, saved);
  else {
    forgetSeat();
    loadInvite();
  }
})();
