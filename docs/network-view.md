# Network view

It shows how good the connection to the server is while the game runs: delay, lost packets, traffic, and how often the server corrects the player. With it, you can tell a bad connection from a slow computer. Exported games have it too.

## Open it

Press F3 three times while playing, with no menu open. The first time shows numbers, the second time the [performance view](performance-view.md), and the third time the network view. The fourth time closes it.

The connection is measured all the time, which costs next to nothing. So the graph also shows what happened before you opened the view. Times of frames are not measured while only this view is open.

![](screenshots/network-view.png)

## Read it

The sentence at the top says what is wrong:

| Sentence | When |
| --- | --- |
| No connection: this game runs on this computer | The server is part of this program, as when you play alone, and nobody [simulates](#try-a-bad-connection) a bad connection |
| Nothing arrives from the server | No packet arrived in the last second |
| The server doesn't hear this player, who has to wait | Packets arrive, but the server has confirmed nothing for too long |
| The connection loses packets | 1 % or more get lost, in either direction |
| The connection is slow | Packets take 150 ms or more there and back |
| Not enough is known about the connection yet | The delay or the losses are not known, as just after joining |
| The connection is good, but the server often corrects where the player is | 2 or more corrections in a second |
| The connection is good. If the game stutters, look at the performance view (F3) | Nothing else is true |

The graph has a bar for each of the last 60 seconds, the newest on the right. A bar is as high as the delay was, and the bright line is at 150 ms. The number at the top changes when a long delay would not fit. A bar is missing if nothing arrived or the delay was not known yet. Above the bars, an orange mark is a second in which packets to the player got lost, and a green one below it a second with corrections.

The table names these colors and has the numbers, which change four times a second:

- **Delay there and back** is how long packets take to the server and back. The server measures it, and tells it once a second.
- **Lost** is the share of packets that did not arrive in the last 10 seconds, in each direction.
- **Traffic** is the average of the last 5 seconds, with what encryption, UDP and IP add.
- **Corrections by the server** are also about the last 5 seconds: how often the server had the player somewhere else than their own game did, and how far away at most. Corrections of less than a centimetre don't count, nor does the `go-to` command of the [console](console.md#cheats).

Below that is what the traffic to the player is for, the largest first: the player, other players, each type of entity in the map, and packets of their own, such as sounds. If the window is too low, the last line says how many are missing.

## Find out what is wrong

| What you see | Likely cause |
| --- | --- |
| Lost packets, or gaps in the graph | The connection, often a weak Wi-Fi signal or someone else's download |
| A long delay that stays the same | The server is far away |
| A delay that jumps up and down | The connection is busy. The server can also be too slow, if all its players see it at the same time. |
| Corrections, but no losses and a short delay | The server is too slow, or something pushes the player that their game can't know before, such as another player |
| None of these, but the game stutters | This computer: look at the [performance view](performance-view.md) |

## Try a bad connection

    isotope-editor play-map --folder my-game --delay 100 --loss 2

This delays packets by 100 ms there and back and loses 2 % each way. The view should show about that, with a little more delay, because the game handles packets in steps. With `--delay 200`, the connection counts as slow. See [Several players](commands.md#several-players). In a running game, the [console](console.md#the-connection) has `simulate-network`.

## In a game of your own

F3 opens it under the same [rule as the performance view](performance-view.md#in-a-game-of-your-own), which a project can change with `debug_view`. The request `show network` opens it, or closes it if it is open, whatever that rule says:

    [connection]
    label = "Show connection"
    keys = ["F10"]
    request = "show network"

A [button of a menu](menus.md#what-buttons-do) can ask for it too. Without a running game, the request does nothing.
