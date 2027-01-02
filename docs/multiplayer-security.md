# Security of multiplayer games

How packets between computers are protected, what a server does about forged, repeated and excessive ones, and what it cannot do. Playing alone uses neither a network nor encryption.

## Encryption

The module `net_noise` wraps the transport of a program (`net_api::Secure`), so the game below and the network under it know nothing about it. It is not optional: a game does not join a server without it. All cryptography comes from the [Noise protocol](https://noiseprotocol.org) as the `snow` library implements it: `Noise_NX_25519_ChaChaPoly_BLAKE2s`.

1. The client sends a greeting of 64 bytes. The server answers with a cookie, in 17 bytes, and remembers nothing.
2. The client sends the cookie back, with the first part of the handshake, in 128 bytes. The cookie proves that it receives packets at its address, for 10 to 20 seconds. Only then does the server calculate anything costly.
3. The server answers with 105 bytes, which prove that it has its key. From now on everything is encrypted, with keys that exist only for this connection. The game's own greeting comes first, so joining takes four round trips instead of two.

- **Every packet** has a number and a checksum of 16 bytes, 25 bytes in all. A packet that was changed, forged or repeated is dropped, and so is one that comes 128 packets late. The game's packets have at most 1175 bytes, so that the result fits in 1200.
- **Taking over a connection** takes its keys. Someone else can't start a new one from the same address either, as long as it was used in the last 20 seconds.
- **Old traffic stays secret** even if someone records it and gets the server's key later. The keys of a connection are not renewed while it lasts; its packet numbers would last for millions of years.
- **Cost:** on our shared test machine, a packet took 2 to 3 µs on each side and a handshake 0.15 to 0.25 ms on the server. With 32 players that is about 0.5% of one processor core, and 2.3 kB more per second for each player.

## How players know the server

A server keeps its secret key in `server.key`, in the [folder of whoever runs it](projects.md#player-and-machine-settings), and makes one if there is none. An exported server has its own, in its folder under `games`. `--key-folder` chooses another folder. The server never takes a key from the current folder by itself, because that can be a project from a stranger, who then knows the key; it only warns that one is there. If yours is there from an older version, move it or start with `--key-folder .`, or players are warned about a new key. On Linux and macOS only its owner can read it, and the server warns if others can; on Windows the rights of the folder decide. Keep the file secret and take it along when the server moves. At every start, the server logs the fingerprint of the key, which is no secret.

- **With the fingerprint:** `isotope-game --connect example.org#FINGERPRINT` only joins the server with that key.
- **Without it:** the first time, the player gets whoever answers. The game remembers the key in `known-servers`, beside the player's settings, and refuses another key at the same address later. It says so, and how to accept the new key if whoever runs the server confirms it. This is how SSH does it.

## How a player joins

After that, the game confirms the address itself as well, because it does not depend on what carries its packets. The code is in `crates/game_server/src/lib.rs`, and the packets are in `game_shared::protocol`.

1. The client sends a greeting of 64 bytes. The server answers with a token of 21 bytes and remembers nothing about that client.
2. The client sends the token back. Only someone who receives packets at that address can do so, and only for 10 to 20 seconds.
3. The server gives the client a place and a random session number, which every later packet must carry, from the same address.
4. Snapshots start at once, but stop after a second if no input with that number arrives.

The token is a keyed hash (SipHash-2-4, from the `siphasher` library) of the address, the client's own random number and the time. The key is random and new at every start.

## Limits

| What | For each address | In total |
| --- | --- | --- |
| Cookies | 32 at once, then 10 per second | 1000 at once, then 10,000 per second |
| Answers to greetings, also from another version | 32 at once, then 10 per second | 1000 at once, then 10,000 per second |
| Answers to [whoever asks without joining](#who-asks-without-joining) | 32 at once, then 8 per second | 1000 at once, then 2000 per second |
| Handshakes with a valid cookie | 16 at once, then 1 per second | 64 at once, then 32 per second |
| Encrypted connections, until 20 seconds of silence | 32 | 1024 |
| Joins with a valid token | 16 at once, then 1 per second | 64 at once, then 32 per second |
| Wrong passwords of players | 5 at once, then 1 every 10 seconds | 100 at once, then 5 per second |
| Wrong passwords for [commands](#commands-from-elsewhere), counted apart | 5 at once, then 1 every 10 seconds | 100 at once, then 5 per second |
| Commands from elsewhere | One at a time, for each program that sends them | From 16 programs, and 512 bytes each |
| Players | Half of the places, but at least 4, or what the program chose | What the server was started with, 32 at most |
| Input packets | 120 at once, then 120 per second, for each player | |
| Commands that run | 8 saved up, then 61 per second, for each player | |
| Commands that wait | 16 for each player | |
| Texts to other players | 5 at once, then 1 per second, for each player, and 1 at first. More wait | |
| Cheats and their repeats | 20 at once, then 10 per second, for each player; only one waits | |
| Data that the server sends | 64 kB in any second, for each player | |
| Requests for the [download](#downloads), with a valid token | 64 at once, then 200 per second | 512 at once, then 4000 per second |
| Answers that say what can be downloaded | 8 at once, then 2 per second | 64 at once, then 32 per second |
| Pieces of the download, of 1024 bytes | 128 at once, then 1000 per second or half of the total | What the program chose, and 64 in one update |
| Packets handled in one update | | 2048 |

- **Address** means one IPv4 address, or all IPv6 addresses with the same first 64 bits. Programs on the server's own computer may take every place. Computers at one home usually share an address when they play on a server elsewhere, and with IPv6 also on a server at that home. Whoever comes after the limit is told that the server is full.
- **Many players at one address,** such as in a school, need `Server::set_places_per_address`. For each of these places, it also makes room for two more joins and handshakes at once and one more connection, and joins and handshakes come back faster. The limits on cookies, greetings and questions stay, because their receivers may be forged. So if 32 people without the password arrive at the same moment, the last ones are in after some seconds.
- **A player whose game crashed** keeps their place for 10 seconds.
- **Memory is fixed.** The limits on cookies, questions, handshakes, greetings, joins and downloads use 4096 places each, chosen by a random hash of the address. Two addresses can share a place, and then share its limit.
- **Impossible inputs are refused:** numbers that are not finite, a look beyond straight up or down, a speed out of range, and commands more than 10 seconds ahead.
- **Repeated and reordered packets** have no effect. Commands are numbered and run once, and an old join cannot replace someone who is playing.
- **Data for each player** includes what encryption, UDP and IPv4 add to each packet. Snapshots always go. What seldom changes comes next, such as texts, and then effects, sounds, things that fly and bursts: first those that the player was told least often, and among them the nearest. The rest gets another chance with the next snapshot.
- **[Item scripts](item-scripts.md)** follow the clock of the server. Each command takes a tick, but never one that the server has not reached, so more commands don't make an item work faster. After a gap, it can catch up on 7 ticks, for packets that come in bunches. Only what the server counts is true: the numbers of a player's own computer are a guess, which each snapshot corrects.
- **Going back in time** to what a player saw is limited to half a second, and never goes forward: see [Where a player saw the others](#where-a-player-saw-the-others).
- **During a flood** the server looks for packets every millisecond instead of every tick, because the system keeps only a few hundred of them, or a handful of large ones. It does so until a second after the last burst of dropped packets.

## Who asks without joining

A game can list servers before anyone joins one. To do so, it asks each server what it is, and `isotope-server` answers through the port of the game.

- **Anyone who can reach the server learns** its name, the name of the game, the map, how many play, how many can, whether it has a password, and the version of its packets. It says nothing about who plays.
- **Nothing of it is encrypted,** in neither direction, so don't write a secret into the name.
- **The answer proves nothing.** Whoever answers can say anything. It is only for choosing a server: its key is checked when someone joins, as [always](#how-players-know-the-server).
- **No answer is larger than its question,** which has 256 bytes, and answers are limited as above. So nobody gains by using the server to flood someone else.
- **To answer nobody,** write `visible = false` into the [settings](servers.md#settings). This hides the server only from lists. Whoever tries its address still finds out that something is there, so use a password to keep strangers out.

A program of your own answers only after `Server::introduce`.

## Who may join

`isotope-server` has [settings](servers.md#settings) and [commands](servers.md#commands) for this. A program of your own uses the functions in `crates/game_server/src/moderation.rs`:

- **A password** for everyone: `Server::set_password`. Whoever sends none is told that the server has one, which doesn't count as a guess. After too many wrong ones from an address, even the right one has to wait. A packet that the game repeats until the answer arrives is one guess. It travels encrypted, and the server only keeps a keyed hash of it.
- **Bans** of an address, for a time or forever: `Server::ban`. They end the games of whoever plays from there, and keep that address from joining and downloading. A ban covers everyone who shares the address, and someone with a new address gets past it. `isotope-server` keeps the bans [in a file](servers.md#bans); in a program of your own, they are gone after a restart. The server's own computer can't be banned.
- **Kicking** a player ends their game, but they can join again: `Server::kick`.

All of this stays when the server goes on with another map, and so does what is used up of the limits.

## Commands from elsewhere

Whoever runs the server can [send it commands](servers.md#from-elsewhere) with a password of its own. This is off until the settings have one. The code is in `crates/game_server/src/orders.rs`.

- **Whoever has this password** can do everything that the commands do, and sees the addresses of all players, which are personal data.
- **Only over an encrypted connection,** and only to a server whose key is known. Nobody can send a command with a forged address, and a repeated packet doesn't run a command twice.
- **Slow guesses:** the limits above count wrong passwords for each address. A long password makes guessing hopeless.

## The password of a server, for the player

If a server wants a password, the game asks for it and shows only dots. It remembers the password as long as the player is on that server, for its next maps and after a download. It is never stored or logged, and no other server gets it.

A server that sends its players from map to map again and again loses them: after 10 maps in a row, they follow only once in 5 seconds on average, and the game ends if there are more.

## Downloads

Whoever joins `isotope-server --project` without having its map can download its game, as one file. This is on by default. `--downloads 0` turns it off, and another number is the most kB per second for all downloads together, usually 1000. An exported server offers nothing, because its players have the exported game.

**What you give away:** anyone who can reach the server can have all maps of the project, also those that you don't play, with every property of their entities, and everything else that a [package](packages.md#which-files-go-in) of it would have, `item-scripts` and `view-scripts` too. Only the folders `scripts` and `groups` stay on the server, also those of its packages. Don't offer a project that you may not pass on.

### For the player

- **Nothing comes unasked.** The game shows who offers what: the server, the name, version, author and license, and the size. The download starts when the player agrees. Once they have the file, the same one never needs an answer again.
- **Only what was offered:** the whole file must have the SHA-256 checksum from the offer. Then it goes through the checks of a [package](packages.md#safety), with the same limits for all of it together: 512 MiB. Anything else than files that the engine reads is refused, above all native code.
- **Interrupted downloads go on,** also after the program was closed, and from another server with the same file.
- **Away from the player's own files:** downloads are in the folder `downloads` of this person's cache, named by checksum and never by the server. At most 4 GiB stay, and the ones that were not used for longest go first. You can delete the folder at any time.
- **A game from a server can't touch the player's own.** The keys and settings that someone chooses in it are in the folder `servers` beside `games`, apart for each server, even if it has the name of a game that they own. The settings for all games apply, but changes to them end with the visit. It can't save, load or delete games, start another game or join another server. Leaving leads back to the player's own start menu, if there is one.
- **Its view scripts and item scripts run in [a restricted process](#scripts-from-a-server),** behind a second barrier.

### Scripts from a server

Scripts already run in a sandbox of their language, which gives them nothing but the functions of the engine. No such sandbox is proven perfect, so those that came from a server also run in a process of their own. Whoever broke out of the language would only control that process, which can do no more than calculate and answer the game. It is the same program, started once more, so nothing has to be installed. Scripts of the player's own games don't need it.

| | Linux | Windows | macOS |
| --- | --- | --- | --- |
| How | A seccomp filter that allows a short list of system calls | A token that belongs to nobody, in an AppContainer without capabilities | A sandbox that denies everything |
| Files, network, starting programs, other processes | refused | refused | refused |
| The screen and the clipboard | refused, as they need the network or files | refused, with a desktop of its own | refused |
| New code in memory | refused | refused | not refused |
| 512 MiB for all scripts of a game | limit of the system | limit of the system | the game looks every 20 milliseconds |
| Ends with a game that crashes | yes | yes | if it is idle, or after an hour of calculating |

The tests try all of this with a language that breaks out on purpose, on each system: `cargo test -p script_process`.

- **It can't start or can't be restricted:** then these scripts don't run, and the log says why. Everything else in the game works. This is so on other systems and processors than x86-64 and ARM64. On Windows, drives with FAT or exFAT have no permissions, so a game that is installed on one should refuse to run them; nobody has tried that yet.
- **It ends, whatever the reason:** the game goes on. Scripts that were in it count as stopped, rest as after any other [limit](scripts.md), and then start again in a new process.
- **It answers late or wrongly:** the game ends it. For all calls together, it may take 250 milliseconds longer than the limits of its scripts, and a fiftieth of the time comes back. It is also ended if it goes on calculating while nobody waits for it.
- **What it asks of the engine** is checked as for any script, and a whole message before that.
- **What is left:** it can still do what scripts may do, such as drawing over the whole screen. Windows lets it call the part of the system that draws windows, which has had security holes, because our program needs that part to start.

A script costs more time there, because each function of the engine that it calls is a question to the other process. [Performance](performance.md#scripts-from-a-server) has the numbers.

### On the server

The program offers a file with `Server::offer`. The code is in `crates/game_server/src/downloads.rs`.

- **No place in the game is needed,** so a full server still lets others download. But every request needs a valid token, as joining does, so nobody can have the file sent to someone else's address. Nobody needs the server's password for it, but banned addresses get no answer. After at most 20 seconds, a client has to greet the server again for a new token.
- **The server remembers nothing** about whoever downloads, apart from the limits. Each request names up to 64 pieces, and the client asks again for those that got lost.
- **One address** gets at most half of what all may have together.
- **Whoever asks for too much** gets fewer pieces, which is normal for a client that finds out how fast it can go. Only too many requests count as dropped packets.
- **Players come first.** One update sends at most 64 pieces, because a tick waits for them, and because the system's queue for sending holds only about 90 before it loses packets. While it sends pieces, the server looks for requests every 4 milliseconds. Pieces don't count as data for a player. The total has to be less than the server's connection can carry, or players lose packets.

## Where a player saw the others

Players see others a moment in the past: as long as packets take there and back, and 0.1 seconds more. So that a script finds whom they aimed at, with [`player_trace`](script-functions.md#player_trace), the server puts everyone else back where that player saw them.

- **The client says when that was,** because only it knows which snapshots arrived and how its clock follows them. Each command carries the moment that was on the screen before it. That takes one byte for each command in a packet, and one more for the packet.
- **The server remembers** where everyone was in the snapshots of the last half second, and calculates the places in between with the same code as the client. Nobody is hit halfway between two places when they were put somewhere at once, and whoever left the game is forgotten. This took about 0.15 µs for each player and snapshot on our shared test machine.
- **It reaches half a second back.** That is enough for packets that take 0.35 seconds there and back. With a slower connection, players have to aim ahead of whoever moves.
- **Whoever is hit** may have just reached cover: with 100 ms there and back, whoever aims still sees them where they were 0.2 seconds ago. This is the price for finding what players aim at.
- **A changed client** can choose any moment in that half second, for each command. It can hit someone who took cover up to half a second ago, as a player with a slow connection can. It cannot choose where anyone was.

## Who is told where others are

Without a limit, a changed game could show players through walls. So `isotope-server` tells a player nothing about others who are behind walls: neither their place, nor what they do, hold or carry. When it starts, it finds out [what can be seen from where](architecture.md#drawing-only-what-can-be-seen), which takes some seconds at most, and the log says how long it took.

- **Sooner rather than later:** it shows whoever could come into sight within 0.3 seconds, from how fast both move, and half a second longer than needed. So nobody appears late at a corner while packets take less than about 0.2 seconds there and back. Someone who starts from a stand right beside a corner is known to be fast only once their first packets arrive.
- **By areas:** the server knows which parts of the map see each other, such as rooms, and not every line. A cheater still learns about players who are around the corner in a room that they see a part of. An open landscape with a few houses is almost one area, and hides few. Doors hide nobody, even while they are closed, and nor does anything that can be seen through.
- **Cameras:** one that follows the player sees around corners, so the server counts from everywhere that the [cameras of the project](projects.md#project-settings) can get. A first person game keeps the most secret. If the server doesn't have a camera that the project names, it shows everyone and logs a warning. Whoever [sees from elsewhere](scripts.md#let-players-control-something) also learns who is in sight of that place.
- **Materials:** the server finds out only once, when it starts, what is see-through. Restart it after changing the `transparency` of a [material](materials.md), or players behind new glass stay hidden. A material whose file is broken hides nobody.
- **Open edges:** close to a side of the map that walls don't close completely, everyone sees a player.
- **Steps:** the game of each player makes the sounds of the [animations](models.md#a-file-about-the-animations) of those it knows about. Of someone who is hidden and within 14 metres, the server sends the sounds and where they were, but not whose they are. A changed client could show those places.
- **What still gives a place away:** sounds, things that fly and bursts are told to everyone near enough or to all, as they are without this. So are doors, lifts and all else that moves or breaks, buttons that are pressed, and [properties that entities share](view-scripts.md#what-the-server-shares). A [sound that goes on](maps.md#sounds) and moves with someone hidden tells those in its range where they are, to the metre, but not who it is. Nobody is told who carries a thing that they can't see, but that it is picked up, and where it is when it is put down or pushed. Limp [bodies that were left behind](models.md#ragdolls) are told to everyone, wherever they lie, but not whose they were. Everyone also knows whether anyone else plays.

A server inside the game, for a game that someone plays alone or that the editor starts, hides nobody. A program of your own calls `Server::hide_unseen`.

## What players write

- **The scripts of the game decide** [who gets a text](scripts.md#players-who-write-to-each-other). The engine sends it to nobody and shows it nowhere by itself.
- **Nobody can write in the name of someone else.** A text carries who wrote it beside it, as the server knows them, and what the game itself says has nobody there. How a game shows the two is up to its view scripts: names belong [on their own](view-scripts.md#chat-and-a-list-of-players).
- **Names are different:** the server adds a number if someone is called the same, whether in small or large letters. It removes control characters, and letters that can't be seen or that turn the text around, from names and texts. But a name can still look like another one with letters of another alphabet, so it proves nothing.
- **Muting** works in two ways. Each player can choose whom they don't want to read, and whoever runs the server can [mute someone for everyone](servers.md#mutes). Both hold when the muted player joins again.
- **The log** has neither names nor texts.

### When the map changes

When a server goes on with another map, the texts that are still on their way arrive there:

- **The server keeps** for each player the last 64 texts that their game has not confirmed yet, with their number and their name. It also remembers which of the player's own texts it has already taken, so the player's game sends only the others again. Each text arrives once, and in order.
- **For 30 seconds,** or for 10 minutes from when someone leaves again before they play on the new map, such as to [download](#downloads) it. All of it is only in memory. After that, the texts are gone. The server still remembers the numbers, names and addresses of the last 32 who have left, so that others can mute them by an old text.
- **Only the same player gets it,** and only once. Their game has to name the session number that it had before the change, from the same IP address. No one else knows that number, because all packets are encrypted. Whoever joins from the same address without it is someone new: they get a new number, no texts, and not the name either while the server keeps it.
- **Mutes stay,** and old texts still lead to who wrote them: a player keeps their number on all maps, and nobody else gets it until the server stops.
- **The game of each player** keeps the last 200 texts that it got while they play on the same server. It forgets them when the player leaves, when they stay away too long, and when the server was started anew. They are never written to a file. Someone who plays alone keeps them on the next map too, but not in a saved game.

## Cheats

People ask for them in the [console](console.md#cheats).

A player can ask the server for two things that the rules of a game don't allow: to be at another place at once, and to activate every entity with a name, as a script does. This helps to try out a map.

- **The server decides.** It refuses everything unless whoever runs it allowed cheats, with `isotope-server --cheats` or `Server::allow_cheats` in a program of your own. Then every player can cheat. The log warns about that at the start, and says what each player did, by their number.
- **A changed client gains nothing.** It can only ask, and the server asks nobody but itself whether cheats are allowed. What a client believes changes nothing on the server.
- **Each cheat happens once,** also if its packet arrives several times. The client repeats it until the answer arrives, and then sends the next one.
- **Impossible places are refused:** outside the map, without a floor, inside a shape or inside another player.
- **[Debugging shapes](debug-shapes.md)** need the same permission, because they show areas and aims that only the server knows. It sends them only to those who ask, and at most 6 packets 10 times a second.
- **Nobody sends commands to a client.** Neither a server nor another player can make your game run a command. The server only says whether it allows cheats, and what became of those that you asked for.

## What the log says

A wave of dropped packets gives one event, `dropped packets`, with its length in seconds and the number of packets for each reason. It is written when 5 seconds pass without any, or every 10 minutes while the wave goes on. Fewer than 100 packets are only a `debug` event. Packets that `net_noise` refuses count as `malformed`, whatever was wrong with them. Each wrong password is a warning, which says whether it was for playing or for administration, but not from whom. Commands of whoever runs the server are logged by their name, with whether they worked and came from elsewhere, but without their inputs. The server never logs addresses, and nothing logs keys or passwords.

## What this protects against

- Filling the server with players who don't exist, by forging addresses.
- Using the server to flood someone else: answers to an address that is not confirmed are smaller than the question, and limited.
- Reading or changing the traffic, or acting for another player, even for someone who sees all of their packets.
- A false server, for players who have the fingerprint or were on the real one before.
- Moving or firing faster by sending more commands.
- Seeing players through walls that hide whole rooms, on a dedicated server, [with some exceptions](#who-is-told-where-others-are).
- Losing players to 100,000 junk packets per second, which the tests try.

## What it does not protect against

- **Someone between a player and the server,** such as the owner of a shared Wi-Fi, can still stop the traffic, and keep a newcomer from joining. That person also sees who plays where and when, and the size of every packet.
- **A false server the first time,** without a fingerprint.
- **Whoever gets `server.key`** can pretend to be that server. There is no way to withdraw a key, other than telling the players.
- **Mistakes in the library.** Trail of Bits examined `snow`, and [its findings that mattered were repaired](https://1password.com/blog/strengthening-snow-for-the-open-source-community). An [error found later](https://rustsec.org/advisories/RUSTSEC-2026-0626), which let forged answers disturb a handshake, was repaired in 0.10.2, and we use 0.10.3. Nobody outside this project has examined `net_noise`, which decides about cookies, repeated packets and trust.
- **Computers that can break today's key exchange,** such as large quantum computers. They could also read traffic that was recorded now.
- **Older versions of the game.** Those from before the encryption get no answer at all, instead of a message about the version.
- **More traffic than the connection or computer can take.** Only the hosting provider can filter that.
- **Keeping newcomers out.** Someone who forges the address of a newcomer, or very many addresses, can use up the answers to greetings. Players who have joined don't notice.
- **Many real addresses.** They can take every place. There are no accounts. A [password](#who-may-join) keeps strangers out, but a ban only stops a single address. Whoever sends wrong passwords from some fifty addresses, which IPv6 makes easy, uses up what all may send together. Then nobody else can join with a password or send commands from elsewhere until it ends. Those who play don't notice, and the server's terminal still works.
- **A proxy in front of the server** that hides the addresses of players: they would all share one limit.
- **Cheating with valid inputs,** such as a program that aims.
