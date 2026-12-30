# Abusive traffic

What a server does about forged, repeated and excessive packets, and what it cannot do yet. The code is in `crates/game_server/src/abuse.rs` and `lib.rs`, and the packets are in `game_shared::protocol`.

## How a player joins

1. The client sends a greeting of 64 bytes. The server answers with a token of 21 bytes and remembers nothing about that client.
2. The client sends the token back. Only someone who receives packets at that address can do so, and only for 10 to 20 seconds.
3. The server gives the client a place and a random session number, which every later packet must carry, from the same address.
4. Snapshots start at once, but stop after a second if no input with that number arrives.

The token is a keyed hash (SipHash-2-4, from the `siphasher` library) of the address, the client's own random number and the time. The key is random and new at every start.

## Limits

| What | For each address | In total |
| --- | --- | --- |
| Answers to greetings, also from another version | 32 at once, then 10 per second | 1000 at once, then 10,000 per second |
| Joins with a valid token | 16 at once, then 1 per second | 64 at once, then 32 per second |
| Players | Half of the places, but at least 4 | What the server was started with, 32 at most |
| Input packets | 120 at once, then 120 per second, for each player | |
| Commands that run | 8 saved up, then 61 per second, for each player | |
| Commands that wait | 16 for each player | |
| Packets handled in one update | | 2048 |

- **Address** means one IPv4 address, or all IPv6 addresses with the same first 64 bits. Programs on the server's own computer may take every place. Computers at one home usually share an address when they play on a server elsewhere, and with IPv6 also on a server at that home. Whoever comes after the limit is told that the server is full. A player whose game crashed keeps their place for 10 seconds.
- **Memory is fixed.** The first two limits use 4096 places each, chosen by a random hash of the address. Two addresses can share a place, and then share its limit.
- **Impossible inputs are refused:** numbers that are not finite, a look beyond straight up or down, a speed out of range, and commands more than 10 seconds ahead.
- **Repeated and reordered packets** have no effect. Commands are numbered and run once, and an old join cannot replace someone who is playing.
- **During a flood** the server looks for packets every millisecond instead of every tick, because the system keeps only a few hundred of them, or a handful of large ones. It does so until a second after the last burst of dropped packets.

## What the log says

A wave of dropped packets gives one event, `dropped packets`, with its length in seconds and the number of packets for each reason. It is written when 5 seconds pass without any, or every 10 minutes while the wave goes on. Fewer than 100 packets are only a `debug` event. Addresses are never logged.

## What this protects against

- Filling the server with players who don't exist, by forging addresses.
- Using the server to flood someone else: answers to an address that is not confirmed are smaller than the question, and limited.
- Acting for another player without seeing their traffic.
- Moving faster by sending more commands.
- Losing players to 100,000 junk packets per second, which the tests try.

## What it does not protect against

- **Someone who can read the traffic,** such as the owner of a shared Wi-Fi. Packets are neither encrypted nor authenticated, so that person can take over or end a session, or change what is in it. This is the part of [#56](https://github.com/Redouane64/Isotop/issues/56) that is left.
- **A false server.** The client cannot check whom it talks to.
- **More traffic than the connection or computer can take.** Only the hosting provider can filter that.
- **Keeping newcomers out.** Someone who forges the address of a newcomer, or very many addresses, can use up the answers to greetings. Players who have joined don't notice.
- **Many real addresses.** They can take every place. There are no accounts, passwords or bans.
- **A proxy in front of the server** that hides the addresses of players: they would all share one limit.
- **Cheating with valid inputs,** such as a program that aims.
