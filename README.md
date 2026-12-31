# Star-Panel

**A cockpit companion for Star Citizen on Linux and Windows:** a live status window, a refinery
calculator, a blueprint tracker, Wikelo checklists, and an OpenDeck plugin that turns your Stream Deck into a
ship's control panel.

![The Star-Panel window in a MISC Prospector](docs/images/window-ship.png)

Star-Panel reads the game's own **local telemetry** (on your own PC) and its log files.
It never talks to CIG's servers and never automates anything: the only thing it ever sends to the
game is a deck key **you press yourself** or a voice command you give, as that key's binding or,
with your say-so, as the game's own action for it ([Game actions](#game-actions-50)).

---

## Contents

- [What it does](#what-it-does)
  - [Cockpit window](#cockpit-window)
  - [Harvestable resource map](#harvestable-resource-map)
  - [Refinery calculator](#refinery-calculator)
  - [Storage](#storage)
  - [Blueprints](#blueprints)
  - [Keybinds](#keybinds)
  - [Wikelo](#wikelo)
  - [OpenDeck plugin](#opendeck-plugin)
  - [Dials and touch strip (Stream Deck + and + XL)](#dials-and-touch-strip-stream-deck--and--xl)
  - [Voice control](#voice-control)
  - [Ready-made deck pages and automatic switching](#ready-made-deck-pages-and-automatic-switching)
- [Install](#install)
- [Setting up Auto profile by hand](#setting-up-auto-profile-by-hand)
- [Notes](#notes)
- [Building from source](#building-from-source)
- [Code signing policy](#code-signing-policy)
- [Credits](#credits)
- [Licence](#licence)

---

## What it does

### Cockpit window

The window waits for the game and connects by itself. It rearranges itself for what you're
doing: in a ship you get flight, shields and power; on foot you get your body, vitals and the
environment.

| In a ship | On foot |
|:---:|:---:|
| ![Ship view](docs/images/window-ship.png) | ![On foot view](docs/images/window-on-foot.png) |

**On a phone or tablet:** Options > **Phone and tablet**, tick the box, open the address it shows in
the device's browser on your home network, and enter its 4-digit code once. You get the same cards
(tabs on a phone, a grid on a tablet), live, and a Controls tab of buttons that ask the game to do an
action (with [game actions](#game-actions-50) on). Add the page to the home screen to open it
full-screen. It's off until you turn it on, only paired devices see anything, and nothing leaves your
network; the connection isn't encrypted, so use it on a home network you trust.

**Arrange the panels for your screen:** Options > **Arrange panels**. Drag panels between columns by
their grip, add columns, make a column 1 or 2 wide, and drop panels you don't want on **Hidden**.
Each situation (in a ship, in a turret, in a ground vehicle, on foot) keeps its own arrangement.
**Scale** (also Ctrl+= and Ctrl+−) makes everything bigger for 1440p and 4K screens. Five columns
fit a 1080p screen without scrolling. **Reset to default** brings back the standard arrangement.

- **Body**: health and heart rate, with **oxygen, body temperature, food and water** as gauges
  either side of your character.
- **Threat level** (Calm / Alert / Danger) from warning lights, shields, hull and health. A tone
  plays only when it rises, and a hazard stripe shows under the top bar.
- **Time left** for hydrogen, oxygen and body temperature while they're running down. Food, water,
  hydrogen and quantum fuel bars **flash** once they're at 15 % or less.
- **Four window styles** (**Options > Window style**): brushed steel, hazard tape, holographic (cyan, ice,
  amber or neon) and carbon fibre (black, red or blue). The dots under a style's name pick its colour.
  Green, yellow and red keep their meaning in all of them; where the style itself is yellow or amber,
  "attention" turns orange.
- **Voice callouts**: a calm ship-computer voice ("Missile lock", "Rear shields down", "Oxygen
  low", "Quantum drive ready", "Check altitude", "Terrain"…). Radiation ticks like a Geiger
  counter. **Options > Sound** turns everything on or off, picks the kinds of callout you hear, and
  the voice: Alba (British, female), LJSpeech (American, female), John or Bryce (American, male).
- **Radar altitude callouts** on the way down: "Five hundred", "Four hundred" … "Ten", "Five",
  each said once per descent (their own category in the Sound settings).
- **Flight**: speed, heading, altitude, radar altitude, climb rate, air density, a **Landed /
  Space / Airborne** status that also works at station pads and in orbit, and a "Terrain" warning
  when you're too low and too fast.
- **Shields and hull**: the shield ring is drawn as you see it in game (front at the top, rear at
  the bottom, left and right at the sides), plus a power panel, warning lights and fuel strips.
- **Turret view**: in a turret the centre of the window switches to your guns: how many are ready,
  each weapon's state, decoys and noise, light amplification, the threat level and the ship's
  shields, hull and warning lights. The picture is the same turret on every ship.
  The MOLE's mining turrets and the MOTH's salvage turrets have a view of their own, with the
  laser's or salvage head's state when the game sends it, beside what there is to mine or salvage.
- **About this ship**: the **?** beside the ship's name opens its cargo, quantum range, shields, hull,
  speeds, gun damage and hydrogen tank, with the weapons and components it's sold with (size, class and
  grade). It's always the stock equipment: the game doesn't say which parts you've changed.
- **Ground vehicles and ATLS suits**: the game only tells Star-Panel which seat you're in, so the
  window shows the vehicle's picture and name, your vitals and surroundings, and what you can mine
  with it (ROC: ground vehicle mining, ATLS GEO: hand mining).
- **Quantum**: destination, ETA, spool, master mode, plus a trip log (distance, flights, jumps).
  Shows how far the fuel in your tank gets you. If the game doesn't say how long a jump was, it's worked
  out from the fuel it took and marked **~**. With the engines off, the fuel shown is the last reading.
- **Resources here**: what the harvestable map lists where you are (ship mining, hand mining,
  salvage), with the best refinery for each ore. **Map** opens the map at that place in its own
  window. Among a Lagrange point's rocks the game names only the star, so the place you last left or
  jumped to is used ("near here"). At a refinery its ore bonuses show instead; **Mining** switches.
- **Server and performance**: ping, packet loss, server FPS and hitches, your FPS, GPU and VRAM.
- **Session**: wallet, earnings, aUEC per hour and recent events. Two seconds after you close
  the game, a **session summary** opens: time, earnings and aUEC per hour, wallet and fuel graphs
  over the session, and how long you spent (and earned) on foot, flying, in quantum, in combat,
  mining and salvaging. Contract pay is listed by contract, from
  the game's log; money from selling ore or salvage counts for that work. The
  summary is saved with the session.

![The session summary](docs/images/session-summary.png)
- **Auto size**: the window fits its height to the panels.

![The four window styles and their colours](docs/images/window-styles.png)

![In a Greycat ROC](docs/images/ground-vehicle.png)

<img src="docs/images/turret-view.png" alt="The turret view during a missile warning" width="420">

> Location, contracts, quantum, shields, master mode and performance come from the game's
> telemetry.

### Harvestable resource map

A 3D map of the Stanton, Pyro and Nyx systems showing **what can be harvested where**: every
planet, moon, asteroid belt, Lagrange point, mining base, station and city, with its resources. Planets
and moons show their real surface colours and stations their in-game shapes, both built from the
game's files. On Windows it opens inside Star-Panel's window (the **Map** pill); on Linux, in a
map window of its own.

![The harvestable map at Hurston](docs/images/harvestable-map.png)

- Each place lists its resources by how you'd gather them: **ship mining**, **ground vehicle
  mining**, **hand mining**, **plants and surface items**, and **salvage**. Each comes with its
  share of the rocks or deposits there.
- Nyx I's ship-mining shares (marked ≈) are estimates worked out from the planet's own maps.
- **Find a resource or service** searches every system at once: ores and plants, or station services
  such as a refinery, a hospital or vehicle rental.
- Clicking a station or city lists its **services**: landing, repairs, medical, trade and shops.
- Clicking a refinery station shows its bonuses for each ore, from the same data as the
  Refinery calculator.
- The **Map** button on the window's Resources card opens the map at your current location.
  `star-panel --map <place>` does the same from a terminal.
- Orbit, pan and zoom freely, double-click to focus a body, and switch systems from the top bar.

The resource data comes from the game's own files and is regenerated after each patch.

### Refinery calculator

Plan a refinery job, compare every method, and start a countdown. The **Refinery** pill opens it.

![The Refinery view](docs/images/refinery.png)

- Picks the station from where you are (or where you're quantum travelling to).
- Compares all nine methods by time, cost, yield and profit, with *Fastest*, *Cheapest*,
  *Best yield* and *Best profit* badges, and a per-ore breakdown.
- Station bonuses for every ore and the best stations for your batch.
- Live prices from UEX Corp (cached for an hour), or a built-in snapshot.
- Job countdowns that keep running in the main window, plus a "Job completed at refinery"
  callout.
- **Read the terminal** fills it in for you (below).
- The engine is checked against **1,331 in-game observations** in the test suite.

**Read the terminal.** With the refinery terminal open in the game, one click takes a picture of the
Star Citizen window and reads the order on it. Only that window is seen, only at your click, and the
picture isn't saved.

- **On Linux** your desktop asks which window to share, the first time: choose Star Citizen and let it
  remember. **Another window…** asks again.
- **On Windows** it finds the game's window by itself (a yellow edge may flash around it: that's
  Windows saying it's being pictured). If Windows can't picture the window, the part of the screen it's on is
  used, so keep it uncovered; set the game to borderless or windowed.

**Or from a screenshot:** choose one you've taken, or drop it on the window.

Either way, Star-Panel finds the order panel, even at an angle, and shows what it read for you to
check. Nothing is used until you click:

- **An order being set up:** **Fill in the job setup** puts in the station, method, ores, idle material and usage.
- **An order being processed:** **Start its countdown** adds it to your jobs, with its yield and
  qualities ready for storage. Reading the same order again puts its time right.
- **A completed order:** **Collected: save it to Storage** puts what came out into Storage, and clears its
  countdown if it was in your jobs. Read it before you collect it in the game. The lines are checked
  against the terminal's total, so you're told if there's more to scroll to.
- **Several orders on one screen:** each is read and shown by itself, with its own button, so you save only the
  ones you pick up. When all of them are finished and nothing needs checking, **Save all to Storage** does them
  in one go. **Undo** takes them back one at a time. If one is cut off or too small to read, you're told.

The figures are checked against each other and the calculator, and a line that doesn't add up is
amber: click a figure to correct it. The whole SETUP, PROCESSING or COMPLETED panel has to be in view and not too small. For a list longer
than the terminal shows, scroll it and click **Read more** (or **Add another…** for a screenshot). The first time,
it downloads a text reader (12 MB). Pictures are read on your PC and sent nowhere.

**Without leaving the game:** say "computer, read the terminal", or press the **Read refinery
terminal** key on your deck. Star-Panel's window has to be open; it turns to the Refinery page, where the
order waits to be checked, and says whether it was read. After scrolling a long list, do it again
to add the rest. On Linux, click **Read the terminal** in the window once first, to choose the game's window.

### Storage

Keep track of the materials you hold, with their quality. It's in the Refinery view and beside
every recipe in the craft view.

- **Refinery jobs**: a job you start keeps its yield. When you've picked it up, press **Collected**, on the
  Refinery page or the main window's job list: its ores go into Storage. If an ore's quality (200 to
  1000) isn't known, it asks first. **Discard** clears a job without saving (you sold it, say), and **Undo**
  brings either back.
- **Add what you have** by hand: ore, gems (counted in pieces) and anything else a recipe uses.
- **Where it is:** a collected job's ore is kept at that job's station. When you've hauled it somewhere else,
  click its location, or press **I moved something…** on the Storage page: tick what you moved (all of a line or
  part of it) and choose where it is now, from the list or typed, like a ship's name. **Set missing locations**
  does the same for what has none yet. Do it after you unload, so your list matches what you've done in the game.
- **Click a material** on the Storage page to see how many blueprints use it, by type, and how many of those
  you own. Click its picture for a window with a bar for each type: how much of it uses the material.
- Amounts can be corrected or removed at any time. Star-Panel can't read your inventory from the
  game, so it knows only what you save here.

### Blueprints

Every crafting blueprint you've been rewarded, kept for good. The **Blueprints** pill opens it.

![The Blueprints view](docs/images/blueprints.png)

- Read from your **LIVE** `Game.log` and `logbackups`, then watched while you play: a new reward
  shows up within seconds.
- Saved in Star-Panel's own list, so nothing is lost when the game deletes old logs.
- Works with **community language packs** in English that colour the notification or rename items. One
  that translates the words "Received Blueprint" isn't read yet.
- Browse by group and type with owned / total counts, or search everything at once.
- **Missing** shows what you don't have yet. Mark one with **I own this**, or tick several and
  **Add selected**, with an optional month and year.
- Each blueprint's card shows **a picture of the item**, rendered from the game's own models
  (armour as the whole set, front and back; paint variants in their own paint). Click it to see
  it full size.
- Under the name: the item's **size, grade, class and type** (and an armour piece's slot), the
  game's **description**, and the **stats** it lists (damage reduction, flow rates, laser power,
  magazine size, rate of fire …), with the maker as the game names it.
- And **what it takes to craft**, slot by slot (mineral and SCU, or item and count), and the
  craft time.
- **Can craft** lists the ones you own that your Storage has the materials for, and where: "Ready at
  Lorville", or what to bring from where. One craft takes a material at one quality, so small piles of
  different quality don't add up.
- **Almost there** lists the ones you own that are just one material short, and how much of it you need.
  The buttons above the list name the materials, the one that finishes the most first; click one to see
  only its blueprints, how much makes one of each, and where to get it.
- **Receivable only** (the default) limits the lists to blueprints the game actually rewards.
- **Export / import** your list as JSON, to move it to another PC or keep a backup.

The catalog (1,721 blueprints, 857 of them from missions) is generated from the game's data files, so
new blueprints are known as soon as the data is regenerated for a patch.

#### Which missions give a blueprint

**Missions (n)** on a blueprint lists every mission that can reward it, easiest first. Pick
one for the full mission card:

![The missions that reward a blueprint, and a mission card](docs/images/blueprint-missions.png)

- The mission's **real brief**, with places the game fills in at runtime shown as `[LOCATION]`,
  `[ITEM]` and so on, and the game's own highlights.
- Tags for the **system**, **legal / illegal**, **intro / chain**, and **shareable / solo**.
- **Difficulty** as one rating from 1 to 5 stars (very easy to very hard), from the game's own
  weighting of four ratings (mechanical skill, mental load, risk of loss, game knowledge); hover
  for the breakdown.
- **Requirements**: where it's offered, its place in the chain, the reputation rank needed, party,
  buy-in, and **what it opens up** (the follow-up missions).
- **Enemies**: the ship groups that spawn (hostile, to protect, objectives), with counts and the
  hull names where the mission names them.
- **Blueprints**: everything in the mission's reward pool, with the ones you own ticked.
- **Rewards**: aUEC, reputation, items, and the blueprint odds ("1 of 12 in pool · 100 %").
  Hauling pays by route, so those show "set by the route".

Blueprints that no mission gives (event rewards such as ORS or XenoThreat) show a short note
instead.

#### Craft it: what it takes and what your materials' quality does

**Craft it** is on every blueprint and opens the craft view:

![The craft view](docs/images/craft-view.png)

- **Craft**: set how many to make (amounts and craft time scale with it), and type the quality
  of each material from your scanner. It shows the value that quality counts as, and what each
  slot does to each stat.
- **Crafting at**: the place you're crafting. Only what your Storage has there counts and is used up; if
  it's too little, it says where you have more.
- **You have here**: the qualities and amounts at that place. Click one to use it, see what would be
  left, and **Subtract materials** (with Undo) when you've crafted. Where quality doesn't matter, it uses
  the lowest that's enough.
- Slots where the game asks for a **minimum quality** say so, and refuse anything lower.
- **Result**: the finished item's stats against a standard one, as a value or a %, on a bar
  from worst to best materials, then the item's **other stats** (damage, ranges, fire modes,
  magazine, regeneration, cooldown, damage reduction …) at their standard values. Items that quality
  doesn't change, like attachments and magazines, show their **base stats**.
- **Where to get it**: how each material is gathered, the richest places on the harvestable map,
  the refineries with the best yield bonus, and the chance a rock is as good as your quality.

#### The craft list

**Add to craft list** is on every blueprint. The **Craft list** button opens the list:

- **How many** of each to make, and the lowest **quality** you want where it changes the item.
- Under each: where it's ready to make, what to bring from where, or what it's short of. The top of the list
  gets its materials first, so nothing is counted twice.
- **What it takes**: each material for the whole list, what you have and what you're short of. If you track
  Wikelo trades that need the same materials, they can be counted too, after the crafts.
- **Where to get what's short**: the richest places on the map and the best refineries for it.
- **Craft it** opens the craft view where the materials are. **Subtract materials** takes the ones you made off
  the list too, and **Undo** puts both back.

#### How quality is worked out

The maths follows the game, checked with test crafts: a material's quality counts as its quality
band's value, each slot scales its stats in a straight line, and slots that move the same stat
add up. Refining keeps quality. The quality you type is remembered for each material.

### Keybinds

The **Keybinds** pill shows your control bindings: the game's defaults with your `actionmaps.xml`
over them, in the game's own words. Search them, filter by device or group, and see a keyboard
with its Shift / Ctrl / Alt layers. **Checks** lists any input that does two things because of a
change you made, the actions Star-Panel presses that have no keyboard key, and bindings left on a
joystick number the game lists no device for.

Each joystick has its own tab. **LIVE** (Linux and Windows) lights what you press on your sticks,
throttles and button boxes (never the keyboard) and lists what it does.

**A picture of your stick.** Under a stick's tab, pick one of the maker pictures (below), or
**Choose a file…** to use another picture in [Joystick Diagrams](https://github.com/Rexeh/joystick-diagrams)'
`.svg` format (or drop the file on the window). Star-Panel keeps a copy for that stick (by its USB
ids) and fills the picture's boxes with your bindings.

**Stick pictures (optional download).** Under a stick with no picture yet, **Download stick
pictures** fetches about 100 pictures (VIRPIL, VKB, Thrustmaster, WinWing, Logitech and Saitek,
Turtle Beach), made from the makers' own button maps and manuals with a box beside every control.
They aren't in the main download: about 11 MB, fetched only when you click, signed, and kept only if
the signature is right and every picture loads. When newer ones are out the button says **Update
stick pictures**. They go into the `stick-templates/` folder below; a picture of your own with the
same name is left as it is.

**Pictures already on your PC.** Files in a `stick-templates/<maker>/` folder inside Star-Panel's settings
folder are listed under a stick that has no picture yet: that maker's (by USB ids) first, best match
first, one click to use. For a product that is always the same device (a Thrustmaster Warthog, a
Logitech Extreme 3D Pro, a Turtle Beach VelocityOne) the right one is picked on its own; a VIRPIL,
VKB or WinWing base takes many grips, so for those you pick. Remove a picture and it isn't picked
for that stick again.

**Correcting the diagram.** A file's numbering can differ from your stick (a left-hand grip, or
buttons renumbered in the maker's software). To fix it:

1. Click **Correct the boxes** under the picture (it turns LIVE on).
2. Click the box that's wrong: it turns orange.
3. Press the control on your stick that belongs in that box. The box takes it, and the box that
   showed that control before takes the old one, so nothing shows twice.
4. Or the other way round: press a control first, then click the box where it really is.
5. While you correct, each box shows the number it stands for (green when corrected).
6. Click **Done correcting**. Corrections are kept for that stick; **Reset** goes back to the
   file's own numbering.

Do a hat's four directions and its press as separate boxes, and a two-stage trigger as a half
press and a full press. For an axis box, move the axis well over instead of pressing. A left-hand
Constellation ALPHA starts with the corrections a real one needs already filled in.

**Boxes with no number yet.** Some makers (VKB) number buttons by the profile loaded in their own
software, so a picture made from their sheets starts with every box reading "no number yet".
Number them the same way: **Correct the boxes**, click a box, press its control. Where the sheet
has a number column, the number you gave the box is printed there.

### Wikelo

A checklist for each of Wikelo's trades, so you have everything before you go. The **Wikelo** pill
opens it.

![A Wikelo checklist](docs/images/wikelo.png)

- Pick from 76 trades: ships and vehicles, armor, weapons, favors and parts. Each shows what its
  contract is called in game, what you get, and what Wikelo wants.
- A **picture of the reward** (armour front and back; click it to see it full size) beside what
  **Wikelo says** about the trade, in his own words from the game.
- Every tracked trade keeps **its own count**, so the same item is never counted for two trades.
- **Use** moves a material from your Storage to that trade; stop tracking and it goes back.
- **All trades** lists everything you still have to find.
- **Turned in** clears a finished trade from the list.

The trades come from the game's files. One being listed doesn't mean Wikelo offers it right now.

### OpenDeck plugin

Drawn status keys and ship-function keys for [OpenDeck](https://github.com/nekename/OpenDeck)
(Stream Deck and compatible decks). Function keys press **your own game bindings** and light up
with the ship's real state: gear, VTOL, lights, doors, locks, master mode and more.

![Function keys in the five deck styles](docs/images/deck-keys-buttons.png)

Eight grouped actions cover everything:

| Action | What it does |
|---|---|
| **Ship function** | About 130 functions: power, flight, targeting, weapons, shields, missiles, bombs, countermeasures, mining, salvage, tractor beam, turret, ground vehicles, and accept / reject for invites and shared missions |
| **On-foot function** | mobiGlas, map, inventory, flashlight, helmet, weapons, stances, quick-select, accept / reject… |
| **Ship status** | Fuel, warning lights (RADR, MISL, HIT, PWR, COOL…) |
| **Character** | Health, oxygen, food, water, body temperature, outside temperature, radiation, air |
| **Game info** | Threat, quantum, contract, location (blinks when you enter or leave armistice or your crime stat changes), wallet |
| **Connection** | Link, network, performance graphs and gauges |
| **Auto profile** | Switches pages for what you're doing (see below) |
| **Profile switch** | Jumps to one of your pages |

Five **deck styles** (Industrial, Cockpit steel, Glass HUD, Retro CRT, Modern) apply to all keys at
once from **Options > Deck**. Any single key can keep its own style. All five show the same real
hardware, each in its own light: amber in a hazard frame, full colour in bolted steel, holograms on
glass, green phosphor, or a plain dark face. Ship functions are fighter-jet parts, ground vehicles
tank and anti-air kit, and on-foot keys infantry kit.

Levels are gauges (needles on Modern, rings on Glass HUD and Retro CRT, bars on Industrial and
Cockpit steel) and warnings are lit tiles. A key's name is green when its function is on,
yellow while something moves or needs attention, and red when it's off or critical. Keys that only
send a press have a plain name, and a dimmed key means the game isn't reporting it.

![The Modern deck style](docs/images/deck-style-modern.png)

![Status keys in the five deck styles](docs/images/deck-keys-info.png)

Targeting, weapons, missile and bomb keys (cycle hostiles, nearest hostile, reticle lock, pinned
targets, PIP modes, convergence, EMP and QED presets, missile and guns modes, bomb aim and range):

![Targeting, weapons and missile keys in the five styles](docs/images/deck-keys-combat.png)

PIP and gunnery toggles light up from the game's live state. Food, water, hydrogen and quantum
keys **blink** at 15 % or less, like the window.

Function keys the game leaves without a keyboard key show **UNBOUND** until you bind one in the
game's Controls. New bindings are picked up by themselves.

### Dials and touch strip (Stream Deck + and + XL)

Two dial actions for decks with dials:

- **Ship dial**: each click taps your own game key once (power distribution, mining laser power,
  beam spacing, salvage modifiers, speed limiter, acceleration limit, weapon group, missile type,
  decoy burst, armed missiles, hostiles, friendlies, sub-targets, ship screens, turret, walking
  speed, zeroing…), and pressing the dial sends a second key. Where the game uses the mouse wheel, a
  click sends one wheel step. Fast spins are capped, so the game never keeps turning after you stop.
  The game ships "previous target" without a key: until you bind one, a left turn steps through
  attackers (or the next sub-target), and the strip says so.
- **Readout dial**: live values on the touch strip, sending nothing to the game: fuel with the time
  left, flight and G-force, defence (shields as a ring of faces, decoys, noise), hull and guns, all
  ten warning lights, vitals, health and needs, your surroundings, place and law, contract, wallet,
  connection, and **travel**, which follows what you're doing: quantum travel (ETA, destination, spool), landing assist (radar
  altitude, sink rate against a safe rate, gear) when you're low, speed otherwise.

The strip is drawn in the lettering and colours of the deck style, blinks red at low levels or when you sink too fast, and
shows **TAKING HITS**, **MISSILE** or **LOCKED ON** over the dials they concern. Values the game
doesn't report (power pips, laser power, the speed limit) are never guessed: the strip shows the function and your
last step.

![Touch strip presets](docs/images/strip-presets.png)

![Travel, landing and combat warnings on the strip](docs/images/strip-travel-landing-combat.png)

### Voice control

Say a command and Star-Panel presses your own key for it, or asks the game to do it
([Game actions](#game-actions-50)): "computer, lower landing gear". **Options > Voice
control** in the window has everything:

- **169 commands** in eleven groups (power, flight, targets, weapons, mining, on foot, emotes…). About
  thirty, such as *engage quantum*, *refuel mode*, the turrets and the emotes, have no key by default and
  need [game actions](#game-actions-50). Change what you
  say, add your own, or switch off what you don't want.
- **Two ways to talk:** a wake word ("computer", or one you pick), or hold a Talk key: in the window, or
  the **Voice control** key on your deck. The microphone is open only while it listens or you hold Talk.
- **One command, one key press.** Nothing is pressed until you tick *Press my keys in the game*, when the
  game says it's already so (gear down, engines on), or when the command belongs on foot and you're in a
  seat. Risky ones, like power off or jettison cargo, ask you to confirm.
- **Training:** if it misunderstands you, say a phrase three times and it learns how you say it.

It needs a speech engine, [Vosk](https://alphacephei.com/vosk) (49 MB on Linux, 57 MB on Windows), which
the Linux installer or the Voice page downloads if you want it. It runs on your computer: no sound is saved or sent anywhere.

On Windows it presses keys only while Star Citizen is the window in front. On a Wayland desktop on Linux
Star-Panel can't always tell which window is in front, so switch key pressing off when you leave the game.

### Ready-made deck pages and automatic switching

**Options > Deck** (with OpenDeck closed) builds ready-made pages: **Startup, Flight, Combat,
Missiles, Mining, Salvage, Turret, On foot and Ground**, laid out for 15-key, 32-key, Stream Deck +
(8 keys, 4 dials) and + XL (36 keys, 6 dials) decks, dials included. With two decks, pick which
ones to build on; pages get the same names on every deck so they switch together. It
can also set the **Auto profile** rules that switch between them: a startup page when you sit in a
cold ship, flight after takeoff (also from a station pad), combat when you're shot at, missiles
when you switch to missile mode, on foot when you get up. It never
changes your existing pages, and your old rules are saved as a `.bak` file.

![The 32-key page layouts](docs/images/deck-pages-32key.png)

![The Stream Deck + XL pages with their dials](docs/images/deck-pages-plusxl.png)

---

## Install

**Before you install: what Star-Panel does, its limits, and your data.**

- **What it does:** shows what your game reports (ship, flight, contracts, power, shields,
  session earnings) in its own window, on a Stream Deck through OpenDeck, and optionally on a
  phone or tablet; reads your keybindings; and, only when you press a key, say a command or tap a
  button, asks the game to do that action. It never does anything in the game by itself.
- **Its limits:** it shows only what the game's telemetry and log files tell it, so a figure can be
  missing or late. Game actions need Game Telemetry Actions turned on in the
  game. It doesn't change game files; the one game file it writes is your own bindings file
  (`actionmaps.xml`), and only when you restore a backup with the game closed.
- **Your data:** game data stays on your PC. It goes to a phone or tablet only if you turn that on
  and pair them, and to a second PC only if you set one up, and then only on your own network.
  Star-Panel has no account, adverts or tracking. The few files it downloads, and when, are
  listed in the [privacy section](https://narack1735.github.io/Star-Panel/code-signing.html#privacy).
- **Support and privacy contact:** [open an issue on GitHub](https://github.com/Narack1735/Star-Panel/issues),
  for help, a bug, or a question about your data.

**Linux:** unpack `star-panel-linux-x86_64.tar.gz` and run `./install.sh` inside it (no root
needed). It installs the program, a menu entry, a `star-panel` command, and the OpenDeck plugin
if OpenDeck has been run once. `./uninstall.sh` removes it (your settings and sessions stay).
Runs on Ubuntu 24.04 and newer (and other distributions with glibc 2.39 or newer); the
installer checks. The harvestable map window also needs WebKitGTK 4.1
(`sudo apt install libwebkit2gtk-4.1-0`; without it the map opens in your browser). On older
systems, [build from source](#building-from-source).

**Windows:** unpack `star-panel-windows.zip` and double-click `star-panel.exe`.

> **"Windows protected your PC"?** Star-Panel isn't code-signed yet, so Windows SmartScreen
> warns about any new program from the internet. Click **More info**, then **Run anyway**.
> You only need to do this once. To skip the warning altogether, right-click the zip *before*
> unpacking it, choose **Properties**, tick **Unblock** at the bottom and click **OK**.
> The full source is on GitHub if you'd like to check or build it yourself.

To remove it on Windows, delete the unpacked folder, then (if you want nothing left):

- your settings in `%APPDATA%\star-panel`, and sessions, cache and downloads in `%LOCALAPPDATA%\star-panel`,
- the OpenDeck plugin in `%APPDATA%\opendeck\plugins\com.scforge.netmon.sdPlugin`,
- a setting from Star-Panel 1.4.0 and before, if it's there: `reg delete HKCU\Environment /v GRPC_CLIENT_SERVER_ENABLED /f`

**OpenDeck plugin:** start OpenDeck once, then open **Options > Deck** in Star-Panel and click
**Install plugin**. (On Linux, `./install.sh` does this for you.)

**Turning on the game's telemetry.**

**The game** has its own switches, at the bottom of **Options > Comms, FOIP, VR
& Head Tracking** (CIG documents the same as `server.game.telemetry.*` lines in `user.cfg`):

- **Game Telemetry**: turn it on.
- **Game Telemetry Debug Info**: turn it on for the Server and performance panel and the deck's
  performance keys (ping, server and frame rates). Everything else works without it.
- **Game Telemetry Passphrase**: nothing to do. The game saves it in your profile, and Star-Panel
  reads it from there, as CIG's own Stream Deck plugin does. To use another one, paste it into
  Star-Panel's **Telemetry check** (below); it's kept on your PC and only sent to the game.

Star-Panel changes nothing on your PC for this. (Up to 1.4.0 it could set `GRPC_CLIENT_SERVER_ENABLED=true`
for games before 5.0. The game doesn't need it any more, and it does no harm if it's still there.)

Star-Panel needs **Game Telemetry Actions** only for [game actions](#game-actions-50), and **Local
Services Access** can stay on **Local Only**.

<a id="game-actions-50"></a>**Game actions.** The game can do many of its actions itself when a tool asks
(CIG's `TriggerGameAction`): power, gear, VTOL, lights, doors, flight assists, weapons and more, about 190
in the current build. Tick **Use the game's own actions for deck keys and voice** in the **Telemetry check**, and
turn on **Game Telemetry Actions** in the game (Options > FOIP, at the bottom). Then a deck key or voice
command whose action the game offers asks the game instead of pressing a key:

- it works with no key bound, without the game window in front, and from another PC;
- voice commands like "gear up" or "engines on" use the game's own *set* actions (retract the gear,
  thrusters on), so they work even when the game doesn't say how things are now;
- a held deck key holds the action as long (where the game lets it be held, up to 10 seconds).

Everything the game doesn't offer (on-foot keys, turrets, targeting, views, dials) is still a key
press, and so is an action the game doesn't take. Nothing is ever done by itself: only what you press or
say. The **Telemetry check** shows how many actions the game offers.

**Star-Panel on another PC** (a laptop or a second screen beside the game PC): set **Local Services
Access** to **External** on the game PC, then type the game PC's network address (such as
`192.168.1.20`) in Star-Panel's **Telemetry check > Game PC**, and paste the game PC's passphrase. If you
gave the game another port (`grpc.client.server.port`), add it: `192.168.1.20:2950`, or `127.0.0.1:2950`
for this PC. Only do this
on a network you trust: with External, any PC on it can read the game and trigger its actions, and
the passphrase isn't encrypted on the way. From another PC Star-Panel can't read the game's log, so
contract pay and blueprints won't show up there.

**Main menu and loading:** the top bar says when the game is in its main menu or loading.
Time there, or with a menu open, isn't counted in the session's aUEC per hour.

**No telemetry?** Click the status in the top bar (**Telemetry off** or **Game not running**) for the
**Telemetry check**: it shows each step from the setting to the game and what to do about the one that's
missing. The usual cause is **Game Telemetry** being off in the game's options.

Restart OpenDeck after installing the plugin, and look for the
**Star-Panel** category.

> Auto profile and Profile switch need OpenDeck, because Elgato's Stream Deck app only lets a
> plugin switch to profiles bundled with it. All other keys work in both.

---

## Setting up Auto profile by hand

1. Make one OpenDeck page per situation (for example Startup, Flight, Combat) and place your keys.
2. Put the **Auto profile** key on any page and open its settings.
3. Add rules with **Add rule**. They're checked **top to bottom** and the first match wins:

   | # | When | Page | Why here |
   |---|---|---|---|
   | 1 | Missile mode | Missiles | Chosen on purpose, so it wins over combat |
   | 2 | In combat | Combat | A fight wins over everything below |
   | 3 | In a mining turret | Mining | MOLE |
   | 4 | In a salvage turret or seat | Salvage | MOTH turrets; Reclaimer beam seats and co-pilot (claw) |
   | 5 | In a turret | Turret | |
   | 6 | Ground vehicle | Ground | |
   | 7 | On foot | On foot | |
   | 8 | Ship powered off | Startup | Sitting down in a cold ship |
   | 9 | Taking off | Flight | Leaving the pad |
   | 10 | Landed | Startup | Back on the pad |
   | 11 | Pilot seat + role *Mining* | Mining | Prospector, ROC, Golem (a MOLE's pilot has no laser: Flight) |
   | 12 | Pilot seat + role *Salvage* | Salvage | Vulture, Fortune, MOTH (a Reclaimer's pilot: Flight) |
   | 13 | Pilot seat | Flight | Everything else in the pilot seat |

How it behaves:

- It switches only when your situation changes and has held for a second. A page you pick by
  hand stays until your situation changes again.
- With **several decks**, each one goes down the rules on its own and takes the first match whose
  page it has. Their pages can have different names: add a rule for each deck's page. A page you
  pick by hand holds only that deck, and a deck you plug in later joins in by itself.
- A deck without the page you chose for *no telemetry* goes to its Default page.
- Use Star-Panel's **Profile switch** key rather than other plugins' profile keys, because
  OpenDeck lets only one plugin switch pages at a time.
- **In combat** turns on with RADR / MISL / HIT warnings, shields or hull dropping, or your own
  guns firing, and stays on for 60 s after the last sign. The game's own "combat" operator mode
  isn't a sign: the game is in it for all ordinary flying with guns selected. It's the **Guns mode**
  state, for a page of its own. Neither are shields that go down because you chose quantum mode (NAV).
- Press the Auto profile key to pause or resume switching.
- After you pick the same page by hand three times in the same situation, the key shows
  **rule idea**: one click in its settings adds that rule.

---

## Notes

- Key presses go to the focused window, like a real keyboard: keep the game focused (game actions
  don't need it: [Game actions](#game-actions-50)).
- Your rebinds are read from the game's `actionmaps.xml` automatically. Defaults are built in.
- After a game patch the window says so, and names can be rebuilt with **Rebuild names**.
- **Updates:** the version button in the window's top bar lights up when something newer is out. To
  know, Star-Panel reads one small file from this GitHub project at start, at most every 6 hours.
  Nothing about you is sent, and nothing is installed without your click.
  - **Update** (a new Star-Panel): shows what's new, with a link to the download page.
  - **Data update** (a game patch, same Star-Panel): one click fetches the new blueprints,
    missions, names, resources and map data, about half a MB. The file is signed, and only used if the
    signature is right and everything in it loads. It's used after a restart of Star-Panel
    (and of OpenDeck, for the deck keys). **Go back to the previous data** undoes it.
  - **Stick pictures** (on the Keybinds page): only when you click **Download stick pictures**.
  - **Update plugin**: appears if the OpenDeck plugin is older than the window. Close OpenDeck,
    click it, and start OpenDeck again. Placed keys and their settings stay as they are.

**Linux**

- Key presses use a virtual keyboard on `/dev/uinput`. If your user can't write to it,
  `./install.sh` prints the one udev-rule command that allows it.
- The map window needs WebKitGTK 4.1 (`libwebkit2gtk-4.1-0`, already on most desktops).
  Without it, the map opens in your browser.
- Sounds play with PipeWire's `pw-play` (or `aplay`).
- Files: settings in `~/.config/star-panel`, sessions in `~/.local/share/star-panel/sessions`,
  cache in `~/.cache/star-panel`.

**Windows**

- If you run Star Citizen as administrator, run OpenDeck as administrator too, or Windows
  blocks the key presses.
- The program isn't code-signed yet, so SmartScreen warns the first time (see
  [Install](#install) for how to get past it).
- The map uses WebView2 (part of Windows 11, and of Windows 10 with Edge). Without it the map
  opens in your browser. Keep `WebView2Loader.dll` beside `star-panel.exe`: the program needs it to start.
- Files: settings in `%APPDATA%\star-panel`, sessions and cache in `%LOCALAPPDATA%\star-panel`.
- If something goes wrong, Star-Panel says so and writes it to `%LOCALAPPDATA%\star-panel\logs`
  (`crash.log`, and `map.log` for the map). Please send those with a report.

---

## Building from source

```bash
git clone https://github.com/Narack1735/Star-Panel.git
```

You need stable Rust. `protoc` isn't needed. On Linux, building the map window also needs
`libwebkit2gtk-4.1-dev`.

```bash
cargo build --release
cargo test --release
```

| Script | What it does |
|---|---|
| `tools/install_opendeck.sh` | Install the plugin into OpenDeck (Linux) |
| `tools/package_linux.sh` | Build `dist/star-panel-linux-x86_64.tar.gz` in the Ubuntu 24.04 builder (needs podman) |
| `tools/build_linux_compat.sh` | Build the Linux binaries in the Ubuntu 24.04 builder (`target/compat/`) |
| `tools/package_windows.sh` | Cross-compile `dist/star-panel-windows.zip` (needs `rustup target add x86_64-pc-windows-gnu` and mingw-w64) |
| `tools/make_key_pictures.sh` | Render the deck's key pictures in every style (needs Blender) |
| `tools/package_data.py` | Sign the game data as a pack for data updates (needs the maker's key) |
| `tools/set_version.py` | Set the version number and "what's new" line the next build announces |
| `tools/build_map.py` | Put the map's data (`data/map-data.json`) into the map page (`map/`), which is built into the program |
| `tools/gen_blueprints.py` | Regenerate the blueprint catalog from a game-data export |
| `tools/gen_missions.py` | Regenerate the missions that reward blueprints (briefs, rewards, enemies, unlocks) |
| `tools/gen_items.py` | Regenerate what each craftable item is (size, grade, class, type, description, stats) |
| `tools/gen_wikelo.py` | Regenerate Wikelo's trades and what he says about each |
| `tools/extract_craft_items.py`, `tools/extract_wikelo_rewards.py` | Export craftable items and Wikelo's rewards from the game with [StarBreaker](https://github.com/diogotr7/StarBreaker) 0.4.0 or newer |
| `tools/render_wikelo_rewards.py` | Render the exports' pictures with Blender and StarBreaker's add-on (`--app` puts them in `data/`) |
| `tools/check_telemetry_schema.py` | Compare a new game build's telemetry schema with Star-Panel's |

---

## Code signing policy

Star-Panel for Windows **isn't code-signed yet**. How releases are built and approved, who does it, and
everything the program sends or downloads is in the
[code signing policy](https://narack1735.github.io/Star-Panel/code-signing.html).

---

## Credits

- **Voice control:** [Vosk](https://alphacephei.com/vosk) speech engine and English models by Alpha Cephei,
  Apache Licence 2.0 (downloaded separately, not part of the packages).
- **Reading screenshots:** [ocrs](https://github.com/robertknight/ocrs) by Robert Knight, MIT / Apache
  Licence 2.0. Its models (downloaded separately) are trained on Google's
  [HierText](https://github.com/google-research-datasets/hiertext), CC BY-SA 4.0.
- **Voice callouts:** [Piper](https://github.com/rhasspy/piper) text-to-speech, in four voices:
  "Alba" (en_GB-alba-medium), trained on a [University of Edinburgh dataset](https://datashare.ed.ac.uk/handle/10283/3270),
  licensed CC BY 4.0; "LJSpeech" (en_US-ljspeech-medium, the public-domain
  [LJ Speech dataset](https://keithito.com/LJ-Speech-Dataset/)); "John" (en_US-john-medium, public-domain
  [LibriVox](https://librivox.org) recordings) and "Bryce" (en_US-bryce-medium), both by
  [Bryce Beattie](https://brycebeattie.com/files/tts/) and released into the public domain. Each voice's
  model card is in `data/voice/<voice>/MODEL_CARD.txt`.
- **Key lettering:** made from the Ubuntu fonts by Canonical (Ubuntu Font Licence 1.0) and DejaVu
  Sans; details in `data/fonts`.
- **Ship pictures:** renders by Star-Destroyer at [scorg.tools](https://scorg.tools), used with
  permission.
- **Item and reward pictures:** rendered from the game's models, exported with
  [StarBreaker](https://github.com/diogotr7/StarBreaker) and its Blender add-on.
- **Prices:** [UEX Corp](https://uexcorp.space), community-reported averages, fetched at most
  once an hour.
- **Refinery data and engine:** research and development by
  [Narack1735](https://github.com/Narack1735) (data as of 2026-11-17, every constant checked
  against 1,331 in-game observations).

**Star-Panel is unofficial and independent. It is neither endorsed nor supported by Roberts Space
Industries or Cloud Imperium Games.** Star Citizen® is a registered trademark of Cloud Imperium
Rights LLC.

---

## Licence

Copyright © 2026 Narack1735.

Star-Panel's source code is free software under the **GNU General Public License, version 3**
([LICENSE](LICENSE)). You may use, study, change and share it; if you share a changed version,
it must also be under GPL-3.0 with its source available. It comes with no warranty.

The licence covers Star-Panel's own code and files. These keep their own terms:

- Star Citizen names, game data and trademarks belong to Cloud Imperium Games. So do the planet
  textures and station models on the map, the turret and ATLS pictures, and the item and Wikelo
  reward pictures, which are made from game files.
- Ship pictures by Star-Destroyer (scorg.tools) are used with permission and aren't covered by
  the GPL.
- Joystick, throttle, pedal and panel pictures are the artwork of their makers (VIRPIL, VKB,
  Thrustmaster, Logitech/Saitek, WINCTRL/WinWing, Turtle Beach and others) and remain their
  property, as do the button maps, manuals and photos they come from. That includes pictures
  imported from Joystick Diagrams and the optional stick-pictures download, which is made from the
  makers' own maps and manuals. They aren't covered by the GPL and aren't part of Star-Panel's
  program download.
- The "Alba" voice is CC BY 4.0; the LJSpeech, John and Bryce voices are public domain (see [Credits](#credits)).
- UEX Corp prices are their data, fetched from their service.
