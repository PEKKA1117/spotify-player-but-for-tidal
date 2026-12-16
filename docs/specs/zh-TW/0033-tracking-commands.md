[English](../0033-tracking-commands.md) | 正體中文

<a id="0033--artist-tracking-commands"></a>
# 0033 — 藝人追蹤指令

- **狀態**：implemented（2026-12-16）；approved 2026-12-16（使用者接受本次修訂，決策 12 與 TUI 相同）；draft 2026-12-16（依 0034 決策 12 的要求修訂）；approved 2026-12-09（針對 0032；使用者照提案接受決策 4–7）；draft 2026-12-09；amended 2026-12-16（AC5：沒有終端機時移除每一位藝人的結束碼為 1，因為要先讀取標頭）
- **負責人**：tech-lead（主要工作階段）
- **Issue**：[#126](https://github.com/PEKKA1117/spotify-player-but-for-tidal/issues/126)
- **相依於**：0023（implemented：`tidal-player playlist`、它的 `Session`、結束碼與 `delete` 的問題）、0032（implemented：藝人追蹤播放清單、`tracking::parse`/`user_text`/`render`、上限）、0034（implemented：每位藝人一個 since、`Tracking::advanced`、帶有選定藝人的 `ArtistUpdates`、`Updates.range_start`、`ServerMessage::LibraryProgress`、播放器的節流）
- **使用者文件**：[`docs/daemon.md`](../../zh-TW/daemon.md)（「Playlists from a shell」新增「Tracking artists」）及其 zh-TW 副本、`README.md` 及其 zh-TW 副本

<a id="context"></a>
## 背景

0032 讓自己的播放清單可以追蹤藝人，0034 讓每位被追蹤的藝人有自己的日期，但都只能在 TUI 中：藝人在彈出視窗中挑選，新曲目在頁面中處理。想讓播放清單保持最新，就得手動開啟它。本規格把同樣的功能加進 `tidal-player playlist`（0023），讓追蹤中的播放清單可以從 shell 或 systemd 計時器設定與更新，不需要 TUI。

一切都在客戶端以既有的請求組成：區塊透過描述讀寫（0032 決策 1、0022 的 `EditPlaylist`），新曲目來自 0034 的 `ArtistUpdates`，由播放器以它自己的 `hide_versions`、`tracking_first_months` 與節流回答。

本規格於 2026-12-09 針對 0032 的區塊（一個共用的 `since:`）核准，但從未實作。0034 取代了那個區塊與它的更新規則，所以本次修訂全面依照 0034，並補上 0034 給 TUI 的功能：只更新部分藝人、從頭更新，以及略過。

tidalt 沒有類似的功能。

<a id="behaviour"></a>
## 行為

`ARTIST` 是藝人的 Tidal ID（`5003258`）或它的連結（`https://tidal.com/artist/5003258`，0030 的 `parse_link` 視為藝人的任何形式）。這裡單獨的數字是藝人，不是曲目。`PLAYLIST` 與 0023 相同。結束碼沿用 0023（0 完成、1 沒有播放器／播放器的錯誤／沒有回答、2 錯誤的引數且沒有送出任何東西），另加下述的情況。

| 指令 | 作用 | 成功時印出 |
|---|---|---|
| `new NAME [-d DESCRIPTION] [--public] [--track ARTIST]…` | 0023 的 `new`；有 `--track` 時，建立的播放清單追蹤這些藝人 | 新的 UUID |
| `track PLAYLIST [--json]` | 顯示播放清單追蹤什麼 | 見下 |
| `track PLAYLIST ARTIST…` | 也追蹤這些藝人；沒有追蹤的播放清單就此開始追蹤 | 無 |
| `track PLAYLIST --remove ARTIST…` | 停止追蹤這些藝人 | 無 |
| `track PLAYLIST --stop [--yes]` | 停止追蹤 | 無 |
| `update PLAYLIST [ARTIST…] --list [--json] [--from-start]` | 列出新曲目；不寫入任何東西 | 見下 |
| `update PLAYLIST [ARTIST…] --all [--from-start]` | 加入每一首新曲目並移動藝人的日期 | `Added 7 tracks to <title>` |
| `update PLAYLIST [ARTIST…] --skip [--from-start]` | 不加入任何東西，並移動藝人的日期 | `Skipped 7 tracks for <title>` |

`track` 與 `update` 只能用在自己的播放清單（0023 AC5 的 `<title> is not your playlist`，結束碼 1）。

<a id="the-block"></a>
### 區塊

區塊是 0034 的：提示行，接著每位被追蹤的藝人一行 `artist: <id> <since> <name>`，`<since>` 是日期或 `never`。本規格加入的每位藝人都寫成 `never`；已經追蹤的藝人保留它的 since，除非更新移動了它。0032 形式（有 `since:` 行）的區塊是損壞的（0034 決策 13），所以這樣的播放清單在這裡也不算追蹤藝人。

<a id="new---track"></a>
### `new --track`

先讀取每位藝人的名稱（藝人頁面，`PageRequest::Artist`），再以給定的順序、每位都是 `never`，並把 `-d` 的文字當作使用者的文字寫成區塊。然後才建立播放清單，以一個帶有該描述的 `CreatePlaylist` 完成。無法讀取的藝人（未知的 ID、網路）會在建立任何東西之前就中止：`Artist 123 was not found`，或播放器的錯誤，結束碼 1。0032 的上限在送出任何東西之前檢查：`Too many artists to track in <title> (at most 50)`、`The description of <title> would be too long`，結束碼 1。重複給定的藝人只追蹤一次。

<a id="track-playlist-the-state"></a>
### `track PLAYLIST`：狀態

```
$ tidal-player playlist track a5f9389f-ab20-4d4a-937a-a21ec2559abb
5003258	2026-12-08	TryHardNinja
9320271	never	Nico Collins
```

每位被追蹤的藝人一行，依區塊的順序：ID、它的 since（`YYYY-MM-DD` 或 `never`），以及照區塊中內容的名稱，其中的 tab 與換行以空格取代。`--json` 印出 `{"artists": [{"id": 5003258, "name": "TryHardNinja", "since": "2026-12-08"}, {"id": 9320271, "name": "Nico Collins", "since": null}]}`。沒有追蹤藝人的播放清單（沒有區塊，或區塊損壞，包括 0032 的形式）什麼都不印，並以 `<title> does not track artists` 結束，結束碼 1，所以 `if tidal-player playlist track … >/dev/null` 能分辨兩者。

<a id="changing-the-artists"></a>
### 變更藝人

每個指令一次 `EditPlaylist`（只有描述），依先讀取的播放清單標頭而定：

- **加入**（`track PLAYLIST ARTIST…`）：已經追蹤的藝人略過，並在 stderr 印出 `<title> already tracks <name>`，保留它們的 since；其他藝人讀取名稱（與 `new --track` 相同），依給定的順序以 `never` 附加。沒有追蹤的播放清單在 `tracking::user_text` 之後得到新的區塊，所以損壞的區塊（包括 0032 的形式）會被取代（0032 AC7），它的藝人不會被帶過來。沒有新的可加入時什麼都不送出，結束碼 0
- **移除**（`--remove ARTIST…`）：依 ID，不讀取名稱；沒有追蹤的 ID 會被註記（`<title> does not track artist 123`），不算錯誤。其餘的藝人維持順序與 since。移除所有被追蹤的藝人就是 `--stop`，在終端機上連同它的問題；沒有終端機時以結束碼 1 結束，訊息為 `Use --stop --yes to stop tracking without a terminal`，不寫入任何東西（標頭已經讀過，所以不是使用錯誤）。在沒有追蹤的播放清單上：`<title> does not track artists`，結束碼 1，什麼都不送出
- **停止**（`--stop`）：在終端機上於 stderr 詢問 `Stop tracking artists in <title>? Its update dates are forgotten. (y/n)`；`y` 只寫入使用者的文字，其他任何回答都以結束碼 0 結束且什麼都不送出。`--yes` 不詢問；stdin 沒有終端機又沒有 `--yes` 時，在送出任何東西之前以結束碼 2 結束，並印出 `Use --yes to stop tracking without a terminal`。沒有追蹤的播放清單：什麼都不送出，在 stderr 印出 `<title> does not track artists`，結束碼 0
- **上限**：與 `new --track` 相同，在寫入之前檢查

<a id="update"></a>
### `update`

1. 讀取標頭：必須是自己的而且在追蹤中（否則 `<title> does not track artists`，結束碼 1）
2. **選定的藝人**：給定的 `ARTIST`；沒有給定時是每位被追蹤的藝人，依區塊的順序。區塊沒有追蹤的 `ARTIST` 會在送出更新之前拒絕整個指令：`<title> does not track artist 123`，結束碼 1。每位選定的藝人帶著它在區塊中的 since；有 `--from-start` 時，只在這次更新中帶 `never`（0034「The Update popup」）。沒有被選定的藝人不會被讀取，它們的 since 不變
3. 送出 `ArtistUpdates { uuid, artists }`。播放器工作時會送出 `LibraryProgress { id, done, total }`（0034 AC7）；只要這些持續到來，就一直等待回答：指令只會在**兩分鐘**內沒有任何關於這次更新的訊息之後（`UPDATE_IDLE`）才放棄：`The player did not answer`，結束碼 1，不寫入任何東西。其他每個請求仍是 0005 的 5 秒
4. **進度**：stderr 是終端機時，立刻在 stderr 顯示 `Looking for new tracks for <title>…`，並隨著回報到來就地改寫（`Looking for new tracks for <title>… 12/208 releases`，0034 的文字），在印出任何其他東西之前清除。沒有終端機時，在回答之前什麼都不顯示，所以計時器的記錄只有結果
5. 回答的用法與 0034 的 TUI 相同，但不經過頁面。下文的 `<range>` 是 `since <date>`（帶回答的 `range_start`），在它是 `None` 時則是 `in all releases`（0034 AC11）

**`--list`** 不寫入任何東西。每行一首候選曲目，依回答的順序（最新的發行項目在前，同一發行項目內依專輯順序）：

```
$ tidal-player playlist update a5f9389f-ab20-4d4a-937a-a21ec2559abb --list
2026-11-28	512345678	TryHardNinja, Nico Collins	Fight Song (Remix)
2026-11-14	498765432	TryHardNinja	Night Shift
```

依序是發行日期、曲目 ID、曲目的藝人，以及含版本的標題（`display_title`），tab 與換行以空格取代。`--json` 印出 `{"id", "title", "version", "artists": [{"id", "name"}], "album", "released", "isrc"}` 的陣列（`version`、`album`、`isrc` 在未知時為 `null`）。stderr 以 `<N> new tracks for <title> <range>` 結尾，沒有新曲目時則為 `No new tracks for <title> <range>`（stdout 為空，`--json` 時為 `[]`）。

**`--all`** 會加入它們，然後移動日期：

- **候選曲目**：依回答的順序加入，每個 `AddToPlaylist` 100 首（0023 的批次，設定 `allow_duplicates`：候選曲目已經依 ID 與 ISRC 排除了播放清單中的曲目）
- **日期**：然後再讀取一次標頭，並以一次 `EditPlaylist` 依當時持有的描述改寫區塊，做法同 `Tracking::advanced(read, fetched)`：每位被**讀取**（選定且沒有失敗）的藝人的 since 變成回答的**取得**日期；沒有被選定的藝人、失敗的藝人，以及期間新加入的藝人保留它們原本的；期間被移除的藝人維持被移除（0034「The New tracks page's confirm」）
- **訊息**：stdout 印出 `Added <N> tracks to <title>`
- **沒有**：不寫入任何東西，也不移動任何日期，與 TUI 相同（決策 12）：stderr 印出 `No new tracks for <title> <range>`，結束碼 0
- **區塊在第二次讀取時消失或損壞**：曲目保留，不送出 `EditPlaylist`：stderr 印出 `Added <N> tracks to <title>; it no longer tracks artists`，結束碼 0
- **加入失敗**：0023 的 `Added N of M tracks to <title>: <reason>`，不送出 `EditPlaylist`，結束碼 1。下一次更新會再次提供剩下的（已加入的現在已在播放清單中）
- **`EditPlaylist` 失敗**：`Added <N> tracks to <title>, but its update date was not saved`，結束碼 1

**`--skip`** 不加入任何東西，並像 `--all` 一樣移動日期（0034 的 `s`）：沒有 `AddToPlaylist`，再讀取一次標頭並一次 `EditPlaylist`。stdout 印出 `Skipped <N> tracks for <title>`（`N` 是候選曲目數）；沒有候選曲目時不寫入任何東西，並在 stderr 印出 `No new tracks for <title> <range>`（決策 12）；屆時區塊已消失或損壞：stderr 印出 `Skipped <N> tracks for <title>; it no longer tracks artists`，結束碼 0；`EditPlaylist` 失敗：`The update date of <title> was not saved`，結束碼 1。

**失敗的藝人**（決策 3）：一位藝人失敗不會讓其他藝人中止。使用 `--all` 時，其他藝人的曲目會被加入；使用 `--all` 或 `--skip` 時，其他藝人的日期會移動，失敗的藝人保留它們的日期（0034 決策 10），所以下一次更新會再讀它們的日子。stderr 印出 `Could not load <names>; their update dates were kept`，結束碼 1，讓計時器顯示出來。沒有找到任何曲目而有些失敗時：`No new tracks for <title> <range>; could not load <names>`，不寫入任何東西，結束碼 1。使用 `--list` 時印出候選曲目，同樣的名稱出現在 stderr，結束碼 1。所有選定的藝人都失敗，或播放清單載入失敗，則是播放器的錯誤，結束碼 1，不寫入任何東西。

<a id="0023s-commands-on-a-tracking-playlist"></a>
### 0023 的指令用在追蹤中的播放清單

- **`edit --description TEXT`** 設定使用者的文字並保留區塊，如同 0032 的 *Edit description…*；`--description ""` 只清除使用者的文字。上限適用（`The description of <title> would be too long`，結束碼 1，什麼都不送出）。沒有追蹤（或區塊損壞）的播放清單與 0023 相同：整個描述被取代
- **`fork`** 只複製使用者的文字：fork 是曲目的副本，不追蹤（決策 4）
- **`list --json`** 新增 `"tracking"`：`track --json` 印出的物件，沒有追蹤的每個播放清單則為 `null`；收藏（追蹤）的播放清單一律為 `null`。`description` 仍是整個描述。以 tab 分隔的行不變

<a id="acceptance-criteria"></a>
## 驗收條件

- **AC1** — 解析（表格）：`ARTIST` 接受單獨的數字（藝人）或藝人連結，其他一律結束碼 2 `Not an artist: <text>`；`new --track` 可重複；單獨的 `track PLAYLIST` 是狀態，帶 `ARTIST…` 是加入，`--remove ARTIST…` 是移除，`--stop` 是停止；以下情況結束碼 2 且什麼都不送出：`ARTIST…` 搭配 `--remove` 或 `--stop`、`--remove` 搭配 `--stop`、`--remove` 沒有藝人、`--json` 搭配變更、沒有 `--stop` 的 `--yes`；`update` 接受 `ARTIST…`，且必須恰好有 `--all`、`--skip` 與 `--list` 其中之一（`Give --all to add the new tracks, --skip to skip them or --list to list them`），`--json` 只能搭配 `--list`，`--from-start` 可搭配三者任何一個；重複給定的藝人算一位
- **AC2** — `new --track`：在 `CreatePlaylist` 之前讀取每位藝人的頁面，`CreatePlaylist` 帶有 `render(-d text, the artists in order, each at never)`；無法讀取的藝人不送出 `CreatePlaylist` 且結束碼 1；51 位藝人或超過 4000 個字元的描述以結束碼 1 結束，帶 0032 的訊息且什麼都不送出；`--public` 同 0023 AC3
- **AC3** — `track PLAYLIST`：追蹤中的播放清單印出各行與 `--json`（日期與 `never` / `null`）；沒有追蹤、損壞與 0032 的形式都以結束碼 1 結束並印出 `<title> does not track artists`，stdout 什麼都不印；收藏（追蹤）的播放清單是 0023 的 not-your-playlist
- **AC4** — 加入（表格）：沒有追蹤的播放清單在使用者的文字之後得到區塊，每位藝人都是 `never`（損壞的區塊，包括 0032 的形式，被取代）；追蹤中的播放清單把新的藝人以 `never` 附加，並保留其他藝人的 since；已經追蹤的會被註記且不讀取它們的頁面；全部都已追蹤則什麼都不送出，結束碼 0；一次 `EditPlaylist` 且只有 `description`；超過上限就什麼都不送出
- **AC5** — 移除與停止（表格）：`--remove` 保留其他藝人的順序與 since，註記沒有追蹤的 ID；移除全部就是 `--stop`，在終端機上連同它的問題，沒有終端機時結束碼 1（`Use --stop --yes to stop tracking without a terminal`）且不寫入任何東西；帶 `--yes` 的 `--stop` 只寫入使用者的文字；在終端機上 `y` 寫入，其他回答什麼都不送出（結束碼 0）；沒有終端機又沒有 `--yes` 時，`--stop` 在送出任何東西之前結束碼 2；在沒有追蹤的播放清單上 `--remove` 是結束碼 1 且什麼都不送出，`--stop` 則是結束碼 0 且什麼都不送出
- **AC6** — `update --list` 與請求（表格）：讀取標頭，不是自己的或沒有追蹤的播放清單被拒絕；`ArtistUpdates` 帶有 UUID 與依區塊順序的選定藝人及它們的 since（沒有給定時是所有藝人；否則只有給定的；有 `--from-start` 時每位都是 `never`）；沒有追蹤的 `ARTIST` 不送出更新且結束碼 1；各行與 `--json` 依回答的順序；stderr 的摘要，包括日期範圍與 `in all releases`；沒有新曲目；不寫入任何東西
- **AC7** — `update --all`（表格）：依順序、帶 `allow_duplicates` 的 100 首 `AddToPlaylist` 批次；然後讀取標頭並以一次 `EditPlaylist`，其描述是區塊的當前內容經過 `advanced`：讀取過的藝人是取得日期，沒有被選定的藝人與期間新加入的藝人不變，被移除的藝人消失；`Added <N> tracks to <title>`；沒有新曲目時更新之後不送出任何東西，結束碼 0；區塊在第二次讀取時消失則不送出 `EditPlaylist`；加入失敗不送出 `EditPlaylist`（結束碼 1）；`EditPlaylist` 失敗給出它的訊息（結束碼 1）
- **AC8** — `update --skip`（表格）：沒有 `AddToPlaylist`；讀取標頭並一次 `EditPlaylist`，同 AC7；`Skipped <N> tracks for <title>`；沒有新曲目時更新之後不送出任何東西；區塊消失；`EditPlaylist` 失敗給出 `The update date of <title> was not saved`（結束碼 1）
- **AC9** — 失敗的藝人（表格）：使用 `--all` 時，其他藝人的曲目被加入，`EditPlaylist` 只移動其他藝人，並印出 `Could not load <names>; their update dates were kept`，結束碼 1；`--skip` 相同（沒有加入）；沒有新曲目又有失敗：不寫入任何東西，結束碼 1 並帶它的訊息；`--list` 印出候選曲目與名稱，結束碼 1；所有選定的藝人都失敗是播放器的錯誤，不寫入任何東西
- **AC10** — 等待與進度（表格）：更新的 `recv` 最多等待 `UPDATE_IDLE`（2 分鐘），帶有該更新 `id` 的每個 `LibraryProgress` 讓它再得到一次 `UPDATE_IDLE`，帶別的 `id` 的回報則不會；靜默 `UPDATE_IDLE` 是 `The player did not answer`（結束碼 1），不寫入任何東西；其他請求等待 5 秒；stderr 是終端機時，第一行與每次回報的行就地寫入，並在結果之前清除；不是終端機時，stderr 只有結果
- **AC11** — 0023 用在追蹤中的播放清單（表格）：`edit --description` 保留區塊（`""` 只清除使用者的文字），超過 4000 個字元被拒絕；在沒有追蹤的播放清單上則與以前一樣取代整個描述；`fork` 建立的副本只有使用者的文字；`list --json` 有 `tracking`（狀態的物件，沒有區塊、區塊損壞與收藏（追蹤）的播放清單則為 `null`）
- **AC12** — 透過執行檔：`playlist track 5003258 x` 是結束碼 2（`Not a playlist: 5003258`… 同 0023），三種模式都沒有的 `playlist update <uuid>` 是結束碼 2 且什麼都不送出；沒有播放器時，`track` 與 `update` 以結束碼 1 結束並帶 0005 的訊息
- **AC13** — 文件：`docs/daemon.md` 記載這些指令、每位藝人的日期、`--list`、`--all`、`--skip`、`--from-start` 與選定藝人、藝人失敗時的結束碼 1，以及 systemd 計時器的範例；`README.md` 提到它；zh-TW 副本與之相符；0032 與 0034 的「Out of scope」中的 CLI 那一行指向這裡

<a id="edge-cases--errors"></a>
## 邊界情況與錯誤

| 情況 | 行為 |
|---|---|
| 未登入、沒有播放器 | 0023 的：播放器的 `LoginRequired` 訊息，或 0005 的沒有播放器訊息，結束碼 1 |
| TUI 開著同一個播放清單的 New tracks 頁面 | 互相獨立：誰先確認誰就加入並移動日期；另一個的加入如任何加入般完成（它的列是先前取得的） |
| 描述在 `update` 的兩次讀取之間被編輯 | 區塊是依第二次讀取的內容改寫（藝人、它們的 since 與使用者的文字以當時為準），只移動讀取過的藝人（0034） |
| 同一個播放清單同時有兩個 `update --all`（兩個計時器） | 不防止：兩者可能加入同樣的曲目。計時器範例每個播放清單只執行一個 |
| 很多位處於 `never` 的藝人的首次更新 | 要幾分鐘（0034：208 個發行項目 94 秒）。只要進度持續到來就一直等；計時器範例沒有短到會把它切斷的 `TimeoutStartSec` |
| 播放器安靜了 2 分鐘（卡住，或一連串 `429` 等待而沒有任何發行項目讀完） | `The player did not answer`，結束碼 1，不寫入任何東西。播放器可能仍在工作；它的回答被丟棄，下一次更新會讀同樣的時間範圍 |
| 更新期間播放器停止 | 0005 的連線中斷訊息，結束碼 1，不寫入任何東西 |
| 其他主機的藝人連結、mix 或曲目連結當作 `ARTIST` | `Not an artist: <text>`，結束碼 2 |
| 藝人的名稱在 Tidal 上改了 | 區塊保留追蹤當時的名稱（0032）；`track` 印出那一個 |
| 以 0032 追蹤的播放清單（有 `since:` 行） | 不算追蹤：`track` 以結束碼 1 結束，`update` 拒絕它；`track PLAYLIST ARTIST…` 以 `never` 開始新的區塊（0034「Edge cases」） |
| `new --track` 的 `-d` 文字以區塊的提示行結尾 | 使用者的文字就是 `-d` 給的；`render` 寫入它，而下一次讀取以最後一個提示行當作區塊的開頭（0032 AC1） |
| 播放器設了 `tracking_first_months`，而藝人處於 `never` | 範圍由播放器的上限（0034「Setting」）決定，來自它自己的 `app.toml` 與環境，不是 CLI 的；此時 `<range>` 是日期 |
| 沒有新曲目時計時器上的 `update --all` | 不寫入任何東西（決策 12），所以下一次執行會再讀同樣的範圍，每次執行多一天；處於 `never`、整份作品都已在播放清單裡的藝人，每次執行都會被整份讀一遍，直到這次更新的某位藝人有新東西為止。選定藝人可以讓這樣的執行保持簡短 |

<a id="test-plan"></a>
## 測試計畫

紅燈是對存根的斷言失敗（新的計畫被拒絕、新的流程什麼都不送出），沒有 `todo!()`，也沒有編譯錯誤。測試對 0023 的假播放器（`cli/playlist/tests.rs` 中的 `Player`）執行，並給它 `ArtistUpdates` 的回答、`LibraryProgress` 的回報與藝人頁面的回答；它記錄每次 `recv` 的逾時。stderr 是不是終端機是傳給流程的，不是從行程讀取的。

| AC | 測試（檔案 :: 名稱） | 斷言 | 預期的紅燈失敗 |
|---|---|---|---|
| AC1 | `crates/app/src/cli/playlist/tracking/tests.rs` :: `ac1_parse`（表格）、`ac1_refused`（表格） | 計畫與用法錯誤 | 存根 `plan` 拒絕新的形式 |
| AC2 | `crates/app/src/cli/playlist/tracking/tests.rs` :: `ac2_new_tracking`（表格） | 依序的請求、`never` 的描述、拒絕 | `--track` 被忽略 |
| AC3 | `crates/app/src/cli/playlist/tracking/tests.rs` :: `ac3_state`（表格） | stdout、stderr、結束碼 | 什麼都不印 |
| AC4 | `crates/app/src/cli/playlist/tracking/tests.rs` :: `ac4_add_artists`（表格） | 那一次 `EditPlaylist`、讀取的頁面、註記 | 什麼都不送出 |
| AC5 | `crates/app/src/cli/playlist/tracking/tests.rs` :: `ac5_remove_and_stop`（表格） | 寫入、問題、結束碼 | 什麼都不送出 |
| AC6 | `crates/app/src/cli/playlist/tracking/tests.rs` :: `ac6_list`（表格） | 請求的藝人與 since、各行與 JSON、時間範圍、沒有寫入 | 什麼都不送出 |
| AC7 | `crates/app/src/cli/playlist/tracking/tests.rs` :: `ac7_update_all`（表格） | 批次、第二次讀取、經過 `advanced` 的 `EditPlaylist`、訊息 | 什麼都不送出 |
| AC8 | `crates/app/src/cli/playlist/tracking/tests.rs` :: `ac8_update_skip`（表格） | 沒有加入、`EditPlaylist`、訊息 | 什麼都不送出 |
| AC9 | `crates/app/src/cli/playlist/tracking/tests.rs` :: `ac9_failed_artists`（表格） | 加入、只移動其他藝人的日期、訊息、結束碼 1 | 什麼都不送出 |
| AC10 | `crates/app/src/cli/playlist/tracking/tests.rs` :: `ac10_wait_and_progress`（表格） | `recv` 逾時、忽略別的 `id`、靜默、有與沒有終端機時的進度行 | 更新只等 5 秒且什麼都不顯示 |
| AC11 | `crates/app/src/cli/playlist/tracking/tests.rs` :: `ac11_tracking_aware`（表格：edit、fork、list） | 送出的描述、JSON | 整個描述被取代與複製 |
| AC12 | `crates/app/tests/daemon.rs` :: `ac12_tracking_exit_codes` | 執行檔的結束碼與訊息 | 子指令不存在 |
| AC13 | `crates/app/tests/docs.rs` :: `ac13_tracking_commands_documented` + 驗收時閱讀的 zh-TW 副本與 README | 指令、模式與計時器範例在 `daemon.md` 中 | 缺少該節 |

**手動檢查**（即時 Tidal，對一個使用既有工作階段的隔離播放器，用完即丟的播放清單事後刪除）：帶兩位藝人（其中一位作品很多）與 `-d` 的 `new --track`，然後 `track` 與 `track --json`（兩位都是 `never`）；Tidal 網頁播放器中的描述；`track` 加入第三位並 `--remove` 一位；在終端機上對小的那位藝人 `update <the small artist> --list`，帶進度，然後 `--all`，以及 `track` 只對那位藝人顯示今天；對全部藝人 `update --skip` 並計時（假設 A1：沒有 2 分鐘的靜默）；再次 `update --all` 顯示沒有新的東西，區塊維持原樣；`update <the large artist> --from-start --list`；`edit --description` 保留區塊；沒有終端機時 `update … --all 2>log` 讓 `log` 只留下結果；在終端機上 `track --stop`，以及沒有終端機時被拒絕。它印到 shell，所以 PR 引用輸出。

<a id="crate-placement"></a>
## Crate 配置

- `tidal-player`（執行檔），`cli/playlist.rs`：`PlaylistCommand` 新增 `New` 的 `--track`、`Track` 與 `Update`；`Plan` 是它們的計畫；`Session` 新增更新的等待（`UPDATE_IDLE`，由它的 `LibraryProgress` 更新，每次回報都傳給一個回呼）；`edit`、`fork` 與 `list --json` 經過 `tracking`
- `tidal-player`，`cli/playlist/tracking.rs`（新）與 `tracking/tests.rs`：藝人引數、`track` 與 `update` 的流程、選定的藝人、進度行、狀態的各行與 JSON、候選曲目的各行與 JSON。與 0023 一樣對 `Link` 泛型化
- `tidal-player-core`：不變（`tracking::parse`、`user_text`、`render`、`Tracking::advanced`、`LibraryRequest::ArtistUpdates`、`ServerMessage::LibraryProgress`、`item::parse_link` 已存在）。`tidal-player-api`、播放器：不變
- `xtask layering`：不變

<a id="facts-vs-assumptions"></a>
## 事實與假設

事實，來自程式碼（2026-12-16，`master` 在 `05792d7`，v1.5.8）：

- `tracking::parse`、`user_text` 與 `render`（含 `TooLong::Artists`、`TooLong::Characters`）以及 `Tracking::advanced(read, fetched)` 在 `tidal-player-core` 中是公開的；`Tracking { artists: Vec<Tracked> }`、`Tracked { artist: ArtistRef, since: Option<Date> }`；TUI 的寫入都經過它們
- `LibraryRequest::ArtistUpdates { uuid, artists: Vec<Tracked> }` 回答 `LibraryResponse::Updates(Updates { fetched, range_start: Option<Date>, candidates, failed })`；播放器讀取整份播放清單，只讀取被要求的藝人，每位依它自己的 since，使用它自己的 `hide_versions`、`tracking_first_months` 與節流，且只在每位藝人（或播放清單）都失敗時才讓請求失敗。任何客戶端都可以經由 socket 送出它，如 0023 的請求
- 播放器只對提出請求的客戶端送出 `ServerMessage::LibraryProgress { id, done, total }`，每秒最多一次，包含回答之前的最後一次回報（0034 AC7）；更新與它的客戶端的其他音樂庫請求並行
- `PageRequest::Artist(id)` 回答 `PageData::Artist { artist: ArtistRef, … }`：名稱。`item::parse_link` 讀取藝人連結（`Link::Artist`）；`parse_item` 不讀
- `Session::ask` 對每個回答從送出起等待 `REPLY_TIMEOUT`（5 秒），並略過任何其他訊息；0023 測試中的假 `Link` 記錄送出的內容並立即回答
- 帶 `allow_duplicates` 的 `AddToPlaylist` 送出 `onDupes=ADD`；沒有它時適用 Tidal 自己對重複的處理
- 0034 的手動試用（2026-12-15）：兩位藝人從 `never` 起，208 個發行項目，94 秒；其中一位單獨從頭，59 秒；沒有 `429`

假設：

- A1：沒有更新在工作時會 2 分鐘沒有任何回報。回報隨著發行項目被找到與讀完而到來；最長的安靜時段是一連串 `429` 等待（每次最多 30 秒，重試三次），而且那些請求沒有讓任何發行項目讀完，0034 的試用從未遇到。在手動檢查時確認（對所有藝人 `--skip` 並計時）；若靜默接近它，就提高 `UPDATE_IDLE`。2026-12-16 確認成立：對兩位藝人 `--skip`，75 秒處理 325 首曲目；一位藝人從頭讀取，66 秒讀完 250 個發行項目，進度變化之間最長 1.3 秒（日誌為 info 等級，所以沒有計算 `429`）
- A2：只為了名稱而讀取藝人的頁面，對一個指令來說夠便宜（TUI 把它當作頁面開啟約一秒）；不需要更輕的請求

<a id="decisions"></a>
## 決策

使用者於 2026-12-09 回答：

1. **建立**是 0023 的 `new` 加 `--track ARTIST`（可重複）。*（落選：獨立的 `create` 指令，如 issue 最初所寫，與一個幾乎做同樣事的 `new` 並存）*
2. **變更**是一個 `track` 指令：沒有藝人顯示狀態，`ARTIST…` 加入，`--remove` 移除，`--stop` 停止，它在終端機上詢問，沒有終端機時需要 `--yes`，與 `delete` 相同。*（落選：`track` / `untrack`；以 `track --set` 取代整份清單）*

2026-12-09 的草案提出，使用者於 2026-12-09 照提案接受：

4. **0023 的指令尊重區塊**：`edit --description` 只編輯使用者的文字，`fork` 不複製區塊，`list --json` 顯示狀態。*其他選項*：維持 0023 不變（`edit --description` 會抹掉追蹤，`fork` 會產生第二個從同一天起追蹤同樣藝人的播放清單）
7. **沒有作用的操作不是錯誤**（加入已追蹤的藝人、移除沒有追蹤的藝人、停止沒有追蹤的播放清單）：附帶註記並以 0 結束，讓腳本可以重複執行。只有狀態（`track PLAYLIST`）對沒有追蹤的播放清單以 1 結束，當作測試

依 0034 修訂，使用者於 2026-12-16 回答：

3. **失敗的藝人**：其他藝人的曲目被加入且它們的日期移動；失敗的藝人保留它們的日期（0034 決策 10），且結束碼為 1，讓計時器顯示出來。*（原本，針對 0032 的共用日期：日期對每個人都保留。當時落選：移動日期並以 0 結束；在每位藝人都載入之前什麼都不加入）*
5. **等待**：只要播放器回報進度就一直等，2 分鐘沒有任何訊息就放棄（`UPDATE_IDLE`）。*（原本：固定 5 分鐘的 `UPDATE_TIMEOUT`，整份作品的更新可能超過它。落選：固定 5 或 30 分鐘；不設限）*
6. **`update` 必須恰好有 `--all`、`--skip` 與 `--list` 其中之一**：沒有一個是預設，所以打錯字不會加入曲目或移動日期，單獨的 `update` 也不會看起來像做了什麼。`--list` 就是先前草案的 `--dry-run`，改了名稱。*（落選：以 `--dry-run` 為預設；保留 `--dry-run` 這個名稱）*
8. **選定藝人**：`update PLAYLIST ARTIST…` 只更新那些藝人，如 Update 彈出視窗中勾選的列；沒有給定就是每位藝人（*All artists*）。*（落選：一律所有藝人）*
9. **`--from-start`**：這次更新中每位選定的藝人都以 `never` 讀取，如 *Update contents from the start…*。*（落選：從 shell 無法從頭再讀一次）*
10. **`--skip`**：移動日期而不加入，如 `a/s/n` 問題的 `s`。*（落選：只有 `--all` 與 `--dry-run`）*
11. **只在終端機上顯示進度**，在 stderr 就地改寫。*（落選：每次回報一行，永遠如此，會灌滿計時器的記錄；回答之前什麼都不顯示）*

12. **沒有新曲目時不寫入任何東西**，在 `--all` 與 `--skip` 下，與 TUI 的 *No new tracks* 相同（0032、0034）：只有更新找到東西時日期才會移動。*（落選：照樣移動讀取過的藝人的日期，讓計時器不會再讀沒變動的範圍）*

<a id="out-of-scope"></a>
## 不在範圍內

- 以一個指令更新每個追蹤中的播放清單（對 `list --json` 的 `tracking` 寫個腳本就能做到）
- 挑選部分候選曲目（TUI 的頁面可以做）
- 以名稱搜尋藝人（`ARTIST` 是 ID 或連結）
- 把藝人的 since 設為指定的日期
- 防止同一個播放清單同時兩次更新的鎖
- 從 CLI 取消更新（0034 的不在範圍內）；CLI 放棄時不會通知播放器
- 播放器依自己的排程更新（0032 的不在範圍內）

<a id="implementation-notes"></a>
## 實作備註

規格沒有說明之處所做的選擇：

- **引數**：`--remove` 自己帶藝人（`--remove ARTIST…`），與加入用的位置引數 `ARTIST…` 分開，所以 `track PLAYLIST 1 --remove 2` 會被拒絕（`Give the artists to remove after --remove, not before it`）；`PLAYLIST` 要放在 `--remove` 之前，否則會被它當成藝人。規格沒有寫明文字的使用錯誤如下：`--stop takes no artists`、`--remove and --stop cannot be used together`、`--remove needs at least one artist`、`--json only shows the state: it cannot be used with a change`、`--yes only goes with --stop`、`--json only goes with --list`
- **限制**盡早檢查：藝人數量與使用者文字加上提示行（即不含藝人的 `render`，對照 4000 個字元）在 `new --track` 讀取任何頁面之前檢查（加入藝人到播放清單時則先讀取頁面），完整的描述則在知道名稱之後檢查
- **同一種結果的幾則訊息**：沒有新曲目且有藝人失敗時，每種模式都說 `No new tracks for <title> <range>; could not load <names>`（結束碼 1），`--list` 先印出它（空的）輸出。`--list` 有候選曲目又有失敗的藝人時，以 `Could not load <names>` 結尾（沒有「dates kept」：它不寫入任何東西）。數量寫成 `1 track`／`2 tracks` 與 `1 new track`／`2 new tracks`
- **移動日期**時，除了 `EditPlaylist` 失敗之外，第二次讀取標頭失敗，或重寫後的區塊會超過 4000 個字元（日期比 `never` 長），也都回報「未儲存」（結束碼 1，用 `--all` 或 `--skip` 的訊息）。`--all` 的 `Added <N> tracks to <title>` 要等日期儲存後才寫到 stdout
- **進度**：`\r<text>\x1b[K` 就地改寫該行，`\r\x1b[K` 清除它，錯誤之前也會清除；別的 `id` 的回報會被略過，等待時的其他訊息也一樣
- **JSON**：`--list --json` 的 `album` 是專輯標題；`track --json` 是一行。`list --json` 的 `tracking` 對收藏（追蹤）的播放清單一律為 `null`，不論其描述是什麼
- **接縫**：`execute` 接收 `Timing { reply, idle }`（`run` 用 `REPLY_TIMEOUT` 與 `UPDATE_IDLE`，測試用短的值）以及 stderr 是否為終端機；`Plan::New` 多了 `track`，`Plan` 多了 `Track` 與 `Update`
