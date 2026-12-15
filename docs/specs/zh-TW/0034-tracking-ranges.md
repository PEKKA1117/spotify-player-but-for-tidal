[English](../0034-tracking-ranges.md) | 正體中文

<a id="0034--tracking-ranges-one-date-per-artist-whole-catalogues-paced-updates"></a>
# 0034 — 追蹤的時間範圍：每位藝人一個日期、整份作品、節流的更新

- **狀態**：implemented（2026-12-15）；approved 2026-12-15（使用者照草稿接受）；draft 2026-12-15
- **負責人**：tech-lead（主要工作階段）
- **Issue**：[#130](https://github.com/PEKKA1117/spotify-player-but-for-tidal/issues/130)
- **相依於**：0032（implemented：追蹤藝人的播放清單；本規格取代「背景」中列出的部分）、0005（implemented：socket 的訊息）、0006（implemented：音樂庫請求與它們的失敗）、0008（implemented：`app.toml`）、0012（implemented：篩選）、0019（implemented：問題）、0020（implemented：選取）。0033（#126，CLI，approved，尚未實作）在本規格實作後改為依本規格修訂（決策 12）
- **使用者文件**：[`docs/tui.md`](../../tui.md) 的「Artist-tracking playlists」（區塊、*Update contents…*、*Update contents from the start…*、`a/s/n` 問題、進度）；[`docs/config.md`](../../config.md) 的 `tracking_first_months`；`examples/app.toml`；`README.md`；以及它們的 zh-TW 版本

<a id="context"></a>
## 背景

0032 讓追蹤播放清單只有一個基準日 `since:`，而它的首次更新（`since: never`）回溯 `tracking_first_months` 個月（預設 3）。#130 來自一個真實的案例：在新的 MY FIRST STORY 播放清單上設定 `TIDAL_PLAYER_TRACKING_FIRST_MONTHS=108`，提供了 99 首曲目（2017-12-11 → 2026-12-11），而這個樂團在 2017-12 之前的 47 首曲目從未被提供。該次更新一確認，`since:` 就移到取得日期，所以之後再調大設定也沒有任何改變。月數是猜的，對於想收納某位藝人整份作品的新播放清單，以及已經收了該藝人幾首曲目的播放清單，都是錯的。

0032 還有另外三項限制來自共用的基準日：

- **之後才加入的藝人**（*Edit tracked artists…*、*Track in playlist…*）只會得到共用的 `since:` 之後發行的內容
- **失敗的藝人**會損失其他藝人確認的那次更新中的那幾天：`since:` 對所有人一起移動
- **無法只更新單一藝人**，也無法略過：確認時至少要加入一首曲目

長的時間範圍讓第四項限制浮現：更新沒有節流，也不會等待 `429`（0032「邊界情況與錯誤」）。整份作品就是數百個請求。

本規格取代 0032 中的這些部分：區塊的 `since:` 行與決策 14（格式）、決策 2 與 22 與 AC13（時間範圍與設定）、AC4 的時間範圍規則、AC5 的 *Update contents* 項目、AC8 的請求、AC10 的問題與它寫入的基準日，以及「邊界情況與錯誤」中的 `429` 與「數百個發行項目」兩行。0032 的其餘部分維持不變。

<a id="behaviour"></a>
## 行為

<a id="the-state-block"></a>
### 狀態區塊

```
Songs I like from these artists.

[tidal-player] New tracks by the artists below are added by tidal-player. Edit them there, not here.
artist: 5003258 2026-12-08 TryHardNinja
artist: 9320271 never Nico Collins
```

- **提示行**與 0032 相同，不變
- **`artist:` 行**，每位被追蹤的藝人一行，至少一行：藝人的 ID、一個空格、該藝人的 **since**（`YYYY-MM-DD`，為這位藝人上次確認或略過的更新的取得日期，或 `never`）、一個空格，以及名稱。沒有 `since:` 行
- **不讀取 0032 的區塊**（決策 13）：有 `since:` 行的區塊，或有不帶 since 的 `artist:` 行的區塊，都是損壞的，所以它的播放清單不在追蹤中，整份描述顯示為文字。*Track artists…* 會取代它，就像取代任何損壞的區塊一樣（0032）
- **損壞**的情況與 0032 相同（但去掉它關於 `since:` 的規則），另外加上：第二個欄位既不是真實存在的日期也不是 `never` 的 `artist:` 行；任何 `since:` 行
- **上限**：沿用 0032 的（50 位藝人，整份寫出的描述最多 4000 個字元）
- **新藝人從 `never` 開始**：*Track artists…*、*Edit tracked artists…*、*Track in playlist…* 與它的 *New playlist…* 對它們加入的每位藝人寫入 `never`，並保留已被追蹤藝人的 since

<a id="an-artists-range"></a>
### 藝人的時間範圍

每位被追蹤的藝人以它自己的時間範圍讀取：

- **日期**：從那一天起，與 0032 的基準日相同
- **`never`**：沒有下限，也就是整份作品：三份清單的每一頁都讀到結尾。設定了 `tracking_first_months` 時，改為從今天減去那麼多個月起算（0032 的月份運算）。播放清單的內容與時間範圍無關（決策 4）

0032 的 *Update contents* 其餘部分（三份清單、什麼讓發行項目算新的、保留的曲目、捨棄已在播放清單中的曲目、重複、順序）不變。

<a id="actions"></a>
### 動作

自己的追蹤播放清單的動作是 *Update contents…*、*Update contents from the start…*、*Edit tracked artists…*、*Stop tracking*，取代 0032 的。

<a id="the-update-popup"></a>
### Update 彈出視窗

*Update contents…* 開啟 **Update** 彈出視窗，標題為 `Update <title>`：第一列是 *All artists*，接著是依區塊順序的被追蹤藝人，每列右側顯示它的 since（`since 2026-12-08`、`never`）。*Update contents from the start…* 開啟同一個彈出視窗，標題為 `Update <title> from the start`，每列右側都寫 `from the start`。

- `space` 勾選或取消勾選游標所在的藝人（不含 *All artists*）；`/` 篩選（0012）；`Esc` 關閉且不送出任何東西
- `Enter` 更新已勾選的藝人；沒有勾選時，更新游標所在的列：一位藝人，或在 *All artists* 上更新每位藝人
- **只有一位被追蹤的藝人**：不開彈出視窗；動作直接更新該藝人
- **From the start**：請求只在這次更新中把選定的藝人的 since 設為 `never`；在更新被確認或略過之前，區塊不會改變

<a id="running-an-update"></a>
### 執行更新

- 請求帶有播放清單與選定的藝人，每位附上它的 since（from the start 時為 `never`）。沒有選定的藝人不會被讀取，它們的 since 也不變
- 先是與 0032 相同的 `Looking for new tracks for <title>…`，之後隨著播放器回報進度，改為 `Looking for new tracks for <title>… <done>/<total> releases`：`done` 是已讀完曲目的發行項目數，`total` 是目前為止找到的新發行項目數（讀取清單時它會增加）。播放器每秒最多回報一次，而且只回報給提出請求的客戶端
- **回應**沿用 0032 的，文字如下：`<date>` 是選定藝人的時間範圍中最早的第一天；當其中任何一位沒有下限時，時間範圍就是 `all releases`：
  - `No new tracks for <title> since <date>` / `No new tracks for <title> in all releases`
  - New tracks 頁面的標題：`New tracks for <title> · <N> tracks · since <date>` / `· all releases`

<a id="pacing-and-429"></a>
### 節流與 `429`

只有更新會被節流；其他每種請求維持原樣。

- **節流**：整次更新（它的清單、它的發行項目的曲目與播放清單的載入）共用一個節流器：同時進行中的請求最多 **4** 個，而且每個請求的開始，至少在前一個請求開始之後 **250 ms**
- **`429`**：節流器在等待期間停止開始新的請求，然後被拒絕的請求再送出一次。等待的時間是回應中以秒為單位的 `Retry-After`，最多 30 秒；沒有的話依序為 2 秒、4 秒、8 秒。同一個請求第 4 次被拒絕就失敗，它的藝人成為失敗的藝人（0032）。其他失敗不重試
- 失敗的藝人保留它的 since（見下文），所以下次更新會再讀它的時間範圍
- **與其他請求並行**：更新不在它的客戶端的音樂庫請求佇列中等待，也不擋住它（0006「Talking to the player」一次回答一個客戶端的一個請求）：更新期間開啟的頁面照常載入

<a id="the-new-tracks-pages-confirm"></a>
### New tracks 頁面的確認

`u`（`ConfirmUpdate`）：

- **有選取時**：加入選取的曲目，與 0032 相同
- **沒有選取時**：詢問 `Add all <N> tracks to <title>, skip them all, or cancel? (a/s/n)`，`N` 是顯示的列數。`a` 加入它們（0032 的 `y`）；`s` 什麼都不加入，只改寫區塊；`n` 或 `Esc` 不送出任何東西。不論 `confirm_removals` 為何都會詢問這個問題，就像 0032 的問題一樣
- **區塊**（加入之後，或 `s` 時立即）：重新讀取播放清單的標頭，並依它改寫區塊（使用者的文字與藝人採用它們當時的內容），其中這次更新**讀取過**的每位藝人（有被要求且沒有失敗）的 since 設為**取得**日期。沒有被要求的藝人、失敗的藝人，以及期間新加入的藝人，保留它們原本的；期間被移除的藝人維持被移除
- **訊息**：`Added <N> tracks to <title>`（0032）、`Skipped <N> tracks for <title>`；加入之後改寫失敗是 0032 的 `Added <N> tracks to <title>, but its update date was not saved`，略過之後則是 `The update date of <title> was not saved`；屆時區塊已消失或損壞，則是 0032 的 `…; it no longer tracks artists`。`a` 或 `s` 之後，頁面如 0032 AC10 一樣關閉並離開歷程

<a id="setting"></a>
### 設定

`tracking_first_months`（`app.toml`、`TIDAL_PLAYER_TRACKING_FIRST_MONTHS`）：1–120 的整數，**預設為未設定**。未設定時，處於 `never` 的藝人（或從頭更新的）會讀取它的整份作品；設定後，最多讀取那麼多個月。它不再適用於有日期的藝人。超出範圍的值仍是 0008 的設定錯誤，而為 0032 寫的檔案仍可載入（決策 7）。

<a id="keys"></a>
### 按鍵

- Update 彈出視窗的按鍵說明列：`space` `check / uncheck`、`enter` `update`、`esc` `cancel`
- 沒有新的指令：`u` 仍是 `ConfirmUpdate`；`a/s/n` 按鍵是問題自己的，如同 `y/n` 一樣

<a id="acceptance-criteria"></a>
## 驗收條件

- **AC1** — 區塊（`tracking::parse`、`render`、`user_text`，表格）：上面的範例可來回轉換；處於 `never` 與處於日期的藝人；每種新的損壞形式（錯誤的 since、`2026-02-30`、有名稱但缺少 since、帶日期與帶 `never` 的 0032 區塊、任何位置的 `since:` 行）在 `parse` 中給出整份文字與 `None`，在 `user_text` 中給出提示行之前的文字；0032 的其他損壞形式（沒有 ID 的 `artist:`、沒有藝人、多出的一行、之後的一行）仍是損壞；名稱以 `never` 或日期開頭的藝人照該名稱讀取；帶日期的行在 50/51 位藝人與 4000/4001 個字元的上限
- **AC2** — 推進（`Tracking::advanced(read, fetched)`，表格）：被讀取的藝人的 since 變成 `fetched`；其他藝人保留它們的，包含 `never`；在 `read` 中但未被追蹤的 ID 被忽略；順序與名稱不變
- **AC3** — 時間範圍（`tracking::range_start(since, cap, fetched)` 與帶 `Option<Date>` 的 `is_new`，表格）：日期給出它自己，不論有沒有上限；沒有上限的 `never` 給出 `None`；有上限的 `never` 給出 `fetched` 減去上限；`None` 的 `is_new` 接受任何 `releaseDate` 的發行項目，只要它的 `streamStartDate` 不晚於取得日期，且仍拒絕沒有 `releaseDate` 的
- **AC4** — 取得（`tidal-player-api`，錄製的測試資料）：每位藝人以它自己的時間範圍讀取；`None` 的藝人把每份清單翻到結尾（一個少於 50 筆的頁面，或已達總數），並請求每個發行項目的曲目；有上限時如 0032 一樣停止；`Updates.range_start` 是最早的時間範圍起點，當有任何一位沒有下限時為 `None`；只讀取被要求的藝人
- **AC5** — 節流（`tidal-player-api::library::pace`，假時鐘）：同時進行中的請求不超過 4 個；每次開始至少在前一次開始之後 250 ms；請求結束就釋放它的位置
- **AC6** — `429`（節流器單元表格 + 錄製的測試資料）：`Retry-After: 3` 等待 3 秒，`Retry-After: 90` 等待 30 秒，沒有則等 2、4、8 秒；等待期間沒有請求開始；第 4 次 `429` 使請求失敗，它的藝人列在 `failed` 中，而其他藝人的候選曲目照常回傳；`5xx` 不重試
- **AC7** — 進度：音樂庫客戶端在找到與讀完發行項目時回報 `(done, total)`，播放器只對提出請求的客戶端、每秒最多一次送出 `ServerMessage::LibraryProgress { id, done, total }`，包含回應之前的最後一次回報；更新與客戶端的其他音樂庫請求並行，所以更新期間要求的頁面會先得到回應；TUI 的訊息列對有那個 `id` 的更新顯示 `… <done>/<total> releases`，並忽略其他的
- **AC8** — Update 彈出視窗（表格）：標題、*All artists* 然後是帶有它們 since 的藝人；`space` 作用在藝人上而不是 *All artists*；`Enter` 在有勾選時、在藝人列上沒有勾選時，以及在 *All artists* 上；`/` 與 `Esc`；只有一位被追蹤的藝人時不開啟彈出視窗並直接送出請求；*from the start* 把每位選定的藝人以 `never` 送出，並讓區塊維持原樣
- **AC9** — 動作（表格）：自己的追蹤播放清單提供 *Update contents…*、*Update contents from the start…*、*Edit tracked artists…*、*Stop tracking*，取代 0032 的；*Track artists…*、*Edit tracked artists…*、*Track in playlist…* 與 *New playlist…* 對加入的藝人寫入 `never`，並保留其他藝人的 since
- **AC10** — 確認（表格）：有選取時按 `u` 與 0032 相同；沒有選取時以顯示的數量詢問 `a/s/n` 問題；`a` 先加入全部再改寫區塊；`s` 不送出 `AddToPlaylist`，只送出一次 `EditPlaylist`；`n`／`Esc` 不送出任何東西；改寫會重新讀取標頭，且只把被讀取的藝人移到取得日期（失敗的、沒有被要求的與新加入的保留它們的）；每種結果的訊息；`a` 與 `s` 關閉頁面並把它從歷程中移除
- **AC11** — 文字（表格）：回應的訊息與頁面標題，涵蓋有日期的時間範圍、沒有下限的時間範圍，以及混合的藝人（最早的日期，或 `all releases`）
- **AC12** — 設定：`tracking_first_months` 預設為未設定；1–120 設定上限；超出範圍是 0008 的錯誤；`TIDAL_PLAYER_TRACKING_FIRST_MONTHS` 可覆寫它；`examples/app.toml` 把它以註解顯示；播放器把 `Option<u32>` 傳給音樂庫客戶端
- **AC13** — 繪製與文件：80 × 24 下 Update 彈出視窗、from the start 的彈出視窗，以及帶有 `all releases` 的 New tracks 頁面的快照；`ac17_no_panic_any_size` 新增該彈出視窗；`docs/tui.md` 與 `docs/config.md` 描述上述內容，`examples/app.toml` 相符，zh-TW 版本相符；0032 在本規格取代它的地方指向這裡

<a id="edge-cases--errors"></a>
## 邊界情況與錯誤

- **以 0032 追蹤的播放清單**：升級後它不在追蹤中；它的描述把舊區塊顯示為文字，*Track artists…*（舊的藝人不會預先勾選）會寫入一個 `never` 的新區塊。發行說明會這麼說明，並說明如何重新開始
- **很大的首次更新**：以每秒 4 個計，數百個請求要花上幾分鐘。進度顯示它正在運作；其他按鍵仍可使用；離開頁面不會停止它（0032）。回應不論何時到來都會開啟頁面
- **長時間更新中連線中斷**：如 0032，更新被遺忘，它的頁面不會開啟；區塊不變
- **同一個發行項目在兩位藝人的時間範圍中**：只取得一次（0032），在 `total` 中只算一次
- **數百首候選曲目**：一個頁面；`a` 以每批 100 首加入（0006 AC7）
- **播放清單載入遇到 `429`**：如同更新中的任何請求一樣重試；重試之後仍失敗則整個更新失敗（0032：播放清單載入失敗則請求失敗）
- **每位選定的藝人都失敗**：更新如 0032 一樣失敗；不寫入任何東西
- **`s` 搭配保留的篩選**：`N` 是顯示的列數；因為沒有加入任何東西，略過時不論顯示什麼，日期的移動方式都相同
- **更新期間藝人被從區塊中移除**（在另一台裝置上）：改寫不會把它帶回來
- **Tidal 的限制比節流更嚴格**：`429` 的等待會吸收它；更新比較慢，但不會出錯
- **不同發行版的 TUI 與常駐程式**：請求的形狀改變了，所以它們無法一起執行更新；發行說明會說明升級後要重新啟動常駐程式，如同任何協定的變更

<a id="test-plan"></a>
## 測試計畫

每個測試都以它的條件命名。紅燈是對存根本體的斷言失敗（新的 `parse` 分支找不到區塊、`advanced` 傳回它的輸入、`range_start` 傳回給它的日期或 `fetched`、節流器讓所有東西通過、彈出視窗沒有開啟、`s` 什麼都不做）；沒有 `todo!()`，也沒有編譯錯誤。

| AC | 測試（檔案 :: 名稱） | 斷言 | 預期的紅燈失敗 |
|----|---------------------|------|----------------|
| AC1 | `crates/core/src/tracking/tests.rs` :: `ac1_block_with_dates`（表格） | 來回轉換、損壞形式（包括 0032 的區塊）、上限 | 存根讀不到帶日期的 `artist:` 行 |
| AC2 | `crates/core/src/tracking/tests.rs` :: `ac2_advanced`（表格） | 只有被讀取的藝人移動 | 存根傳回它的輸入 |
| AC3 | `crates/core/src/tracking/tests.rs` :: `ac3_artist_range`（表格） | 日期、`never`、上限；帶 `None` 的 `is_new` | 存根永遠給出上限的日期 |
| AC4 | `crates/api/tests/tracking.rs` :: `ac4_fetch_ranges`（表格，wiremock + 測試資料） | 每位藝人的時間範圍、翻到結尾、`range_start` | 存根在第一頁就停止 |
| AC5 | `crates/api/src/library/pace.rs` :: `ac5_pacing`（假時鐘） | 進行中 ≤ 4、開始之間 250 ms | 存根讓每個請求同時開始 |
| AC6 | `crates/api/src/library/pace.rs` :: `ac6_retry_waits`（表格）+ `crates/api/tests/tracking.rs` :: `ac6_rate_limited_artist` | 等待、上限、第 4 次拒絕、`5xx` | 存根從不重試 |
| AC7 | `crates/api/tests/tracking.rs` :: `ac7_progress_reports` + `crates/app/src/player/runtime/tests.rs` :: `ac7_progress_forwarded`、`ac7_update_beside_other_requests` + `crates/core/src/ui/tracking/tests.rs` :: `ac7_progress_message` | 回報、限流、只給提出請求的客戶端、不排隊、訊息列 | 沒有送出任何回報 |
| AC8 | `crates/core/src/ui/tracking/tests.rs` :: `ac8_update_popup`（表格） | 列、按鍵、請求、一位藝人、from the start | 動作送出舊的請求 |
| AC9 | `crates/core/src/ui/tracking/tests.rs` :: `ac9_actions_and_new_artists`（表格） | 動作；加入的藝人寫入 `never` | 舊的動作清單 |
| AC10 | `crates/core/src/ui/tracking/tests.rs` :: `ac10_confirm_or_skip`（表格） | 問題、`a`、`s`、`n`、改寫、訊息 | 舊的 `y/n` 問題 |
| AC11 | `crates/core/src/ui/tracking/tests.rs` :: `ac11_range_texts`（表格） | 訊息與標題 | 舊的 `since <date>` 文字 |
| AC12 | `crates/app/src/config/tests.rs` :: `ac12_tracking_first_months_cap`（表格）+ `crates/app/tests/examples.rs` 的預設值檢查 | 未設定的預設值、範圍、環境變數 | 預設 3 |
| AC13 | `crates/app/src/tui/render/tests.rs` :: `ac13_update_popup_80x24`、`ac13_update_popup_from_start_80x24`、`ac13_new_tracks_all_releases_80x24`、`ac17_no_panic_any_size`（新增列）+ `crates/app/tests/docs.rs` :: `ac13_tracking_ranges_documented` | 畫面、尺寸、文件 | 存根的繪製沒有彈出視窗；文件尚未更改 |

驗收時手動檢查，在 tmux 中對 live API 進行，使用事後刪除的臨時播放清單：追蹤兩位藝人，其中一位的作品很多；*Update contents…* → *All artists* 顯示進度並開啟帶有 `all releases` 的頁面；`u` → `s`，區塊顯示兩位藝人都在今天；只對作品多的那位 *Update contents from the start…*；記下有沒有出現 `429`、它的 `Retry-After`，以及更新花了多久（假設 A6）；對兩列按 `s c` 再按 `u` 就把它們加入；*Edit tracked artists…* 加入第三位，處於 `never`。

<a id="crate-placement"></a>
## Crate 配置

- `tidal-player-core::tracking`：`Tracking { artists: Vec<Tracked> }`、`Tracked { artist: ArtistRef, since: Option<Date> }`；`parse` 只讀新格式（決策 13），`render` 寫新格式；`Tracking::advanced`；`range_start(since, cap, fetched) -> Option<Date>`；`is_new(release, stream_start, range_start: Option<Date>, fetched)`
- `tidal-player-core::library`：`LibraryRequest::ArtistUpdates { uuid, artists: Vec<Tracked> }`；`Updates.range_start: Option<Date>`
- `tidal-player-core::protocol`：`ServerMessage::LibraryProgress { id, done: u32, total: u32 }`
- `tidal-player-api::library::pace`（新增）：節流器（進行中的上限、間隔、`429` 的等待）在時鐘接縫（seam）之後，以及純的等待規則（`Retry-After` 或退避的步驟）。Tidal 送出 `Retry-After` 時，`429` 錯誤會帶著它
- `tidal-player-api::library::updates`：每位藝人的時間範圍、無下限的翻頁、每個請求都經過節流器、進度透過呼叫者傳入的回呼；`cap: Option<u32>` 取代 `first_months`
- `tidal-player`（執行檔）：`config`/`settings` 的 `tracking_first_months: Option<u32>`；`player/runtime` 把進度轉送給提出請求的客戶端，每秒最多一次；`tui/render` 繪製 Update 彈出視窗
- `tidal-player-core::ui::tracking`：Update 彈出視窗、兩個動作、`a/s/n` 問題、經過 `advanced` 的改寫、進度訊息
- `xtask layering`：沒有改變

<a id="facts-vs-assumptions"></a>
## 事實與假設

已驗證（0032「事實」，2026-12-08）：三份清單依 `releaseDate` 由新到舊，而發行項目的日期來自找到它的清單，不是來自它的曲目。已驗證（程式碼，2026-12-15）：音樂庫客戶端的請求都沒有節流或重試，`429` 顯示為 `Tidal answered 429: try again in a moment`（0006）。

仍是假設：

- A6：Tidal 對播放器所用 API 的速率限制未知，它的 `429` 是否帶有 `Retry-After` 也未知。每秒 4 個請求、最多 4 個同時進行，是低於其他客戶端回報的限制的猜測。在手動試用時檢查（大型藝人的整份作品）；若出現 `429` 就收緊。**2026-12-15 已檢查**（手動試用，正式的節流設定，以 debug 記錄每個 `429`）：兩位藝人從 `never` 開始（LiSA、Excel ⭑.ᐟ），208 個發行在 94 秒內讀完；之後只對 LiSA 從頭更新，59 秒：沒有出現 `429`，所以它是否帶 `Retry-After` 仍然未知；節流維持不變
- 0032 的 A1（第一頁之後的順序）在 2026-12-09 成立；無下限的讀取現在每一頁都依賴它，而不只是前幾頁

<a id="decisions"></a>
## 決策

使用者於 2026-12-15 在設計 #130 時回答：

1. **每位藝人一個日期**，放在區塊中（`artist: <id> <since> <name>`），沒有共用的 `since:`。*（落選：一個共用的 `since:` 與只有首次更新的規則，格式不變；只對之後加入的藝人使用 `never` 標記）*
2. **依要求讀取整份作品**：*Update contents from the start…*，每位選定的藝人在一次更新中處於 `never`。*（落選：在 Tracked artists 彈出視窗中為每位藝人設定的第三個 since 值 `all`）*
3. **`tracking_first_months` 保留為可選的上限**，預設未設定，只適用於沒有下限的時間範圍。*（落選：移除並以警告忽略；移除並當作未知而拒絕，這會讓在 `app.toml` 中設了它的播放器無法啟動）*
4. **`never` 代表整份作品；從不查看播放清單。** 播放清單中的一首曲目，並不能說明使用者想要該藝人較舊曲目中的哪些：在開始追蹤之前很久、偶然找到並加入的一首，會切掉它之前的所有東西。*（落選：從播放清單中該藝人最新的曲目起算，依專輯 ID 對照藝人的清單；播放清單中有該藝人的曲目時從今天起算，在開始追蹤時或首次更新時固定下來）*
5. ***Appears on* 讀得和其他清單一樣遠**：無下限的時間範圍沒有特別處理；`tracking_first_months` 是煞車。*（落選：*Appears on* 固定使用較短的時間範圍；無下限時略過它）*
6. **不加入而略過**：沒有選取時的 `u` 詢問 `a/s/n`（全部加入、全部略過、取消）。*（落選：另設有自己的 `y/n` 的 `DismissUpdate` 指令）*
7. **節流與 `429`**：每次更新一個節流器，同時進行 4 個，開始之間 250 ms，`Retry-After`（≤ 30 秒）或 2/4/8 秒，重試 3 次。這個請求是有界限的批次，因此在這裡偏離 0006 的「從不在迴圈中重試」。*（落選：沒有節流，`429` 如 0032 一樣使藝人失敗）*
8. **進度**：`LibraryProgress` 送給提出請求的客戶端，顯示在訊息列。*（落選：直到回應前都只有一則訊息）*
9. **更新部分藝人**：Update 彈出視窗，*All artists* 排第一。*（落選：永遠更新所有藝人）*
10. **失敗的藝人保留它的 since**；其他藝人移動。*（落選：0032 共用的移動，會略過失敗藝人的那幾天）*
11. **規格**：寫一份新的規格，指名它取代 0032 的哪些部分，而不是改寫 0032，後者仍是 v1.5.7 的紀錄
12. **與 #126 的順序**：本規格先實作；0033 隨後在 CLI 實作之前，依它的區塊、請求與每位藝人的日期修訂
13. **不相容 0032 的區塊**（使用者，2026-12-15，在 S1 的驗收者發現讀取它會誤讀以 `never` 開頭的藝人名稱之後）：0032 的區塊是損壞的，播放清單要手動重新追蹤。*（落選：讀取它並把 `since:` 套用到每位藝人，以名稱的第一個字或 `since:` 行的位置分辨兩種格式）*

<a id="out-of-scope"></a>
## 不在範圍內

- CLI：[0033](0033-tracking-commands.md)，在本規格之後修訂（決策 12）
- 為每首曲目記住顯示了但沒有挑選的內容（0032 的決策 3 仍成立）
- 對更新以外的任何請求節流或重試
- 取消正在執行的更新
- 節流的設定

<a id="implementation-notes"></a>
## 實作備註

- *New tracks* 頁面的標頭（`Header::NewTracks`）帶有這次更新讀取到的藝人 ID（被要求且沒有失敗的）；`ConfirmUpdate` 的改寫把它們傳給 `Tracking::advanced`，所以新加入或沒有被要求的藝人保留它們的 since。
- 音樂庫客戶端接受 `cap: Option<u32>`（`LibraryClient::request`，以及帶進度回呼的 `request_with_progress`）；除非設定了 `tracking_first_months`，播放器的 `LibrarySettings::first_months` 是 `None`。
- 範圍的第一天算在內：since 為 `2026-12-31` 的藝人會讀到那天發行的作品，和 0032 的基準一樣（`is_new` 的 `>=`）。
- 節流器把 `429` 看成回應本身，連同它的標頭，並從那裡讀 `Retry-After`（整數秒；其他寫法都當作沒有 `Retry-After`）。`Retry-After: 0` 會立刻重送請求。第 4 次被拒後，`429` 一如以往成為這個請求的錯誤（`Tidal answered 429: try again in a moment`）。請求在等待 `429` 時會讓出它在 4 個同時進行名額中的位置；這段等待會擋住所有請求的開始。
- 進度：`total` 在任一藝人或清單第一次找到某個新作品時加一，`done` 在讀完某個作品最後一頁曲目時加一；失敗的作品永遠不算完成。播放器在距上次送出的回報至少 1 秒後才送下一則；更早到的回報先保留（較晚的會取代它），在下一則允許送出的回報時或在回覆之前送出。播放器沒有計時器，所以更新本身在等待時（`429`）保留的回報也可能跟著等。
- 更新在客戶端的佇列之外執行：runtime 依客戶端與請求 ID 記錄它，而不是放進佇列；客戶端離開時，它的更新與佇列一起被丟棄。
- 播放器的 socket hub 新增 `progress_library`（`ipc/server.rs`），把 `LibraryProgress` 送給單一客戶端，如同 `reply_library` 送出回覆。
