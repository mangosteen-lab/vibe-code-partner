# vbcparter

An offline, three-player Dou Dizhu game for Rust and Ratatui. Your ID is ME. The two opponents use their own cards and public table information.

## Install

On Linux or macOS (x86_64 or arm64), install the latest release to `~/.local/bin`:

```sh
curl -fsSL https://raw.githubusercontent.com/mangosteen-lab/vibe-code-partner/main/install.sh | sh
```

Then run `vbcparter`, or `vbcparter --work` for work mode. To upgrade to a newer release, or to uninstall:

```sh
curl -fsSL https://raw.githubusercontent.com/mangosteen-lab/vibe-code-partner/main/upgrade.sh | sh
curl -fsSL https://raw.githubusercontent.com/mangosteen-lab/vibe-code-partner/main/uninstall.sh | sh
```

Uninstalling keeps your saved games and settings; add `-s -- --purge` after `sh` to delete them too. Set `VCP_INSTALL_DIR` to install somewhere else, `VCP_VERSION` (for example `v0.2.0`) to pick a release, or `VCP_FROM_SOURCE=1` to build with cargo. On other platforms the installer builds from source when cargo is available.

To publish a release, push a tag such as `v0.1.0`; GitHub Actions builds the binaries and attaches them to the release.

## Build and run

Run `make run` to build and launch the game. To build a standalone executable:

```sh
cargo build --release --locked
./target/release/vbcparter
```

Building requires Rust 1.89 or newer and access to the crate dependencies. Once the crates are cached, add `--offline` to build without network access. The release executable runs on its own in a terminal.

## Keys

| Key | Action |
| --- | --- |
| `1`, `2`, `3` | Bid during the auction |
| Space | Skip during bidding or grabbing, or when following a target |
| `G` | Grab the landlord seat (抢地主) |
| `S` | Show your cards (明牌); on the result screen, show and deal the next session |
| `E` | Export the finished session for review |
| `3`–`9`, `T`, `J`, `Q`, `K`, `A`, `2`, `N`, `M` | Add one of that rank to the selection |
| Tab | Suggest a selection, or cycle to the next one |
| Backspace | Undo the most recent selection |
| Esc | Clear the selection or return to the table |
| Enter | Apply the selection. After settlement, reveal the remaining hands, then continue |
| F1 / F2 / F3 / F4 / F5 | Help / Profile / Settings / History / Players |
| Ctrl+S | Save |
| Ctrl+Q | Save and quit |
| Up / Down | Scroll in a small pane |
| Ctrl+Z | Suspend on Unix when running the executable directly. Resume with `fg`. |
| F6 | Work mode |

In Settings, press `1` to switch Tab suggestions (Hints) between Standard and Expert (DouZero), `2` to switch between Auto and Monochrome Theme, `3` to cycle the Stake, `4` to cycle the multiplier Cap (封顶) through Off, x8, x16, x32 and x64, `5` to set your nickname (type up to 14 characters; Backspace deletes, Enter saves and Esc cancels), `6` to turn the card counter (记牌器) on or off, `7` to switch the AI pace between Natural and Quick, and `9` to reset all data, which asks twice: press `9` again, then Enter. A reset clears the history, records and current session, gives every AI player a fresh score and lifts all bans, and starts you at 100 with Stake 1 and new opponents. It keeps your nickname, Theme, Hints, Cap and exported files. Any other key at either confirmation, or leaving Settings, calls it off. A new Stake or Cap applies at once during the auction, otherwise from the next session. Auto uses color when the terminal advertises 256 colors and honors `NO_COLOR`.

The card counter is off by default. When on, the table shows a Counter grid during the auction and the play: every rank, and below it how many of that rank are still out, meaning not in your hand and not played yet. A rank that is all gone shows `-`. Narrow panels, such as the Arena in work mode, put the grid on its own lines. The counts are colored by how many are out: red for 4 (a bomb is possible), then orange, yellow and green, and the plain color for none.

With the Natural AI pace (the default), each AI player takes between 1 and 15 seconds over a move, depending on its character and the position. Its row shows `Thinking 7s` as it counts down. Ren Shuai and Xiao Yao play fast. Ke Jie is slow and careful. Dramatic players such as A Jiu vary a lot. The auction and the whole hand going out are quick. A pass is instant when nothing but a bomb beats the target, for example after a joker or the top card still out, and the player decides not to bomb. The move is chosen before the clock starts, so the time fits the move. Leading, and any moment when someone is down to one or two cards, take longer. Keys you press meanwhile don't restart the clock. Each persona's range is the `think` field in `src/roster.json`. Quick makes AI players move at once.

A session scores bid x stake x multiplier, and L wins or pays double. The multiplier is the product of:

| Event | Factor |
| --- | --- |
| Each grab | x2 |
| Each bomb or rocket | x2 |
| Show cards before the deal / during the auction / as L before the first play | x6 / x3 / x2 |
| Spring or reverse spring | x2 |

The Cap limits the product. The Doubles line on the table lists the factors in play. Only you can show cards. The AI opponents can see a shown hand and leave those cards out when judging which plays are unbeatable.

The header shows your cumulative Total and what the current session is worth to you, for example `Round: 24000 (4x3000x2)`: the multiplier, times the bid at the current Stake, times 2 when you are L. After settlement it shows the actual Change.

Scores group digits by four (万), so 510015 shows as `51,0015`.

A player's card count turns red when they have fewer than 6 cards left. When a session ends, the table first keeps each player's last play in the LAST column, and the result screen shows the final play, which player made it, and the play it beat or whether it was a lead. Press Enter to reveal everyone's remaining hands, then Enter again for the next session.

Profile shows a title earned from your cumulative score:

| Score | Title |
| --- | --- |
| below -1,000,000 | Lv1 Bankrupt |
| -1,000,000 to -10,001 | Lv2 Debtor |
| -10,000 to -101 | Lv3 Tenant |
| -100 to -1 | Lv4 Apprentice |
| 0 to 100 | Lv5 Villager |
| 101 to 10,000 | Lv6 Squire |
| 10,001 to 1,000,000 | Lv7 Magnate |
| above 1,000,000 | Lv8 Tycoon |

The result screen announces a title change.

The game saves after each completed turn and each settings change. Restarting restores the session, cumulative scores, and recorded results. Rank selections are temporary. Older saves retain their scores and current session. Profile shows how many sessions have result details for calculating the success rate.

After a session ends, press `E` to export it as JSON to the `exports` folder in the save directory, for example `~/.local/state/vbcparter/exports/game-0003-1764150000.json`. The export holds the deal, the auction and every turn with the hand before it, together with DouZero's top three choices and scores and the Standard AI's choice. Its `transcript` lists the session line by line and notes where either AI would have played differently. Sessions saved before this feature have no recorded deal and cannot be exported.

Set `VBCPARTER_STATE_DIR` to choose the save directory. The Unix default is `$XDG_STATE_HOME/vbcparter`, or `~/.local/state/vbcparter` when that variable is unset. Windows uses `%LOCALAPPDATA%\vbcparter`. Saves from before the program was renamed, in a `doudizhu` directory there, move to the new one the first time it starts.

The auction ends at a bid of three or when two players pass after a bid. The two other players may then grab (抢地主) in turn, and if either grabs, the original bidder may grab back. The last to grab becomes L. Three opening passes redeal. Once L is assigned, the three reserve cards become public and are added to L's available cards. The result screen shows what each ID has left. Four-of-a-kind with two singles requires distinct wing ranks. Airplane single wings may share a rank. The two jokers may be played together as a rocket.

## Work mode

Press F6, or start with `./target/release/vbcparter --work`, to split the screen into three panels:

- **Terminal** (left half): your `$SHELL` in a pseudo-terminal. Start any program there, such as `claude`, `vim` or `htop`. Shift+PgUp/PgDn or the mouse wheel scroll back through its history. When the shell exits, press Enter to start a new one.
- **Reader** (right top): short things to read, one at a time, on two tabs. **News** fetches the latest headlines and summaries online from BBC News, NPR, Al Jazeera, The New York Times and The Guardian, mixed together, and cuts each summary to about 90 words. **Stories** holds 358 famous little stories, built into the executable: Aesop's fables (The Fox and the Grapes, The Hare and the Tortoise…) mixed with Grimm and Andersen fairy tales (The Frog-Prince, The Emperor's New Clothes, The Little Match Girl…). Press `n` or Right for the next one and `p` or Left for the previous one. Up/Down, PgUp/PgDn and Space scroll, and Space at the end of a piece moves on to the next one. Tab switches tabs, and `r` fetches the news again, or picks a random story. Set `VBCPARTER_NEWS_FEEDS` to a comma-separated list of RSS or Atom feed URLs to read other news.

  **Translate to Chinese:** click a word, or drag across several, and the Chinese translation appears in a box at the bottom of the reader. A single word also shows its pronunciation and its meanings by part of speech. With the keyboard, press `v` to put a cursor on the first word of the page: Left/Right move it by a word and Up/Down by a line, Shift+arrows extend the selection, Enter translates, and Esc finishes. Esc closes the translation. Translation needs a network connection. The selected text is sent to Google Translate, or to MyMemory if Google does not answer. Translations are remembered until you quit.
- **Arena** (right bottom): the Dou Dizhu game, with all its usual keys.

Keys go to the focused panel, which has a thick border. Work mode itself uses Alt keys:

| Key | Action |
| --- | --- |
| Alt+1 / Alt+2 / Alt+3 | Focus the Terminal / Reader / Arena panel, reopening it if closed |
| Alt+W | Close the focused panel |
| Alt+O | Focus the next panel |
| Alt+S | Move the focused panel to the next position |
| Alt+Left / Alt+Right | Move the vertical border |
| Alt+Up / Alt+Down | Move the horizontal border |
| Alt+R | Reset the layout |
| Alt+Q | Leave work mode |
| Alt+X | Save and quit the whole program, from any panel (also works outside work mode) |

With the mouse, click a panel to focus it, click `[x]` in its title bar to close it, drag a title bar onto another panel to swap the two, and drag a border between panels to resize them. The remaining panels fill the space a closed panel leaves. Closing the Terminal panel keeps its programs running until you reopen it or quit. Most terminals still select text when you hold Shift while dragging.

The layout, the reader's tab and story, and whether you were in work mode are saved in `work.json` in the save directory. The terminal panel needs Unix.

## Stake and daily score

The Stake is the base each bid multiplies: 1, 10, 100, 1000 or 10000. Your score limits it:

| Your score | Stakes you can pick |
| --- | --- |
| below 10 | 1 |
| 10 to 99 | 1, 10 |
| 100 to 999 | 1, 10, 100 |
| 1000 to 9999 | 1, 10, 100, 1000 |
| 10000 and up | all five |

If your score drops below what the Stake needs, the Stake falls to the highest one allowed after that session. Each new local day, your first session starts with a score of 100 and Stake 1. If your score falls below 0, you cannot start another session that day. The day comes from the system time zone on Unix and from UTC on other systems.

## Players

The AI opponents come from a built-in roster of 16 players, each with a nickname, a description, an initial score range and a way of playing. The table's NAME column shows each player's nickname, yours included; it steps aside when the terminal is too narrow for it and a full hand. The table also names the two opponents, and F5 opens Players: both opponents' details and every player's score and status. On Players, press `1` or `2` to seat the next available player in P1 or P2, or `7` to seat two random ones. Seats change at once before anyone bids, otherwise from the next session, and otherwise stay as they are.

A player's tier sets how well they play: players whose range starts below 1000 use the Standard AI, the rest use DouZero. Each player also has a bidding tendency and a style (Balanced, Radical or Conservative), and some have a trait:

| Trait | Effect |
| --- | --- |
| Bluff | Now and then (15%) takes its second choice among close calls |
| Tempo | In close calls, prefers playing more cards at once |
| Team | As a farmer, lets a teammate's play stand in close calls |
| Tilt | After losing a session, bids rashly and plays like the Standard AI |
| Slow | Pauses to think before each move |

A style only settles close calls, moves DouZero scores within 0.5 of its best: Radical leans to bombs and to beating rather than passing, and Conservative to keeping its bombs. A Radical landlord with a very strong hand shows it (明牌) for x2, and its cards are then shown on the table.

Each player keeps their score between sessions. A player whose score falls below 0 is banned: for 1 day, for 3 days below -10,000, and for 7 days below -1,000,000. A banned player's seat goes to a random available player at the next deal. When the ban ends, the player returns with a fresh score from their range. The roster is in `src/roster.json`, so names and descriptions are easy to change.

## Expert level

Expert uses the pretrained DouZero card-play networks (https://github.com/kwai/DouZero, Apache-2.0, ADP objective) for the plays of opponents from the 1000 tier up, and for Tab suggestions when Hints is Expert. The networks run in plain Rust from weights embedded in the executable, so no Python or GPU is needed, and a move takes a few milliseconds. DouZero does not bid, so bidding and grabbing always use the Standard heuristics. If a play would empty the hand, Expert always makes it.

On 1,000 identical deals, DouZero as L won 64.0% against Standard farmers, while Standard as L won 16.9% against DouZero farmers.

The weights in `models/douzero_adp/` come with their license and a NOTICE that records their source and hashes. To regenerate them from the original checkpoints, or to check the Rust port against the original Python code:

```sh
python3 -I tools/convert_douzero.py <dir with landlord*.ckpt> models/douzero_adp
DOUZERO_DUMP=positions.json cargo test --release --test douzero -- --ignored
python3 tools/check_douzero.py <DouZero checkout> <dir with landlord*.ckpt> positions.json
```

The converter needs only the standard library and never executes the checkpoint's pickle. The check needs `torch` and `numpy`.

## Tests

```sh
make test
```
