# Tobal 2 native port

## Start a game

Select **Game data → Main game → Tobal 2**. Convert your SLPM-86033
disc locally, then choose Play. Keep the CUE and BIN together. The build
was tested with the English v1.01b patch. It reads the original models,
motion banks, palettes and scenery from the converted files. The desktop,
browser and Android hosts share the Rust simulation and renderer.

Convert older packs again for the roster catalog, battle models, move
banks, arenas and title demos. The current pack has 200 battle entries.
**Game data → Unlock All Characters** starts on. Switch it off to play with
the ten starters and your earned roster. The switch changes availability,
leaving earned unlocks intact. Quest heroes are the ten starters in either
case. [Cross-fight](https://github.com/openkumite/ok_crossfight_pak_builder/blob/main/docs/crossover.md#tobal-2) also reads this pack.

## Multiplayer

These are OpenKumite extensions to the PS1 modes. Use **Multiplayer** on the title
screen. Up and Down select a row, Left and Right change its value. Select **Play**
and press Start. Use the usual local assignments for P1 and P2. Assign extra
controllers to P3 and P4. Each online device controls one seat using its first pad.

| Mode | Players | Rules |
| --- | --- | --- |
| Free for all | 2–4 | Target the nearest survivor. Last fighter standing wins. |
| 2 vs 2 | 4 | P1 and P3 face P2 and P4. Teammates cannot hit each other. |
| Quest | 2–4 | Explore together. All heroes enter each encounter against one CPU opponent. |

Free-for-all and team battles run for one round. At 90 seconds, remaining
team HP decides the result. Equal top scores draw. In fighter select, Left
and Right move by one, Up and Down jump ten. High switches outfits when
available. Middle or Start confirms, Guard cancels. P1 advances the result.

### Online rooms

1. Use the same build, game pack, mode, player count, five digits and Matchbox
   server on every device. Run `matchbox_server 127.0.0.1:3536` for testing
   on one computer. Other devices need a reachable server. An HTTPS browser
   needs a secure WebSocket endpoint.
2. Choose **Host** on one device and **Join** on the others. In the room row,
   Left and Right select a digit. Middle increments it and High decrements it.
   Select **Signal** to edit the server with a keyboard, or pass `--signal URL`
   on desktop. Enter finishes editing.
3. Choose **Play**. Host is P1, guests take seats in connection order. Wait for
   all seats. The host supplies the arena, roster and any Quest checkpoint.
   Each step waits for confirmed pads with a five-frame input lead. A disconnect
   ends the session. Rejoin in the same order when loading the same heroes.

### Co-op saves

Choose **Continue or Start** to resume a party of that size, or **New Game**
to replace that party's campaign after confirming heroes. One player can
trigger travel, stairs or combat for the group. Pickups go to the player who
collects them. Each hero walks, jumps, strikes and opens doors as in solo
Quest, seen from a camera that shows all of them. Open individual inventories
with Low or Start. Back saves and leaves. All heroes share one map of a floor, with an arrow in the
color of each. The prologue and the movies of the story are shown to a party on
one device. In an online room they are left out, as the others would wait too long. Each hero has their
own HP, items, gold, equipment, learned skills and capture record. Only the
hero who lands a successful capture earns that creature. P1's hero determines
the Mine 1 mirror opponent. The party shares cleared rooms and dungeon keys.

Local saves use `openkumite_pak_tobal2-party_local_N`, online campaigns use
`openkumite_pak_tobal2-party_host_N` on the host, with N equal to the party size.
Saves from before the game pak are read until the first new one.
They are separate from solo Quest. Online guests do not import the host's
progress. The game checkpoints before an encounter and after its result.
Restarting a session resumes exploration or retries a pending encounter.

## Play modes

Use Up or Down on the title screen, then press Start or an attack button.

- **Tournament** has 13 fights, including the player's character in a
  different costume. The last three opponents are Mufu, Nork and Udan.
  Win the required number of rounds and press Start to advance. A draw
  repeats the round. Losing a match and choosing to retry counts as a
  continue. An older ten-fighter pack lacks the bosses and cannot earn
  Tournament rewards.
- **VS** lets two players choose simultaneously. Each player confirms
  independently. Back cancels a locked choice. Play through the set and
  press Start to return to character select.
- **Quest** saves a single expedition. Pick New Game and choose a starter
  or select Continue to resume. Back while walking saves and returns to the Quest menu.
- **Training** lets player one choose both fighters. Health refills and
  the clock stays off. Watch the motion number, frame, damage and combo
  count. Pause with Start. Use Left or Right to choose what the opponent does: Stand, Guard, CPU,
  Player 2, Crouch, 1 Hit (guards after a hit), Jump, High, Middle or Low. The names are those of the original. How
  often it jumps and strikes is ours. Press the first attack button while paused to reset.
- **Options** includes game setup, the last saved VS round, the monster
  list and Training opponent. Left or Right changes a setting. Defaults
  are Normal, two winning rounds, 60 seconds, recovery off and stereo.
  The timer choices are 15, 30, 40, 60, 99 seconds and unlimited.
  With recovery both go on with what they have left plus 10–50 percent, from set to set, and
  the winner into the next match too. With recovery off both sides start each set at full health.

- **Controller** in Options says what the four buttons and R1 of each player do in fights, on the walk of a Quest and in
  multiplayer. In menus they stay as they are. **Screen Adjust** moves the picture as far as the original does.
  **Memory Card** keeps a copy of the whole progress and gives it back. The game still saves by itself.
- **Multiplayer** opens local and online party setup. See [Multiplayer](#multiplayer).

The starting roster in selection order is **Chuji, Epon, Oliems, Hom, Fei,
Mary, Ill, Gren, Doctor V and Chaco**. Left and Right scroll the portraits.
Up or Down switches between the two costumes. When both sides choose the same
fighter, the second to confirm gets the costume that is left. Confirm with Start or any
attack. On the title and select screens, Back or the guard button goes back
one step. Back on the title returns to Game data.

During a fight, Start skips what comes before a set (there is none in Quest), pauses or resumes. Escape or Back leaves the match, in Quest when it is paused. M toggles sound on a keyboard.

| Action | Player 1 | Player 2 |
| --- | --- | --- |
| Approach, retreat and sidestep, also diagonally | W A S D | Arrow keys |
| Dash; hold the second tap to run | Tap twice | Tap twice |
| Mid, high and low attack | F, G, V | Numpad 4, 5, 1 |
| Guard | B | Numpad 2 |
| Jump | H or L | Backslash or Numpad 6 |
| Start | Enter or Space | Right Shift or Numpad Enter |

The game uses OpenKumite's controller assignments. The four attack buttons
map to mid, high, low and guard in that order. Hold down while guarding to
block low. Guard plus high or low selects another opener. With forward or back held as
well, guard plus an attack is another move for many fighters. Some of those
catch a strike in time: Epon, Fei and Chaco throw whoever strikes, Mary takes the blow and then
holds on, and Oliems leans out of a high one.

Timing decides more than one thing in a throw. Press guard and the middle attack in the right few
frames to get out of it; the fighter shouts as they begin. Against a throw straight from the front,
pressing many buttons works as well. In some throws, the same press by the one who throws leads to
another throw. Let go of guard and press it again early in a throw to take it back into the hold,
once per hold. Guard early in some strikes takes the strike back.
Guard also drops what was to follow a strike.

Tap forward twice, then press guard and the middle attack to throw without a grab. It only works on
someone who is badly placed, and few fighters have such throws. Mary has the most: eight for someone
on the ground, one from behind and one in the air. Epon has one for someone who crouches, and Ill
has two for someone on the ground. Guard plus mid
grabs one who stands, even behind a guard; with down, one who crouches. It also works
out of a run, with creatures, and in a fight of more than two. Keep Guard down to hold on: the hold lasts
until you let go of it. In a hold, mid throws, and forward or back with it picks
another throw. High and low strike. Doctor V can go on
striking with high and low, and more than 30 points of that daze. A direction pulls the other one along, for a
third kind of throw, and two taps back push the other one away.
One who is held gets away with two taps back, turns the throw around with Guard
and mid, or strikes with high or low. Guard just before such a strike lands stops
it (crouch for a low one), and pushing against a pull stops the pull. Two taps forward,
just as the other one gets away, catch it again. In Quest the
buttons with Guard are for what the hero has in the hand. Mid and high together, `1+2` on
the touch pad, are the fighter's spell. Every one of the ten has one. Tap a
direction once or twice and press an attack for a directional move. The single tap window lasts ten ticks
including the initial press. Some attacks accept a follow-up during the move. It can ask for a button alone, a direction
tapped once or twice before it, a direction or button that is held, or a press at the right moment without any in the 12 ticks before.

Jump is the engine's fifth button: `JUMP` on the touch pad and R1 on a controller, unless you have set it to
something else. The PS1 has it on L1. A tap jumps low and
holding it, or up, jumps high. A direction jumps that way, back two thirds as far as forward, and further
and higher out of a dash or a run. High, mid or low before the feet leave the ground, in the air, or just before the
ground each make another strike, and low ends a jump forward shortly before it lands. After a jump up or forward
one can act at once; after one back or to a side the landing is played to its end. Chuji can turn aside with Guard
just before leaving the ground.

The hero of a Quest jumps on the way too, with the pad as the camera sees it. Before a ledge between 1536 and 2560
high, Jump with the pad ahead climbs up instead; there are such ledges in eight places in the open. A hole that
leads down is too wide for a jump from standing, which ends in it, but not for one out of a run.

Hom has a switch: Down with Guard and Jump at once turns him off a second later, and he loses.

Hard blows to the head, or many of them, leave a fighter dizzy: it sways for two seconds or more and cannot guard.
Hammering any keys but the guard shortens that. Low blows to the same leg make it limp in the same way. Who hops
back all the time stumbles, with the word `BACK` below the name, and a blow right after a few hops makes one dizzy.
A throw of Mary and one that some bosses share leave the one who is thrown dizzy as well.

Some long throws of Fei, Mary, Ill, Chaco and a few creatures hurt all the way: each blow in them takes its own bit of
health, and the end of the throw takes the rest.

Hands are fists until a move opens them: to reach for a grab, in a fall and on the ground.

A spell is made of the caster's own health: 20 points, and one more each tick
while an attack button is held. It never takes the last point, and one who has
only that casts nothing. Each point does three of damage before the usual
modifiers. The light in the hand hits too, but not that of Hom,
and is lost when its caster is struck. The PS1 has the spell on mid with the analog stick pressed in, so only
analog controllers can do it there; the chord is ours.

| Fighter | Spell |
| --- | --- |
| Chuji, Epon, Doctor V, Chaco, Gren | Straight ahead |
| Oliems | Straight ahead and further, seen only when it flies |
| Hom | A beam that grows out of the hand while Hom stays in the move |
| Fei | A ball that comes down and leaps from the ground |
| Mary | In an arc, moved with forward and back, and bursts on the ground |
| Ill | A wave along the ground |

Creatures have the same, a bolt (Silver Wizard) and a breath (Wyvern). The computer
never casts the spells of the table: the pads that the disc has for it lack the button. The
breath is 32 lights that come out one after the other and slow down, and only the oldest
one hits. Balls
have a tail of 32 such lights, and one that bursts a ring of 16. The beam is a band of yellow
light that gets wider and narrower, with a glow that flickers where it begins. It hits at
its two ends in turn, and stays after that. The wave is a row of
transparent spikes, one more every 4 ticks, and the last one hits. The leaping ball is a dark one with
a small light in it and lightning around it, and throws up 8 lights where it leaps. What Oliems
throws is a red blade that spins (file 1087). The bolt is white and blue lightning,
another tree of it in each tick, and hits at its end once. It stays as long as its caster is in the
move, and then 32 ticks.

On desktop you can also open a current full gallery export or a match pack
directly, or a game pak. `--frames N --shot FILE.png` saves the picture after N frames.

```sh
openkumite --tobal2 /path/to/export
openkumite --tobal2 /path/to/export --frames 1 --shot title.png
openkumite tobal2.pak
```

## Title and character select

The [menu renderer](../game/src/art.rs) combines the logo
and portraits with geometry and textures from backdrops 635 and 636.
Separate texture memory keeps the portraits from overwriting the logo.
The native renderer draws the small English labels and the selection
cursor. Their typography, lighting and animation timing can differ from the
PS1 game. A screen darkens to black before the next one opens, as on the disc. Hidden fighter cards currently show numbers and names.

## Quest and hidden characters

**Reconvert your disc for the 3D rooms.** The converter reads 51 sets of
scene resources, including 88 floor layouts and a separate dialogue bank.
The native game uses a subset of these scenes. It reads the opening speech
separately on the English v1.01b disc. Previous Quest saves keep the hero,
dungeon, floor, HP, stones and earned unlocks. Since old grid positions
do not identify a location in a 3D room, the hero returns to the floor
entrance and individual encounter and pickup positions reset once.

### First expedition

1. Select **Quest → New Game** and choose a starter and costume. Press
   an attack to advance dialogue or Back to skip the opening.
2. Walk using the directional pad or WASD. The camera follows behind the hero: up walks ahead, down
   back, and left and right go around to that side. Tap up twice and hold it to run, and bend the run
   with left and right. It takes a moment to run down. Use the first attack (F) to talk to a villager
   or take a thing. You wake up in a room of the inn. Its door leads to the lobby, and the door there to
   town.
3. Walk into a door or passage to go through it, or press F near it. Tagaro has the shop,
   the inn, the temple, the elder's house, a warehouse, a gate in the west and one in the east, and
   Practice, the first dungeon.
4. Approaching an enemy starts a fight in the room. Look for the hole that leads down and step into
   it, or press F at it. Press Start after a battle to resume the expedition. As in
   the original, there is no way back up: the way out is behind the last opponent, who leaves a
   rock. Take it, and the door opens.
5. The story opens the other dungeons one after the other. Show the rock to the archaeologist in the
   west, who lets you into the ruins and then has the seal that the watchman in the east wants to
   see. Behind the mountains are the crossroads, the hidden village, the shrine and the mines. Five
   rocks open the castle. Behind its king is a room with a barrier, a low step, which brings the hero back to
   Tagaro. There the last cave has opened, which takes all levels away.
6. Some opponents leave purple stones. For a capture, throw one while
   Guard and High together (B and G), after you took it in the hand. It catches a monster that has a quarter of
   its life or less, even through its guard, and does nothing to others.
   Every throw costs a stone. In the Options
   monster list, F marks a fought opponent and C marks one you can play.
7. The priest in the temple, or in the chapel over the mines, saves the quest once you have heard what he says. A hero who loses a fight, starves or
   dies of poison sees GAME OVER and the title screen, and **Continue** goes on from the last save, or from
   the beginning. Unlocked opponents stay. Leaving the game costs nothing: Continue goes on where you were.

### Inventory and progression

Press Escape, Back or SELECT to open the status panel, in a fight too: the hero stands still then, and the opponent
goes on, as in the original. Start pauses, and Escape, Back or SELECT leaves the Quest then. On the walk the hero
strikes, guards and casts spells as in a fight, but where there is something to take or one to talk to, Mid and High
do that. A party opens the panel with Start or Low (V). Use the directional pad
to select an entry, F to confirm and Guard (B) or Back to return.
The panel shows the selected fighter, limb levels and experience, the five
gem slots, food, gold and elapsed play time. During conversations, inventory
management, time advances while stamina and poison stay paused.
Saves made before this update count earlier walking and resting time only.

- **Item** holds up to eight items. Names, prices, amounts and effects are those of the disc's 117 items. A
  potion shows only its color until the hero drinks it, and the colors are other ones in every game. Food fills
  stamina, jellies also protect, heal or strengthen for a while, and rotten food poisons. Double makes the next
  item stronger.
- The hero has one thing in the hand, and carries it visibly. What was on the floor is there first, and Mid in the
  item list changes it for the chosen thing of the bag. With Guard held, High throws it, Mid eats, drinks or lights it,
  and Low puts it down, where nobody fights too. Each has its clip from the disc and is done in the middle of that; one
  who is struck before keeps the thing. Mid alone puts it in the bag, if there is nothing else to do. (The original does
  that, and the taking, with Guard and Circle, which is our guard.)
- Low (V) in the item list puts a thing on the floor. In the warehouse of Tagaro it
  stays, 32 things at most, and the priest remembers it too. In the village it stays until a saved quest is
  loaded, and elsewhere until the hero leaves. In a party each hero has their own things there.
- The things of a shop lie on its floor. The hero takes one and talks to the keeper, who names the price of all that is
  not paid yet; the corner shows it too. Until it is paid it cannot be used or mixed, and the door stays shut. Put back
  it costs nothing. What the hero puts down there the keeper buys for half its price, and has it for sale then. In
  Tagaro the keeper explains this, if there is nothing to pay.
- A shop has new things after the hero was in a dungeon or in another shop.
- **Rest** spends stamina to regenerate HP, one point every four ticks. Otherwise a point of HP comes back, and a bit
  of stamina goes, every 120 ticks, or every 240 with full HP, in fights too. Without stamina the hero loses HP every
  30 ticks. Poison stops the healing. After Caffeine the hero cannot rest.
- Below the two rows of the bag is a second page with the rocks, the seal and the keys. One can only look at them.
- **Equip** has five slots. Choose a slot and a gem in the bag: the two change places, and an empty place of the bag
  takes the gem off. Its plus shows once it is worn. Gems raise life
  and stamina by percents, or the levels of hands, feet, throws, all attacks or the defence. A cursed one stays
  until a White potion lifts the curse. An empty Life gem takes the life of a healthy hero and gives it
  back in need.
- To mix two things of the bag, press high on the first one and choose the second. Two potions become the one whose
  color is nearest to the sum of both. Two gems add up their plus, and the first one stays; stones only go with stones.
- Everything can be thrown.
  A potion works on the opponent it hits as on one who drinks it: it heals, hurts, poisons, puts to sleep, changes size or
  levels, and then the hero knows it. Food does one point of damage and falls down.
  A gem hurts nobody. The opponent wears it from then on, up to five of them, so a bad gem makes it weaker. An empty
  Life gem leaves a healthy opponent one point of life, but brings it back once. When it is beaten it leaves the
  gems, and the bad ones have become up to four better.
  Both hands lift the thing and throw it straight ahead. It flies in an arc, and dynamite goes off on whom it hits. What
  misses bounces off walls and the floor, does no harm any more and stays there. If it meets something on the floor
  before that, and the two mix, the one on the floor takes it up.
- In a dungeon the corner of the picture has a map, as in the original. It gets the tiles the hero comes near: walls are
  light blue, gates, doors and the hole down are red, and the arrow is the hero. Super shows the whole floor. The map is
  empty again after a game is left and continued. A party has none.
- Hyper takes the recovery from every strike. What works on the hero is written beside the name, as the original does:
  `X2` for Double, `MUTEKI` (no damage), `HYPER` with the time left, `TETSUJIN` (no guard helps) and `GUARD X2`.
- Opponents have the life and levels of the disc, and leave what they do on the disc: food, potions, gems, stones or
  Mol, the money. Some wear a gem of their own, which works for them and which they leave too. The heroes of a party share those. It lies where they fell, like what was thrown and missed, until the hero takes it with the Mid button or leaves
  the floor. Mol, keys and rocks need only a touch. What a boss leaves, and all loot of a party, goes into the bag at once. The three shops have six things from the disc's list each.
- The difference between the level of an attack and that of the defence scales the damage. A hit earns one point of
  experience for its part of the body, or four when it is the last, if the opponent is not five levels
  weaker. Throws train Grab. Guard learns from stopped blows of better opponents. A level takes ten points more than
  the one before, up to 150.

The route covers Practice, Pyramid, Desert Ship, Mine 1, Mini Mine,
Mine 2, Castle and Final Cave. Clearing Practice, Pyramid, Desert Ship
and Castle awards Chocobo, Mark, Dog and Mark 2 respectively. The mine
mirror depends on the hero. Rewards use native progress only.

### Comparison limits

The [Quest guide](https://gamefaqs.gamespot.com/ps/199026-tobal-2/faqs/4654)
and local PS1 captures informed the first inventory. Items, status, levels and damage now follow the disc's code.
Each dungeon has its map of the disc: an entrance, then floors that are made anew for every visit, and one or two last
floors. A new floor has four by four rooms. The original's rules choose them from the 25 rooms of the map, turn them
and join them, with ways that lead to every room and seven more. The script of the floor on the disc says who is there. Everybody
has a room of their own, the hole has one too, and the hero lands under the hole above. On many floors more opponents come,
once all are beaten or after every few; in the Desert Ship the hole itself comes only then. An opponent is a flame on
the map. The yellow ones stay, and their fight begins when the hero enters the room. The blue ones, which come later,
wander, chase the hero or flee by the original's rules, and fight whom they meet on the same tile. They wait while a
menu is open. One who comes later appears anywhere on the floor, also
in a room that is won, but not where someone still stands. Those who chase or
flee do not go into such a room either, and those who wander turn only at walls. The random numbers
are not those of the original.
The walls, the turns of the floor meshes and their three levels of detail are
those of the disc, and the hero cannot walk through a wall. A fight begins without a break: the opponent
stands where its flame was, and the hero goes on with his step. He faces the opponent once it is within 3072 units,
and until then he goes where he likes. When it is beaten he walks on, and 64 ticks later the fight is over. There is no
READY and no word on how it ended, unless the hero loses. When a fight begins, gates fall in the ways out of its
room, or on all open sides of a tile between two rooms, and rise again after it. Only
the closed room is drawn until then (0x8008bfb4). The map says which mesh they have. A
map that is not made anew has rules of its own on the disc (0x800911c0), and they are followed: which area closes
around the hero for the fight with whom, which gates fall then, and which are shut from the start and keep the way on, or
a rock, until the opponent before them is beaten.
The shapes that stop and carry the hero are those of the disc too: beds, houses,
counters and cut corners push a body away, a step of up to 512 units is climbed,
and grass, paths and platforms have their height. The same walls hold the
fighters in an encounter, and there is no ring to fall from.
All who live between the dungeons stand where the original puts them, with their own
bodies and words, and stop the hero. What they say follows the story, and the quest keeps how far
they have talked. All doors and passages are where the disc has them, lead to where its tables say,
and are shut, ask or open by the original's rules. A test walks through each of them, from every
door, and checks that the hero is never caught. The hero can jump down from what is high outside of
the dungeons, and steep rocks push him away on the way. How near a door is walked through is our
estimate, and one who still holds the direction does not go back at once. The names that a door shows are
ours too.

The camera and the walk of a single hero are the original's. The camera stands behind him, 4915
units back and 7800 up in the open and in houses, 6041 back and 1228 up in the dungeons, as the map
says, and comes an eighth of the way in each tick. The pad is seen from there, in fights too, except
that lower with the guard still crouches. Walls and gates between the camera and the room are left out, as
in the original. He walks and runs as far as the clips take him, turns by
no more than 16 of 4096 in a tick, and a run has three paces. A party walks in the same way, under a camera of
ours that shows all heroes.

A quest from before these maps goes on where it was. What the hero must have done to come so far
counts as done.

The flames in the palace, the elder's house and on the last floors, and the ring of sparks at the
end of those, are drawn as the original makes them. The houses have their doors, which the hero
opens with his hand and walks through as in the original; a shut one is a wall. Heroes of a party wait while it swings open. The Food gem has no effect that we found, and no opponent leaves one. A
throw does not fit a hero of another size well, and the original has nothing for that either: its scale changes the body, not the way of a motion. The button that mixes in the bag is ours. The route tests exercise the native progression
rules. They do not establish matching PS1 outcomes.

What an item does is said and heard as in the original: the words, the effects 62 to 72 and 159, the
window that opens for 128 ticks, red if it is about the opponent, and the next message after it. The
windows have the original's colors, frame and shadow, and texts its shading. The original takes its
letters from the console's BIOS, which is not on the disc, so those are ours, and so is
the help in the bag. The bag shows its things in two rows of four, turning
(0x800a49b8), and the gems in their slots turn too (0x800a5868).

### Other unlocks

Easy, Normal and Hard Tournament clears award Mufu, Nork and Udan
respectively. Separate rewards track no-continue clears, monster clears
and all ten starter endings at each difficulty. The native build records
clears. Whoever says yes at the barrier is drawn to its middle while the relic flies to the rock (0x8006b938).

### Movies

The pak has the 18 movies as they are on the disc, pictures and sound, and the game decodes them itself. They come where
the original has them (0x8007bcd4): the logo and the opening when the game starts, the flight to Tagaro after the
picture of a new Quest, one when an opponent leaves a rock, one at the barrier, one when the king and the last opponent
turn into something else, one after the last of them, and the ending of a fighter who won the tournament, before the
staff. START or SELECT ends a movie, and at the logo the opening too. MOVIE in Options shows them again: four from the
start, the others once they were seen. Movies are 4:3, so a wider screen has bars beside them. A pak made without them
goes on without them.

New fights use 256 HP per fighter, matching the starting fields of all
106 recordings. Older Quest saves scale once from 100 to 256. VS replays
retain their saved starting health.

VS automatically keeps the last completed round of up to 36,000 input
frames. Playback uses both players' recorded directions and buttons.
SLPM-86033 checks the incremented counters at 0x8006f134 and 0x80070aa8
against 101 for Tri Horn and Spike Shield. The 14 demo groups in ALLBIN
1108 contain 106 matches. Leave the title screen idle for ten seconds to
start the next recording. The game reads the stage, both outfits and
both players' inputs from your disc. Across the full rotation the decoder
reproduced all 156,656 input pairs. A test holds how far the native
simulation goes the same way in each of them, half a second on average; later
contacts, movement and winners still differ. Completed demonstrations count
toward Black Chocobo. Interrupting one returns to the title. The Green and Gray monster
features and their special rewards are still missing. The earned roster uses native play. The global switch does not import a PS1 save or award completion credit.

The save is `openkumite_pak_tobal2-progress` in the normal save directory
or browser storage. The [progress rules](../game/src/rules/quest.rs)
use the disc tables, the [Quest guide](https://gamefaqs.gamespot.com/ps/199026-tobal-2/faqs/4654),
the [monster list](https://gamefaqs.gamespot.com/ps/199026-tobal-2/faqs/4651)
and the [move guide](https://gamefaqs.gamespot.com/ps/199026-tobal-2/faqs/4650).
Where published replay counts disagree, the checks in this disc revision
take precedence.

## Match graphics

The [match view](../game/src/frame.rs) projects the models from
your pack into a frame of 480 rows that is as wide as the display. The original's
512×480 picture stays in the middle, with its pixel aspect, and a wider display
shows more of the arena on both sides. The HUD keeps the original layout.

Tournament uses the disc's 13-stage sequence. VS chooses from 15 arenas
and tries to avoid the last 11. Training uses 635. A saved VS round keeps
its original stage. Packs missing the extra scenery fall back to 632.
The [camera of a fight](../game/src/rules/fight/camera.rs) is that of the PS1 game. A round begins 4096 away and
1331 above the ring. The camera goes back when a fighter comes near the edge of the picture, turns with the
fighters once they went 18 degrees around each other, and does not follow smaller changes. The ring is 16/3 as
large as its mesh and what stands around it 4 times, and scenery nearer than a plane of the arena is left out,
so that no wall stands before the fighters. During a throw of 128 frames or more it goes around
the two on one of seven paths of record 922, and the camera of the fight goes on from where that ends.

[Before each set](../game/src/opening.rs) the camera flies around the ring on one of the ten paths of record 922, each
set on the next one. "SET 1" stands there for 85 ticks (53 in versus, where the path begins later and faster), READY
for 74 and FIGHT for 4, and the last 10 ticks of the first two are without words. The sky moves up while the camera
looks down. A pak that is older than these paths opens from where the fight begins.

A set that nobody wins counts for both. If both would win the match with it, neither gets it and a sudden death
follows, which both begin with a second of Hyper. Nobody winning that is for the computer, in versus for who has won
more matches in a row, else by chance. A second on the clock has 64 ticks, and its last six blink. A tournament shows
the time of all its fights; losing a match takes the time of that match back.

[After a set](../game/src/ending.rs) that one has won, unless the time was up, its last 165 ticks are shown once more
from another side, on one of seven paths of record 922. After the last set the winner is alone in the middle of the
ring in one of four poses, with a finer mesh and a voice where there are any, and the camera comes near on one of nine
paths. Up, right, down or left, held as this begins, chooses the pose. In a tournament the player who has lost is seen
instead, and has 15 seconds to go on: Start with the same fighter, Select with another one, against the same opponent. The
other buttons make the time run faster. After it the game is over. The
ten fighters move their faces to what they say, 30 times a second (records 512 to 599). A pak from before has no faces:
build it again from the disc.

Hold Guard with up and right as this begins, and a winner of the ten dances instead, for up to 27 seconds and to a song of
its own (it is L2 with up and right on the PS1). The directional pad turns the camera, High moves it away and Low nearer
(L1 and R1 there), and Start ends it.

After the last match of a tournament the names of those who made the game go up the screen, for three minutes to song 19
(records 11 and 8). Start ends it. A new Quest begins with a picture of the king's hall (record 1102).

The five best times of a whole tournament are kept with the progress. Whoever is among them signs with three letters after
the names of the staff: left and right turn a letter, any strike sets it, and Guard goes back. The table is also seen after
each demonstration. The times it begins with are the original's, 50 to 54 minutes. The original has code for such tables of
the Quest's dungeons too, but never uses it. A pak without these records has a CHAMPION screen of ours instead.

The [panorama reader](../game/src/backdrop.rs) places the sky
tiles separately from the arena mesh. They turn with the camera by the disc's
own angles and repeat around the ring.

Arena 632 combines three rows of panorama tiles, the ring and the spires.
The floor uses the color of each tile. The spires use the colors of their
individual corners. The model lighting reads directions, RGB weights and
ambient color from the stage. Textured faces address the palette and texture page
stored in the packet. The health gauges, names, timer, READY, K.O. and
PERFECT use sprites from the two match records. OpenKumite still supplies
pause and result prompts.

To compare against the PS1 version, select Chuji on the left and Epon on
the right with their first costumes in this arena. Compare the same point
in the idle cycle. The opening camera places the floor under the origin
at row 447, the health strips on rows 54–65 and the top of the central
spire near row 19. Check movement, contact and the round result separately.
The local graphics tests check framing, both gauges, the READY overlay
and a change at contact. Run them with a local pack or gallery export.

```sh
OK_TOBAL2_EXPORT=/path/to/export cargo test --release -p tobal2_pak -- --include-ignored
```

## Scope

The [fight](../game/src/rules/fight.rs) samples the clips at 60 ticks per
second. It uses the opening attack tables, phase markers, script damage fields
and a subset of the timed links.

What comes from the disc:

- [Hitboxes](../game/src/rules/body.rs): 23 spheres along the joints for each of
  the 40 builds. A strike hits with the spheres of its kind, swept from where they
  were a tick ago. The same spheres keep two bodies apart, by weight.
- Knockdowns: many strikes throw one off its feet who is still alive, each with its own fall,
  force and distance. So does a spell. The rest make one flinch.
- Falls: a body in the air goes up and down by its weight and the blow, its clip waits for the ground, and landing costs
  a little health, and the last of it only after 16 hits in a row. A hit in the air has a reaction, height and distance of its own.
- A strike goes where the opponent was when it began. If the bodies touch, it follows an opponent who is not too far to the side. [Some](../game/src/rules/fight/heed.rs) go after one who steps aside, and some do not turn at all.
- [Presses at the right moment](../game/src/rules/fight/timing.rs): out of a throw, on into another one, and back from a throw or a strike.
- [The light on hands and feet](../game/src/rules/fight/light.rs) in the greatest moves, and the cry that goes on
  with some.
- [The shake of the picture](../game/src/rules/fight/camera.rs) (command 0x9b) where a throw ends a fight: 28 ticks,
  each from the table at 0x800cae38. A fight of more than two does not have it.
- [Throws that need no grab](../game/src/rules/fight/pounce.rs), by how the other one stands or lies.
- [Moves that catch a strike](../game/src/rules/fight/counter.rs), while they are in their middle, and the throw for its kind.
- No guard stops the strikes that a clip marks so, and high or low ones miss a fighter whose clip ducks or hops at that moment.
- [Springing up out of a fall](../game/src/rules/fight/tumble.rs): guard and the middle attack before the body meets the
  ground. The later the press, the sooner one stands, and the pad moves the body in the air. The computer does it too.
- [Lying on the ground](../game/src/rules/fight/lying.rs) (0x8002dafc): what is left of the stun, or after a throw as long as its
  damage was high, and shorter for one who hits the pad. Then a way on the pad rolls there, twice at most, a middle or low
  button gets up with a strike, jump springs up, and guard stays down. The slams of Mary, Doctor V and Chaco end there too.
- [What single strikes do in their own way](../game/src/rules/fight/force.rs): ticks more or less that they stun on a hit, a guard
  or a counter, their strength from near and far, and reactions by the side they come from. One who is hit during a
  startup with a foot in the air falls. In the last ticks of a stun the guard holds again.
- Knockback: its force, the friction of one who stands or lies, falls by the side
  and the part that was hit, getting up, and less damage for hits in a row.
- Of two strikes that meet in one tick, the stronger counts, then the earlier one.
- The ring's edge, the depth beside it on each stage, and the shared [reactions](../game/src/rules/fight.rs) to a hit.
  A hit during startup deals one and a half times the damage, rounded down.
- [Grabs, holds and throws](../game/src/rules/fight/pair.rs), with their paired clips.
  Mary has two holds of her own, a lock with five throws and four ways to move the other one, and the one she catches a
  strike with. Without guard the hold opens with the clips for it, and out of a few throws one can spring up.
- In the first seven ticks after a crouch the strikes are still those out of it.
- Attacks and grabs at an opponent beside or behind the fighter, and how a clip turns the body.
- [Music, voices and effects](../game/src/sound.rs), with the frames they are played on. Each song of the
  disc is as loud as the original plays it, those of the arenas the least and those of the dances the most. The title, character
  selection, the winner, the loser, CONTINUE and GAME OVER have the short pieces that the console plays from notes.
- The echo of the sound chip, with the strength that each map has. It is on effects, voices and those pieces, not on
  songs and movies. The pieces of the title and of character selection keep the echo that they were first played with. An effect
  that is heard for the first time in a place has none yet: it is worked out from then on, a little in each tick.
- [Sparks](../game/src/rules/burst.rs) of a hit, the glow of a guard and the dust of a fall. Some moves throw such sparks from a bone too, as where a body meets the floor (command 0x99). Only the directions they
  fly in are drawn by lot here as there, and so differ.
- The three lights of each arena, and shadows: a coarse mesh of the fighter, black and flattened straight down.
- [How the computer fights](../game/src/rules/fight/mind.rs): its plans, its odds for each opponent and level, and
  the lists of pads it presses.

A knockout, ring out or timeout ends a competitive round. Creatures also strike
with their animated mesh and travelling spells.

What is our own and may differ from the PS1 game:

- Polygon order (a depth buffer is used).
- The effects of single moves (four clips have one), and where the sparks of a spell go by chance.
- The place of the camera behind the character selection.
- The camera of a party in Quest, and its map at the top.

Packs made with version 0.2.0 or earlier lack the computer's tables. Convert the disc again.
The reference comparisons below only cover the specified routines.

## Motion playback

The [converter](https://github.com/openkumite/ok_tobal2_converter) reads motion
banks in the third block of ALLBIN groups 2, 6 and 7. The engine uses only
its portable Rust reader. The desktop tools, gallery and media processing
stay outside the runtime.

[The sampler](../game/src/rules/motion.rs) reads a clip at an
integer tick into a reusable buffer. The first frame is zero. A clip with
62 frames ends at tick 61. Implicit constants, static values, linear keys,
eased keys and paired values follow separate paths. A paired value carries
a tangent. The PS1 routine rounds the two contributions to the curve separately.
Only explicitly timed intermediate keys bypass the curve. Seeking, backwards
sampling and sequential playback have the same result.

The active component count comes from the layout flags. Temporary storage
allows 73 components. The final partial byte of a descriptor is padding.

## One clock for action and pose

The [action player](../game/src/rules/action.rs) opens the
second and third blocks of the same bank along with the exported shared
tables. It selects a clip by the disc action ID. Frame 1 samples motion
tick 0. Sampling another valid frame requires no warm-up. The positions,
angles and auxiliary values borrow the caller's buffer.

The three phase markers bound startup, active and recovery periods.
The frame at a boundary belongs to the next period. A marker of 255 keeps
its sentinel value, while finite values are capped at the frame count.
An all-zero record has no phases. Empty intervals are allowed. The phase
alone cannot establish a hit. The attack script, fighter state and
collision volumes still matter.

The archive test compares flags, frame count, starting phase, effective
markers, the associated two-byte table entry and script offsets for all
11,928 actions against the disc loader. A second digest covers phase
transitions over all 23,223 frames of the two initial banks. It uses the
original routine with no interrupting state changes. Controlled walks, neutral attacks and directional attacks have separate
tests. Cancels, aerial reactions, contact timing and full fights still differ.

## Stage positions and follow-up attacks

[Placement](../game/src/rules/placement.rs) turns the
local targets into stage positions. The PS1 table mirrors each quarter
turn, repeating the sample at either side of the boundary. Each signed
product is shifted before addition. Anchoring the root subtracts its
rotated position after that rounding step. The checks cover all 4,096
facings and both anchor modes over 23,223 frames. They use the same
stage origin and advance the heading by 571 units per frame.

[Links](../game/src/rules/links.rs) reads the static part
of an action script on entry. Once an input slot has been matched, an
unconditional follow-up may start immediately, be buffered for a later
frame or expire. The comparison starts with a fresh slot table for each
action and tests each timed link on every frame of that action. The PS1
routine accepted 1,474 immediately, buffered 3,222 and rejected 6,425.
This tests the timing decision in isolation. Which input leads to which
slot, and in which order, is in [combo](../game/src/rules/fight/combo.rs) as in 0x8003b64c.

## Reproduce the checks

Use your own SLPM-86033 disc. An existing archive export with unpacked `parts/` works for
motion tests. The action test needs the shared `parts/actions.bin` table
from converter PR #4 or later. To make a new export, run the following in the converter repository.

```sh
cargo run --locked --release -- /path/to/disc.cue /path/to/export --archive-only
```

Run the local reference checks and the synthetic unit tests from OpenKumite.

```sh
OK_TOBAL2_CUE=/path/to/disc.cue cargo test --locked --release -p openkumite --lib tobal2_disc -- --ignored
OK_TOBAL2_EXPORT=/path/to/export cargo test --locked --release -p tobal2_pak --lib tobal2 -- --include-ignored
```

The reference was collected from the motion evaluation routine in a local
English v1.01b copy of SLPM-86033. It uses the disc's frame count minus one
as the inclusive end tick. The test streams all active components as signed
little-endian 16-bit values in ascending bank, clip, tick and channel order.
Only digests and counts are stored in this repository.

| Coverage | Clips | Poses | Channel values |
| --- | ---: | ---: | ---: |
| Bank 616 | 180 | 11,625 | 732,375 |
| Bank 618 | 195 | 11,598 | 732,738 |
| All 262 banks, including three empty records | 11,928 | 834,609 | 55,197,482 |

These checks end before the skeleton transforms. The next comparisons need
to cover joint placement, movement from controller inputs, contacts and
damage. The roster tests separately check that both costumes render and
each CPU can finish a round against an idle opponent on either side.
