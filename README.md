# KINGSLAYER

A real-time hex chess variant built with [Anomaly Blood](https://github.com/anomalyco/blood) **0.0.22**. Both players move at once. Each side has **six power** for pieces in motion. A piece's power determines its movement cost and its strength in collisions.

The browser and Cloudflare Worker share an import-free Blood WebAssembly module for the game, v1 protocol and multiplayer state machines. A second, browser-only module calls the engine directly, uses Blood’s [UI toolkit](https://github.com/anomalyco/blood/tree/v0.0.22/pkg/ui) for the title screen, multiplayer dialogs and toolbar, and paints through Canvas 2D bindings. The optional native Linux window runs the same engine offline.

With Blood 0.0.22, Clang, matching `wasm-ld`, Node.js and npm installed:

```sh
npm ci
npm run build
npm run dev:online
```

Open **http://127.0.0.1:8787/**. Choose **Play offline**, or create a room with **Play online** and open its invitation in a second tab. The minimum desktop canvas is **1000 × 640**. Smaller desktop windows pause offline play; online games continue on the server.

The [title art, board background and chess pieces](assets/kingslayer/) were generated with ChatGPT Images. The six pieces were cut out, sized and recolored into two matching sets. The board geometry, legal moves and effects are drawn in Blood. All assets ship with the game. Fonts: [Bodoni Moda](assets/fonts/Bodoni-LICENSE), [IBM Plex Mono](assets/fonts/Plex-LICENSE), [Adwaita Sans](assets/fonts/LICENSE) and [Liberation Serif](assets/fonts/Liberation-LICENSE).

## Browser build

`npm run build` compiles the engine, browser interface and a local Blood page generator in sequence. Edit `pages/document.blood` and `pages/style.blood` for the HTML and CSS. The generated `target/web/index.html` includes the accessible controls and embeds `web/host.js` so the retry button works even if every subsequent download fails. `target/web/404.html` works without JavaScript. Serve the whole `target/web/` directory together: the interface links to exports from the matching engine build.

The inline loader starts `WebAssembly.compileStreaming` for both modules in parallel, before the external scripts run. `web/chess3.js` reuses those compiled modules and links the interface to the engine. Both responses need `Content-Type: application/wasm`, including when compressed.

Open `/` to reach the **KINGSLAYER** title screen, a full-page chooser with **Play offline** (against the CPU or with someone on the same device) and **Play online** (invite a friend). No board, countdown or match clock starts until you choose; Escape or Back does not start a match.

**Play offline** focuses the board and starts a fresh three-second countdown once the game is ready. Use **Online** in the toolbar to open multiplayer controls later; cancelling those controls returns to the same offline board. The first click or tap on an unfocused canvas only restores focus. In offline play, Tab leaves the canvas and pauses the game. Hidden tabs and browser focus loss also pause, with elapsed wall time discarded on return. **Q pauses rather than quitting**; fullscreen uses the page's button.

Rendering follows the browser’s device-pixel ratio (up to 4×), including live zoom/display-scale changes. The board layout and input stay in CSS pixels; a 1000×640 canvas on a 2× display renders at 2000×1280. The browser loads the fonts locally. The [button artwork](assets/kingslayer/buttons.png) uses procedurally drawn brushstrokes and fictional fingerprints. Its irregular edges preserve the full tap targets. The browser’s reduced-motion preference disables animated smoke, embers, title effects, countdown sweeps, blood trails, capture stains, button wipes and menu fades. For native play, use `KINGSLAYER_REDUCED_MOTION=1 npm run play:native`.

Captures hold all pieces and board animation for 82 ms (140 ms for a king), then split the victim along a crimson cut. Moving pieces resume along their routes, catching up at up to 1.16× speed. The simulation, match clock, queues and input continue throughout. Reduced motion skips the hold, spray and split, keeping the casualty indicator beside each player’s status.

To record the staged game after `npm run build`, run `node scripts/record-kingslayer.mjs` for a local duel. Use `--captures` for a double interception, both sides losing a bishop and a king capture, `--intro` for the title and countdown, or `--buttons` for a tour of the menus. The recorder uses Playwright, Chromium and FFmpeg to capture scripted inputs at 30 fps under `artifacts/kingslayer/`. Set `WEB_CHROMIUM=/usr/bin/chromium` to use system Chromium.

Desktop mouse/keyboard layout needs at least **1000 × 640** CSS canvas pixels. Touch browsers use a separate responsive layout rather than shrinking desktop text. Offline matches aren't saved: reloading returns to the chooser. Chromium and Chromium touch emulation have been tested for offline play; real Android/iOS hardware, Firefox and Safari still need compatibility smoke tests.

### Offline mobile play

On a browser whose primary pointer is touch, portrait uses the full-width board and bottom controls; landscape uses a compact side panel. Buttons are at least **44 CSS pixels high**. Phone and tablet layouts keep the full 91-tile board, legal previews, both sides’ available power and readiness, king warnings, current feedback, and high-DPI rendering. Tiny viewports pause rather than clip the board. **Portrait is recommended on small phones**; a 320×568 phone fits in portrait, but its short landscape viewport needs fullscreen or rotation back to portrait. Safe-area insets and dynamic viewport height are respected.

- **Tap your piece, then a marked hex.** For a moving piece this adds a follow-up; tap a numbered hex to remove that step and any after it. Stationary pieces accept their full hex, with a little extra room along the outer edge. Moving pieces accept taps within half the distance between adjacent tile centers. A single-finger tap must start and end on the same target. Drags, multi-touch and cancelled gestures do not issue commands.
- During the three-second countdown, tap a piece to preview its moves; no orders can be entered. The HUD shows each side's **available power out of six** and the selected piece's cost. Landing times estimate arrivals, not when power will become available. Pause blocks new moves and queue edits.
- **Pause / Resume** becomes **Replay** after an offline win or draw. Tap Replay and confirm to start a fresh board and countdown. Cancel returns to the finished board. The result shows the duration and each side’s losses. Use **Flip** to inspect the final position from the other side. During solo play, **CPU: Easy** cycles difficulty; Easy remains the default.
- **Menu** pauses offline play and offers flip, clear selection, new game, mode change, promotion preset, resignation and recent events. New/mode/resign require confirmation. **Rules → Next** shows examples of move, capture, wait, travel and queue markers. **Movement** diagrams show both sides and follow the board flip.
- In local two-player mode, **Touch: White / Black** switches which side your taps, promotion preset and resignation control. Switching clears selections and discards any remaining taps from that frame, not committed or queued orders. This is shared-device simultaneous chess, **not alternating turns or online multiplayer**.
- Background/focus interruptions pause the game and discard elapsed wall time. Fullscreen is optional; unavailable fullscreen produces a message, not a gameplay dependency. Real mobile tab/app switching still needs a device smoke test.

To try a phone on the **same trusted LAN**, serve the existing build bound to your PC’s private LAN address, not `127.0.0.1` (which means the phone itself when opened there):

```sh
# Replace this example with the PC's current LAN address.
npx --yes http-server@14.1.1 target/web -a 192.168.1.138 -p 8080 -c-1
```

Open **http://192.168.1.138:8080/** on the phone. Keep the terminal/server running; Ctrl+C stops it and reboot stops it. This makes the static game available to that LAN, not a published site. Do not port-forward it or change firewall rules just to test. PC/phone guest-network isolation or a firewall may prevent access. Browser fullscreen availability and safe-area behavior vary by mobile browser.

### Build and serve locally

Install [Blood v0.0.22](https://github.com/anomalyco/blood/releases/tag/v0.0.22) on `PATH` or in `~/.blood/bin`. Install Clang and LLVM LLD of the same major version (tested with LLVM 23). An older linker can fail with `Invalid summary version` when reading Clang's bitcode.

Set `BLOOD_WASM_LD` to an absolute path to select a specific linker. Otherwise the build looks for `wasm-ld` on `PATH`, then `wasm-ld-23`, then a copy of the linker bundled with Rustup if available. A standalone LLVM installation is sufficient.

```sh
npm run build
npx --yes http-server@14.1.1 target/web -a 127.0.0.1 -p 8080 -c-1
```

Open **http://127.0.0.1:8080/** for static hosting. The module loader and assets need an HTTP origin.

`npm run build:engine` produces `target/chess3.wasm`. `npm run build` also compiles `target/interface.wasm` and stages both modules with JS, HTML, images, fonts, licenses, `404.html` and `_headers` in `target/web/`. The first UI build needs access to the Blood packages pinned in `interface/package.lock`; to populate the cache in advance, run `blood pkg fetch` inside `interface/`. Serve the **whole directory** with `.wasm` as `application/wasm`. Static hosting supports solo and shared-device play. Online play also requires the same-origin endpoint below. Building does not publish anything.

### Invite-only online play

Choose **Play online** to create a private room as White. Copy the invite link (`/#join=<room>`) from the **Ready** lobby and share it privately. Opening the link bypasses the chooser but does not connect: click **Join as Black** to claim the open seat. Anyone with the link can claim an empty seat; the link contains only the room ID, not a seat token.

Two tabs in the same browser profile can play opposite seats. Each seat uses its own tab's `sessionStorage`, not shared `localStorage`. To reclaim your seat after a refresh, **reload the same seated tab at its unchanged room URL** before the reconnect deadline. A new navigation to the invite never resumes a seat, even in a tab opened from a seated tab. Joining from there uses a fresh token. Closing the tab and reopening the link, switching browser or origin, or clearing site data is not a way to recover your seat.

Both players click **Ready** to start the three-second countdown. A pause request needs the other player's agreement; the requester can cancel it and either player can resume a paused match. Disconnects pause active play for a 30-second reconnect grace period, with limits on repeated disconnect pauses; after grace the disconnected player forfeits. Closing or refreshing is not the same as **Leave**, which resigns during active play or closes the lobby if the host leaves. Leaving a room or backing out of an invite clears the invite hash and returns to the title screen without starting an offline match. Inactive lobbies and finished rooms expire. If both players request a rematch after finishing, the same seats start a fresh countdown in the next round and the votes clear.

The browser renders server snapshots and sends commands to `/api/online`. A Cloudflare Worker routes rooms to SQLite-backed Durable Objects. Each room authenticates the seats and runs its own instance of the Blood module. The server owns time, seat assignments, legal moves and outcomes. The browser draws pending orders immediately and extrapolates movement by up to 650 ms, stopping at the next waypoint until confirmed. The existing v1 checkpoint and per-seat views keep each side’s follow-ups private.

### Build and test online locally

From the repository root (Wrangler and Playwright are root npm dev dependencies):

```sh
npm ci
npm test
npm run dev:online
```

Wrangler dev serves `target/web/` and the Worker’s `/api/online` directly at **http://127.0.0.1:8787/**. With it running, use another terminal:

```sh
node scripts/online-protocol-test.mjs
ONLINE_URL=http://127.0.0.1:8787/ WEB_CHROMIUM=/usr/bin/chromium node scripts/online-input-test.mjs
WEB_CHROMIUM=/usr/bin/chromium node scripts/same-profile-test.mjs
```

The same-profile test covers invite isolation across tabs and seat recovery on reload.

To include the Pages Function and its `ONLINE` service binding in a local test, leave `npm run dev:online` running, start `npx wrangler pages dev target/web --port 8788` in a second terminal and run the same tests with `ONLINE_URL=http://127.0.0.1:8788/`.

#### Online wire protocol (v1)

- `POST /api/online` with `Content-Type: application/json` and `{"token":"…"}` returns HTTP 201 and `{"room":"…"}`. The room is 32 random lowercase hex characters generated by the server. Each seat token is 64 lowercase hex characters generated by browser crypto and saved for the room in tab-scoped `sessionStorage`. Only a reload of the seated tab automatically reuses the saved token; reconnects while the page is open use its current token. Never put tokens in links, URLs, page markup, or logs.
- WebSocket upgrade: `GET /api/online?room=<room>`. The first message is `{type:"hello",v:1,token}`. In an unexpired room, a known token reclaims its seat and an unknown token claims Black only if the seat is open. Reject unknown tokens when full and all tokens when expired. No room data is sent before authentication.
- After hello, client messages are `{type:"ready"}`, `{type:"command",round,seq,command}`, `{type:"pause"}`, `{type:"resume"}`, `{type:"rematch"}`, `{type:"ping",nonce}`, and `{type:"leave"}`. For pause voting, `pause` proposes or accepts the other seat's request; the requester uses `resume` to cancel. Either seat can use `resume` once paused.
- Replies are `{type:"pong",nonce}`, `{type:"error",message,fatal}` (`fatal` is boolean), or a per-seat state with these fields:

  ```text
  {type:"state", v:1, room, side:"White"|"Black", round, phase,
   connected:{White:bool,Black:bool}, ready:{White:bool,Black:bool},
   pauseBy:null|"White"|"Black", rematch:{White:bool,Black:bool},
   remainingMs:null|number, forfeit:null|"White"|"Black", ack, view}
  ```

  `phase` is `lobby`, `playing`, `paused`, `reconnecting`, or `finished`; `pauseBy` is the proposer, `remainingMs` is disconnect grace, and `forfeit` names the loser. `view` is null in the lobby and otherwise the complete opaque game view for that seat, including `view.now`, on every state.
- `round` is an integer starting at 1. Command `seq` is a positive, increasing integer starting at 1 for each socket, without reset on rematch. `ack` starts at 0 and tracks the last processed sequence on that socket, including rejections, which also get a descriptive error. Do not retry commands across reconnects.
- Same-origin only, no CORS: `https://kingslayer.crispier.me`, `https://chess3.crispier.me`, `https://chess3-cea.pages.dev`, `https://*.chess3-cea.pages.dev`, and HTTP `localhost` or `127.0.0.1` with a port for local testing.

### Deploy KINGSLAYER

[kingslayer.crispier.me](https://kingslayer.crispier.me/) uses a standalone Cloudflare Worker with static assets, HTTPS redirection and its own SQLite-backed Durable Objects. Its [configuration](server/kingslayer.jsonc) also manages the custom domain. The production commands below publish the working tree, including uncommitted changes, independently of the `chess3` Pages project.

```sh
npm run deploy:kingslayer
npm run verify:kingslayer
ONLINE_URL=https://kingslayer.crispier.me/ WEB_CHROMIUM=/usr/bin/chromium node scripts/online-input-test.mjs
```

### Separate chess3 Pages deployment

The steps below are for staging; they do not imply multiplayer is live at **https://chess3.crispier.me/** or **https://chess3-cea.pages.dev/** (Pages project `chess3`, branch `main`). Pages' root `wrangler.jsonc` binds the new non-public `chess3-online` Worker as `ONLINE`, and `functions/api/online.js` forwards the same-origin endpoint to that binding.

Check the Worker bundle and Pages proxy locally from the repo root:

```sh
npm test
npx wrangler deploy --dry-run --config server/wrangler.jsonc
npx wrangler pages functions build --outdir target/pages-test
```

For a real deployment, run `npx wrangler login` if needed, then publish the Worker before Pages. The Worker command updates the service used by every Pages deployment bound to `chess3-online`, including production. A Pages preview branch only isolates the frontend.

```sh
npx wrangler deploy --config server/wrangler.jsonc
npx wrangler pages deploy target/web --project-name chess3 --branch online-preview
```

The first command deploys the Worker and its SQLite Durable Object migration. On the returned Pages preview URL, run `npm run verify:web -- <preview-url>` and the online input test with `ONLINE_URL` set to that URL. Check invites, play and same-tab reload with two tabs in one profile before promoting. Only then use `npm run deploy:web` to upload the current local bundle to production, and run `npm run verify:web -- <production-url>` on both production hosts. Direct uploads include uncommitted changes and do not build, commit or push. No DNS changes are needed; Pages rollback is under **Workers & Pages → chess3 → Deployments**.

To run the offline rendered-input regression suite **against a public deployment**, without opening your personal browser:

```sh
WEB_URL=https://chess3-cea.pages.dev/ WEB_CHROMIUM=/usr/bin/chromium npm run test:web
# Or the primary custom domain:
WEB_URL=https://chess3.crispier.me/ WEB_CHROMIUM=/usr/bin/chromium npm run test:web
```

This uses isolated headless Chromium, requires HTTPS and produces the usual screenshot/OCR reports. `WEB_AUDIT` and `WEB_MOBILE_CASE` can restrict the suite as below. Production checks do not change infrastructure or shared game state: each browser has its own local match. Real Android/iOS testing is still separate from touch emulation.

### Offline headless browser verification

```sh
npm ci
npx playwright install chromium
npm run build
npm run test:web-host
npm run test:web
npm run test:web-queue  # Requires a local build in target/web/
```

The queue test uses isolated headless Chromium and rendered captures to check two queued legs, editing via desktop right-click or touch, and automatic continuation to the expected hex. It does not use a game-state hook.

Alternatively, use an existing Chromium executable **in its own isolated headless profile**, not your desktop session:

```sh
WEB_CHROMIUM=/usr/bin/chromium npm run test:web
```

By default the headless audit starts a loopback server on a free port (or uses an HTTPS deployment supplied through `WEB_URL`), uses real mouse/keyboard/touch events, and checks canvas screenshots through ImageMagick/Tesseract OCR. These two tools are required. It runs at 1× and 2× pixel density, checks the actual backing resolution, and switches live to 1.25× to verify fractional scaling and click alignment. It verifies the preview-only countdown, available power, selection/readiness, movement and landing estimates, an Easy CPU reply, level changes, rules, simultaneous White/Black orders, manual/focus pause, Tab escape, ignored off-canvas commands, compact/undersized resizing, Q and fullscreen. Paused captures must be byte-identical, including when returning from Rules or cancelling a confirmation opened from the desktop Match menu. Browser errors fail the run. The mobile suite covers 390×844 at 3× density, 320×568, 844×390 and a 768×1024 tablet at 2×: countdown locks and preview guidance, power and readiness, completed/fast taps, full-hex selection, ignored drag/multi-touch/cancel and short cross-button gestures, CPU play/levels, manual/focus pause, paginated rules/movement, promotion, flip, both local sides, confirmations and cancellation, rotation, Black resignation, Replay, fullscreen and too-small recovery. Evidence goes to fresh `artifacts/web/headless-*` directories. Browser and test server close even on failure. Your normal browser, accounts and desktop focus are untouched.

The combined audit takes several minutes. Run a subset when iterating:

```sh
WEB_AUDIT=desktop WEB_CHROMIUM=/usr/bin/chromium npm run test:web
WEB_AUDIT=mobile WEB_CHROMIUM=/usr/bin/chromium npm run test:web
WEB_AUDIT=mobile WEB_MOBILE_CASE=small-phone WEB_CHROMIUM=/usr/bin/chromium npm run test:web
# Mobile cases: phone, small-phone, landscape-phone, tablet.
```

## Deliberate plays, not a spamfest

- The **3–2–1 countdown** is preview-only: you can select a piece and see its moves, but neither side can start a move or queue an order. The desktop match clock excludes those three seconds.
- **Each side has six power from the first live moment.** Only moving pieces use it. A queen and knight can travel together (4 + 2), or as many as six pawns can travel at once. With one power available, an idle pawn can move but a rook cannot; rejected orders do not wait in a queue.
- **A committed move cannot be cancelled or redirected.** A moving piece can queue up to **two** editable follow-ups, even with no power available. Select it and choose a mark from the projected end of its plan, including planned captures and promotions. Queued moves reserve neither power nor lanes. Deselecting leaves the plan intact. Queues cannot be edited during countdown, pause, or after the game ends.
- **No post-move cooldown.** Power returns when a mover lands or is lost. After landing, combat, promotion and match-end checks resolve before any continuation. If the piece survives and play continues, the next queued move starts immediately if legal from the actual landing hex and affordable at the piece's current cost. For example, a pawn that becomes a queen needs four power for the next leg. When several queued moves are due to start on the same tick, pieces that haven't just promoted go first so they can reuse their power before newly promoted pieces can spend it. If the move fails either check, the remaining queue is dropped without retargeting. Losing a mover also clears its queue.
- Travel times count the play's steps: **1.2 seconds per touching step** for pawns, bishops, rooks and queens; **0.8 seconds** for a king step; **1.2 seconds** for a knight jump. Longer slides take proportionally longer. Repeated clicks cannot shorten travel.
- **No automatic attacks, damage-per-second, health bars, healing, or army advance.** Idle pieces stay put. To capture, choose a legal chess move.

The former RTS controls **A/S** have been removed. The game no longer sends whole armies into automatic combat.

## Movement

Short moves count **edge-touching neighboring tiles**, not two competing kinds of hex diagonals. Colors are decorative; no piece is tied to a color.

| Piece | Power | Legal play |
| --- | ---: | --- |
| King | 2 | One of the six touching tiles |
| Bishop | 2 | Walk one or two touching steps; may turn once, but cannot pass through pieces |
| Knight | 2 | Jump to any tile exactly two steps away; ignores intervening pieces |
| Rook | 3 | Slide any distance along a straight row of touching tile centers |
| Queen | 4 | Rook slides plus bishop's short walks |
| Pawn | 1 | One step forward, forward-left, or forward-right; the same pattern moves and captures |

Friendly pieces block destinations. Slides stop at the first occupied tile; bishops need an empty intermediate tile. Only committed travel lanes and destinations are reserved against other friendly orders; queued moves do not block anyone. A move is a **single play within its piece's range**, not unlimited pathfinding across the board.

Pawns promote at the opposite sloping rim, where another straight-forward step would leave the board. The preset choice is fixed when that pawn move is committed or queued; changing the preset afterward affects only newly entered moves. There is no double pawn move, en passant or castling.

## Captures and simultaneous play

- A travelling piece captures a stationary enemy **of any rank when it lands at the occupied waypoint**, not when sprites first touch. It stops at that square rather than continuing through it. A new blocker can therefore stop a slide.
- When opposing movers collide, **the stronger piece continues unchanged**, including its queue, and the weaker piece is lost. Equal-power movers are both lost. Collisions are evaluated together in the same simulation step, not by submission order.
- Knights leap over intervening stationary pieces and ground traffic until approaching their landing square. A landing can still be contested.
- Moving pieces vacate the static board; their real positions determine interceptions. You order moves to marked hexes, not to enemy sprites. Clicking a moving enemy does not lock onto it or redirect your order; use the visible routes to plan an interception or escape.
- **Capture the king to win.** King-threat warnings include stationary attacks and incoming committed routes. They are advisory, not a forced response or legality restriction. Simultaneous king captures draw. Three active minutes without a capture or pawn advance also draw.

The fixed-step simulation runs in **20 ms steps**, independently of rendering. Swept collision checks prevent travel from skipping crossings. Moving-center contact uses a quarter-tile radius rather than sprite edges, so a lateral evasion need not be issued almost instantly. Units have stable identities: selecting a moving piece follows the actual piece, even if another piece occupies its vacated origin.

The board has 91 tiles and symmetric 18-piece armies: king, queen, two rooks, two knights, three bishops and nine pawns. This is **not tournament Gliński chess**. White begins at the bottom. Files `a`–`k` run left to right in the unflipped view; flipping preserves coordinates.

## Offline controls

| Control | Action |
| --- | --- |
| White: left click | Select your piece, then choose a marked hex to move or queue |
| White: right click | On a numbered hex, remove that step and any after it; otherwise deselect |
| Black in local mode: arrows, comma / period | Move the blue hex cursor |
| Black: Space | Select your piece, choose a marked hex to move or queue, or trim from a numbered hex |
| Backspace | Undo the last queued move for White in solo play or Black in local play; if Black has no queued move, clear Black's selection |
| 1 / 2 / 3 / 4 | White promotion: queen / rook / bishop / knight |
| Shift+1 / 2 / 3 / 4 | Black promotion preset |
| Esc | Go back or cancel a dialog, or clear both selections if no dialog is open; does not toggle pause |
| P / Pause or Resume button | Pause / resume |
| Menu button | Pause and open match options and recent history |
| F | Flip the board |
| N | Confirmed restart with a fresh countdown |
| M | Confirmed switch between solo and local mode |
| C / click CPU level | Cycle Easy → Normal → Hard in solo mode |
| H / Menu → Rules | Open the field guide; choose **Piece movement** for illustrated patterns |
| R / Shift+R | Confirmed White / Black resignation (Black only in local mode) |
| Enter | Confirm restart, mode change or resignation |
| Q | Quit on native desktop; pause in the browser |

Select a stationary piece by its hex or a moving piece at its visible position. Select it again to deselect. Order moves to marked hexes, not to overlapping sprites; an enemy on an unmarked hex is not selectable.

- **Board markers:** Ivory marks White’s destinations; pale blue marks Black’s. Filled dots mark empty destinations and bright rings mark capture targets. Hollow dots indicate a wait. Moving pieces have matching outlines and paths with endpoint circles. Selected movers show dashed paths and **1 / 2** for their queued legs. A red outline and `!` badge mark threatened kings.
- **Desktop route preview:** With a ready piece or a mover with queue space selected, hover a legal destination to see that leg's projected route and travel time. Nothing is ordered until you click. In local play, Black can preview with the keyboard cursor and confirm with Space.
- **Power and timing:** Both HUDs show each side's **available power out of six** (higher means more is free) and the selected piece's cost before you commit. They also show a selected mover's queue length and current-leg ETA. Mover ETAs estimate landings, not guaranteed power release: a queued leg may start immediately, and a slide can land sooner if it meets a blocker.
- **Feedback:** Two inward points mark the selected piece. A dark red trail shows where a moving piece has been; the ivory or blue line ahead shows its committed route. Captures briefly stain nearby tiles. The match result takes priority, followed by brief rejection notices. Captures, interceptions and promotions outrank routine arrivals and successful commands. Changing selection clears stale notices. Landing estimates, board effects and notice expiry freeze during pause.

### CPU difficulty

**Easy is the default.** Click the CPU level next to Black’s status or press **C** to cycle levels, even during a game:

| Level | Decision interval | Play style |
| --- | --- | --- |
| Easy | 2.4 seconds | One move at a time; short, varied legal moves without tactical scoring |
| Normal | 1.5 seconds | Can start another move if power allows; prefers captures and protects its king |
| Hard | 0.65 seconds | Same tactical policy as Normal, reacting faster |

Level changes do not restart the game or cancel existing moves. They reset the CPU's decision timer and apply to future orders. Restarting or switching modes preserves the selected level for this session (it is not saved between launches). All levels obey the same six-power budget and movement, capture and commitment rules as human players; Easy chooses to move only one piece at a time.

**Manual pause, menus, focus loss and undersized windows freeze both sides, including the countdown.** On desktop, going back from a guide or cancelling a confirmation opened from the Match menu returns to that menu without resuming play. Closing the menu or regaining focus does not clear a manual pause. No catch-up movement accumulates. Either local player can pause. After a match, choose **Replay** or press **N** on desktop and confirm to start again. Offline sessions are not saved and there is no time rewind; only future moves can be undone.

## Native Linux build

The optional desktop game builds on 64-bit Linux with Blood 0.0.22, Clang and the development libraries for X11, Cairo (Xlib and FreeType support) and FreeType. It runs under X11 or Xwayland. Blood compiles the desktop host and game engine together and links those system libraries directly. Run the game from the repository root so it can find its assets. Online play is available in the browser.

```sh
npm run play:native
# Or: bash scripts/build-native.sh
#     ./target/native/chess3
```

## Verification

`npm test` builds the web bundle, runs the Blood tests in release mode, then runs the Node tests for the Wasm adapter, browser host, online client and room logic. Blood tests cover movement, collisions, power, promotion, outcomes, touch input, round transitions, reconnect deadlines and pending orders. The Node tests run the compiled Blood lobby, room and simulation with a controlled host clock. They check mid-move checkpoint recovery, private queues and hibernation. Build the engine before running `npm run test:web-host` separately.

```sh
npm test
npm run test:blood
```

On Linux with an active Wayland desktop, Xwayland, xauth, a C compiler/X11 headers, ImageMagick and Tesseract:

```sh
./scripts/audit-native.sh
```

The audit compiles a separate C test driver that sends mouse and keyboard events through a disposable, authenticated Xwayland display at 1280×900 and 1000×640. It checks F10 captures with OCR for power, selection, legal moves, rejection messages, simultaneous orders, flipped controls, dialogs and resignation. Paused captures with moves in flight must be byte-identical. Diagnostics and images stay in the fresh run directory.

For occasional native captures, pass `--capture-dir PATH` with an existing directory and press **F10**.

## Code

- `engine/board.blood`, `orders.blood`, `simulation.blood`, `cpu.blood`: geometry, commitments, power, fixed-step travel, captures, outcomes and CPU.
- `engine/input.blood`, `drawing.blood`, `hud.blood`, `dialogs.blood`: interaction, layout and drawing commands.
- `engine/geometry.blood`: hexagons, tapered cuts, atlas crops, fragment and button clips, and background framing. Canvas 2D and Cairo consume the same 128-byte drawing commands. Blood compares the commands and UTF-8 labels with the previous frame to skip unchanged repaints.
- `engine/flow.blood`, `motion.blood`, `impact.blood`: title lights, background animation, movement trails, global hit stop and capture effects.
- `engine/endpoint.blood`: allowed origins, request routing, rate limit selection, body size policy, collision retries, HTTP responses and the room ID format shared with browser invites. The Worker streams the bounded request, hashes the seat token and calls the Durable Object's `create` RPC. The public endpoint and v1 protocol are unchanged.
- `engine/connections.blood`: pending connection limits, hello deadlines, seat claims and replacement, message budgets, acknowledgements and socket attachments. The Worker assigns temporary socket IDs on each wake and hashes credentials before passing a hello to Blood.
- `engine/room.blood`, `server.blood`: authoritative clock, command sequencing, votes, disconnect grace, expiry, snapshot scheduling, per-seat publications and hibernation recovery. The Durable Object supplies wall time and persists the named v1 record and token hashes before sending state.
- `engine/client.blood`, `lobby.blood`: invites, room creation deadlines, session state, page suspension, reconnect backoff, heartbeat, bounded inbox, commands, focus requests, seat labels, available actions and status text.
- `engine/browser.blood`, `bindings.blood`, `stage.blood`: frame timing, pixel density, repaint decisions, event subscriptions, gestures, keyboard routing, board availability and status announcements. Each frame drains network updates before simulation and local input afterwards. The client yields to the browser for socket writes and applies the delivery result before processing the next order.
- `interface/screens.blood`, `view.blood`, `paint.blood`: responsive `ui.View` rows, text and buttons, `ui.kit` button metrics, and the custom brushstroke artwork. The presented node rectangles drive both drawing and hit targets.
- `interface/runtime.blood`: direct Wasm calls into the engine for frame updates, scaling, background sampling and double buffering. Each module has its own memory. Only active `Draw` records and UTF-8 bytes cross into the painter. `interface/canvas.blood` mirrors the layout in `engine/drawing.blood`. The Worker and Linux build have no UI toolkit dependency.
- `interface/surface.blood`, `document.blood`, `focus.blood`, `canvas.blood`: two retained `ui.web.Surface` instances, accessible names, descriptions, disabled states, logical bounds, dialog focus policy, brush animation and Canvas 2D painting. `web/interface.js` links the modules and provides DOM and graphics operations. Browser focus changes run after layout returns, since they can trigger more events.
- `engine/prediction.blood`: replay unacknowledged orders against each new server position and release dependent commands one at a time.
- `engine/api.blood`, `wire.blood`, `web/codec.js`: shared ABI, checkpoint validation, move history, queue privacy, v1 JSON conversion and Wasm memory bindings.
- `web/chess3.js`, `host.js`, `online.js`: asset loading, animation callbacks, browser events, focus, recovery, clipboard access, tab-scoped credentials and socket I/O.
- `server/src/` and `functions/api/online.js`: authoritative Worker, Durable Objects and Pages service-binding proxy.
- `native/window.blood`, `paint.blood`: Linux event loop, asset lifetime, captures and Cairo rendering. `native/x11.blood` and `cairo.blood` declare system library functions through Blood’s `extern service` bindings. `workspace.blood` connects the desktop package to `engine/`.
- `scripts/build-engine.sh`, `build-web.sh`, `build-native.sh`: Wasm, static bundle and optional Linux executable.
- `scripts/audit-web.mjs`, `scripts/browser-input-test.js`, `scripts/check-web-captures.sh`: isolated headless input and rendered-HUD assertions.
- `scripts/queue-input-test.mjs`: rendered desktop and touch queue regression.
- `scripts/record-kingslayer.mjs`: deterministic Chromium recordings of matches, captures and menus.
- `scripts/audit-native.sh`, `scripts/native-input-test.c`, `scripts/check-native-captures.sh`: isolated native inputs, fresh complete captures, and assertions on the rendered HUD.
- [POLISH.md](POLISH.md): gameplay regression checks and open playtesting questions.

Run `npm run source:count` to measure the share of first-party production source written in Blood. It counts nonblank lines except `//` comment lines, excludes tests, scripts, manifests and dependencies, and counts the Blood page generator and JavaScript loader once each. Generated markup, binaries and assets are excluded. Shared browser and Worker bindings count under browser JavaScript.
