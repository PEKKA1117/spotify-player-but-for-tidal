[English](../0032-artist-tracking.md) | 正體中文

<a id="0032--artist-tracking-playlists"></a>
# 0032 — 追蹤藝人的播放清單

- **狀態**：implemented (2026-12-09)；approved 2026-12-08（使用者照提案接受決策 14–22，並要求實作）；draft 2026-12-08
- **部分由此取代**：[0034](0034-tracking-ranges.md)（#130）：區塊的 `since:` 行、首次更新的時間範圍與 `tracking_first_months`、*Update contents* 動作與請求、確認的問題與基準日，以及節流；被取代的行已標示
- **負責人**：tech-lead（主要工作階段）
- **Issue**：[#125](https://github.com/PEKKA1117/spotify-player-but-for-tidal/issues/125)（CLI 對應的是 [#126](https://github.com/PEKKA1117/spotify-player-but-for-tidal/issues/126)）
- **相依於**：0006（implemented：頁面、動作彈出視窗、播放清單選擇器、藝人的清單、隱藏版本的字詞、整份清單的載入）、0008（implemented：`app.toml`、按鍵對應、按鍵說明）、0012（implemented：篩選）、0013（implemented：按鍵提示）、0019（implemented：`y/n` 問題、`confirm_removals`）、0020（implemented：選取）、0022（implemented：自己播放清單的動作、頁面標題下的描述、`EditPlaylist`）、0028（implemented：*Collected Tracks*，它不是 Tidal 播放清單）、0031（implemented：排序視窗）
- **使用者文件**：[`docs/tui.md`](../../tui.md) 新增「Artist-tracking playlists」，並在「Actions」下新增這些動作；[`docs/config.md`](../../config.md) 新增 `tracking_first_months` 與 `ConfirmUpdate` 指令；`examples/app.toml`、`examples/keymap.toml`；`README.md`；以及它們的 zh-TW 版本

<a id="context"></a>
## 背景

Tidal 沒有能追蹤藝人的播放清單：要讓播放清單收著某位藝人的新歌，使用者得逐一查看每位藝人的頁面，找出自上次以來發行了什麼，再手動加入，藝人只是客串參與的歌曲也包含在內。本規格把這件事做成客戶端的功能：自己的播放清單可以**追蹤**藝人，它的動作新增 **Update contents**，會找出被追蹤藝人在播放清單上次更新之後發行的曲目，並以頁面開啟供挑選。挑選的曲目以一次寫入加入。

狀態（哪些藝人，以及從何時起算）必須放在每台裝置都看得到的地方，而播放器本身沒有伺服器。決策 1 把它放進播放清單的 Tidal 描述，並以白話的提示說明，所以它會隨播放清單同步，也會隨播放清單一起消失。

tidalt 沒有類似的功能。

<a id="behaviour"></a>
## 行為

<a id="tracking-state-in-the-description"></a>
### 描述中的追蹤狀態

追蹤中的播放清單，其描述以一個**狀態區塊**結尾：

```
Songs I like from these artists.

[tidal-player] New tracks by the artists below are added by tidal-player. Edit them there, not here.
since: 2026-12-08
artist: 5003258 TryHardNinja
artist: 9320271 Nico Collins
```

- **提示行**以 `[tidal-player] ` 開頭，也是區塊的開頭。區塊是從**最後一個**這樣的行到描述結尾的全部內容；在它之前的內容（不含隔開兩者的空行）是**使用者的文字**，可以是空的
- **`since:`**，下一行，是**基準日**：`YYYY-MM-DD`，上次確認更新的那一天，第一次更新之前為 `never`
- **`artist:` 行**，每位被追蹤的藝人一行，至少一行：藝人的 ID、一個空格，以及被追蹤時它的名稱（顯示在 TUI 中，在 Tidal 自己的應用程式中也讀得懂；從不用來取得任何東西）
- 提示行之後的**其他任何內容**（缺少或拼錯的 `since:`、無效的日期、沒有 ID 的 `artist:` 行、沒有藝人、多出的行）都會使區塊**損壞**：該播放清單視為沒有追蹤，整份描述都當作文字顯示，也不會回報成錯誤。在它上面寫入的區塊（*Track artists…*）會取代從它的提示行起的所有內容，並把它之前的文字保留為使用者的文字（決策 1）
- **上限**：最多追蹤 50 位藝人，整份描述最多 4000 個字元（Tidal 接受 4000，8000 則以 `500` 拒絕，見「事實與假設」）。會超過任一上限的變更，在送出任何東西之前就被拒絕：`Too many artists to track in <title> (at most 50)`，或 `The description of <title> would be too long`
- 行以 `\n` 分隔；讀取時忽略它前面的 `\r` 與行尾的空格

只有**自己的**播放清單（0006：`creator.id` 是使用者）會被讀取區塊；收藏（追蹤）的播放清單的描述照原樣顯示，而 *Collected Tracks* 沒有描述。

<a id="marks"></a>
### 標記

- **音樂庫的 Playlists 視窗**：追蹤中的播放清單，其列在標題之前以 `↻ ` 開頭（篩選（0012）與依名稱排序（0031）看到的是不含它的標題）
- **播放清單頁面的標題**在其他部分之後新增 `tracking <names>`：`Weekly finds · 12 tracks · 41:07 · tracking TryHardNinja, Nico Collins`；超過三位藝人時為 `tracking 7 artists`
- **標題下的描述**（0022）只有使用者的文字；沒有使用者的文字時就沒有描述列。損壞的區塊和任何描述一樣，當作文字的一部分顯示

<a id="actions"></a>
### 動作

在自己播放清單的列或頁面上（0022 的 *Rename…* 出現的任何地方），放在 *Make public*/*Make private* 之後、*Delete playlist* 之前：

- **未追蹤**（沒有區塊，或區塊損壞）：*Track artists…*
- **追蹤中**：*Update contents*、*Edit tracked artists…*、*Stop tracking*

在藝人的列或頁面上，放在 *Go to radio* 之後：*Track in playlist…*。

收藏（追蹤）的播放清單、*Collected Tracks* 與其他每一種列都不提供這些（決策 7）。

<a id="picking-artists-track-artists-edit-tracked-artists"></a>
### 挑選藝人（*Track artists…*、*Edit tracked artists…*）

兩者都開啟 **Tracked artists** 彈出視窗：一份核取清單，先是播放清單被追蹤的藝人（已勾選，依區塊的順序），接著是使用者收藏、但未被追蹤的藝人（未勾選，依音樂庫的順序），整份載入的方式和播放清單選擇器載入它的清單相同。`space` 勾選或取消勾選游標所在的列，`/` 如同任何清單一樣篩選（0012），`Enter` 儲存，`Esc` 關閉且不送出任何東西。

- **儲存**時寫入描述一次（`EditPlaylist`）：使用者的文字，接著是一個區塊，內含依彈出視窗順序的已勾選藝人，以及相同的 `since:`（原本沒有追蹤的播放清單為 `never`）。訊息列顯示 `Tracking 3 artists in <title>`
- 儲存時**什麼都沒勾選**等同 *Stop tracking*，並附上它的問題（見下文）
- 儲存時**沒有任何改變**則不送出任何東西並關閉

<a id="track-in-playlist"></a>
### *Track in playlist…*

從藝人出發：*Add to playlist…* 的播放清單選擇器（0006 AC14：自己的播放清單，*New playlist…* 排第一）開啟，標題為 `Track <artist> in`。

- **一份播放清單**若未在追蹤，就開始追蹤該藝人（`since: never`）；已在追蹤的，則把該藝人附加到它的區塊中，`since:` 不變。一次寫入（`EditPlaylist`）；訊息列顯示 `Tracking <artist> in <title>`
- **已追蹤該藝人的播放清單**不送出任何東西：`<title> already tracks <artist>`
- **New playlist…** 開啟 0022 的 *New playlist* 彈出視窗，並以藝人的名稱作為名稱；它以只含區塊（`since: never`、該藝人）的描述建立（`CreatePlaylist`）。輸入的描述（如果有）是區塊上方的使用者文字

<a id="update-contents"></a>
### *Update contents*

1. 訊息列顯示 `Looking for new tracks for <title>…`，頁面留在原處：在有東西可顯示之前不會開啟任何頁面。其他按鍵仍可使用；同一份播放清單在執行期間再次 *Update contents*，會顯示 `Already looking for new tracks for <title>`
2. **播放器**找出候選曲目（決策 2、4、6、15）：
   - **時間範圍**：從基準日（`since:`）起算，或當它是 `never` 時，從今天減去 `tracking_first_months` 個月起算（`app.toml`，預設 3；日期夾在該月的天數內）。「今天」是播放器的 UTC 日期，回應會把它當作**取得**日期帶回
   - **發行項目**：對每位被追蹤的藝人，三份清單，各自由新到舊：藝人的專輯、藝人的 EP 與單曲，以及藝人的 *Appears on*（`filter=COMPILATIONS`）。每份清單一次讀取 50 筆的頁面，讀完第一個最後一筆發行項目早於時間範圍的頁面後停止，或讀到清單結尾為止。一個發行項目在它的 `releaseDate` 不早於時間範圍的第一天、且它的 `streamStartDate`（如果有）不晚於取得日期時為**新的**（預告為之後才發行的項目暫不提供）
   - **曲目**：每個新發行項目的曲目，整張專輯。當被追蹤的藝人在**曲目的**藝人之中（主要或客串；這會排除藝人所參與的合輯上的其他歌曲）、可以串流，且它的標題或版本不含任何隱藏版本的字詞（`hide_versions`，0006）時，曲目保留。混音版會保留
   - **已經在清單中**：載入整份播放清單的曲目；曲目的 ID **或 ISRC** 已在播放清單中者捨棄
   - **重複**：跨所有藝人與清單，每個曲目 ID 與每個 ISRC 只留一個候選；兩者 ISRC 相同時，保留較早發行項目的那個（單曲的曲目先於重複收錄它的專輯），再來是曲目 ID 較小的
   - **順序**：最新的發行項目在前；同一個發行項目內，依專輯的順序
   - **藝人彼此獨立**：請求失敗的藝人會被略過並在回應中指名；其他藝人照常提供。播放清單載入失敗則整個更新失敗
3. **回應**：
   - **有候選曲目**：開啟 **New tracks** 頁面（見下文）。有失敗的藝人時，訊息列也會顯示 `Could not load <names>`
   - **沒有，也沒有失敗**：`No new tracks for <title> since <date>`（時間範圍的第一天）；不開啟頁面
   - **沒有，但有些失敗**：`No new tracks for <title>; could not load <names>`；不開啟頁面
   - **所有藝人都失敗，或播放清單失敗**：失敗，以任何失敗的頁面顯示的方式，顯示在訊息列；不開啟頁面

<a id="the-new-tracks-page"></a>
### New tracks 頁面

一個頁面（決策 9），標題為 `New tracks for <title> · <N> tracks · since <date>`，有一個曲目視窗，其列顯示標題、藝人、專輯，並以發行日期（`2026-11-28`）取代長度。它和其他任何清單一樣是一份清單：

- **移動、播放與加入佇列**：和任何曲目清單相同（`Enter` 從選取的曲目開始播放顯示的曲目、`Z`、動作彈出視窗）
- **篩選**（0012）、**排序**（0031，曲目的按鍵；`S D` 在這裡沒有日期）與**選取**（0020，`s c`、`s m`、`s a`……）的作用都和其他地方相同
- **`u`（`ConfirmUpdate`）**把曲目加入播放清單並把基準日往前移（決策 3、18）：
  - **有選取時**：依顯示的順序，一次加入選取的曲目
  - **沒有選取時**：詢問 `Add all <N> tracks to <title>? (y/n)`，`N` 是顯示的列數（保留的篩選會縮小它）；`y` 加入它們
  - **之後**：一次 `AddToPlaylist`（0006 AC7：每批 100 首，`412` 重試一次），成功之後再一次 `EditPlaylist`，把區塊改寫成 `since:` 設為**取得**日期（決策 21），藝人與使用者的文字則採用它們現在在播放清單描述中的內容。訊息列顯示 `Added <N> tracks to <title>`，頁面如同按 `Esc` 一樣關閉（回到歷程中的上一頁），並從歷程中移除，所以不能被確認兩次，而播放清單的頁面會重新取得
- **離開**頁面（`Esc`、歷程、另一個頁面）不會加入任何東西，也不會移動任何東西；歷程的往回與往前會回到它，列和離開時一樣，直到確認，或同一份播放清單新的 *Update contents* 取代它為止

<a id="stop-tracking"></a>
### *Stop tracking*

詢問 `Stop tracking artists in <title>? Its update date is forgotten. (y/n)`（0019 的問題，`confirm_removals = false` 時略過，決策 11）。`y` 把使用者的文字單獨寫成描述（`EditPlaylist`）；訊息列顯示 `<title> no longer tracks artists`。

<a id="edit-description"></a>
### *Edit description…*

0022 的 *Edit description…* 用在追蹤中的播放清單時，只編輯使用者的文字：彈出視窗以它開啟，儲存時寫入它，後面接著原樣的區塊。

<a id="keys"></a>
### 按鍵

- **`ConfirmUpdate`**，預設 `u`，只在 New tracks 頁面上作用；其他地方什麼都不做。按鍵說明在那裡列出它，說明文字為 `add the tracks to the playlist`（其他地方變暗），而按鍵提示沒有新增的東西（它只有一個按鍵）
- **Tracked artists 彈出視窗**的按鍵說明列：`space` `check / uncheck`、`enter` `save`、`esc` `cancel`
- 不新增 `[[actions]]` 名稱：新的動作從動作彈出視窗進入

<a id="acceptance-criteria"></a>
## 驗收條件

- **AC1** — 狀態區塊（`tracking::parse(description) -> (user_text, Option<Tracking>)`、`tracking::user_text(description)`（最後一個提示行之前的文字，不論區塊是否損壞）與 `tracking::render(user_text, &Tracking) -> Result<String, TooLong>`，表格）：上面的範例可來回轉換；空的使用者文字；`since: never`；含空格、標點與 CJK 的名稱；`\r\n` 與行尾空格；兩個提示行時，最後一個開始區塊；每一種損壞的形式（沒有 `since:`、無效的日期、沒有 ID 的 `artist:`、沒有藝人、多出的行、之後還有一行）在 `parse` 中都給出整份文字與 `None`，在 `user_text` 中則給出提示行之前的文字；51 位藝人與 4001 個字元被拒絕，50 位藝人與剛好 4000 個字元則不會
- **AC2** — 日期（`tracking::Date`，表格）：解析與輸出 `YYYY-MM-DD`；Tidal 的 `releaseDate` 與 `streamStartDate` 形式；`minus_months` 會把日期夾在月底內（`2026-05-31` − 3 = `2026-02-28`，閏年）並可跨年；`is_new(release, stream_start, range_start, fetched)`：在第一天、前一天、未來的 `streamStartDate`、沒有 `streamStartDate`
- **AC3** — 候選曲目（`tracking::candidates(...)`，純函式，表格）：沒有被追蹤藝人的曲目捨棄；曲目上的客串算數；不可串流與隱藏版本的曲目捨棄，混音版保留；播放清單曲目的 ID 或 ISRC 會讓候選曲目被捨棄；跨藝人與清單，每個 ID 與每個 ISRC 只留一個，保留較早的發行項目，再來是較小的 ID；最新的發行項目在前，同一個發行項目內依專輯的順序
- **AC4** — 取得（`tidal-player-api`，錄製的測試資料）：三份清單以每頁 50 筆、由新到舊的方式請求，並在讀完第一個最後一筆發行項目早於時間範圍的頁面後停止翻頁；只請求新發行項目的曲目；整份播放清單被載入；`since: never` 從取得日期起算，使用 `tracking_first_months`；清單或專輯失敗的藝人列在 `failed` 中，其他藝人的候選曲目照常回傳；播放清單載入失敗則請求失敗；`Track.isrc` 從專輯曲目與播放清單項目讀取 *（已由 [0034](0034-tracking-ranges.md) 取代）*
- **AC5** — 動作（表格）：自己的播放清單未追蹤 → *Track artists…*；自己的且追蹤中 → *Update contents*、*Edit tracked artists…*、*Stop tracking*，位置如上；區塊損壞 → *Track artists…*；收藏（追蹤）的播放清單、*Collected Tracks* → 都沒有；藝人的列或頁面 → *Go to radio* 之後的 *Track in playlist…* *（已由 [0034](0034-tracking-ranges.md) 取代）*
- **AC6** — Tracked artists 彈出視窗（表格）：列是先被追蹤的藝人（已勾選），再是未追蹤的收藏藝人；`space` 切換；`Enter` 送出一次 `EditPlaylist`，其描述是使用者的文字加上區塊，區塊內是已勾選的藝人與舊的 `since:`（新的為 `never`）；沒有改變則不送出任何東西；什麼都沒勾選則詢問 *Stop tracking* 的問題；超過 50 位藝人或 4000 個字元則不送出任何東西並顯示訊息；`Esc` 不送出任何東西
- **AC7** — *Track in playlist…*（表格）：選擇器的標題與列；未追蹤的播放清單得到 `since: never` 的區塊；追蹤中的則把該藝人附加上去，保留 `since:`；已追蹤則不送出任何東西並顯示訊息；*New playlist…* 送出 `CreatePlaylist`，以區塊為描述（輸入的文字在它上方）；上限與 AC6 相同
- **AC8** — *Update contents*（表格）：請求帶有播放清單的 UUID、藝人與基準日；執行期間的訊息；同一份播放清單上的第二次被拒絕並顯示它的訊息；有候選曲目時開啟頁面；沒有、沒有但有失敗與全部失敗，給出上述訊息且不開啟頁面；有些失敗時頁面開啟，訊息指出它們 *（已由 [0034](0034-tracking-ranges.md) 取代）*
- **AC9** — New tracks 頁面（表格）：標題；帶有發行日期的列；`Enter`、`Z`、動作彈出視窗、篩選、曲目排序與選取的作用都和任何曲目清單相同；離開不送出任何東西；歷程的往回與往前保留列；同一份播放清單新的 *Update contents* 取代它
- **AC10** — 確認（表格）：有選取時按 `u`，依顯示的順序送出選取曲目的 `AddToPlaylist`，然後在 `Done` 之後，送出 `EditPlaylist`，其 `since:` 為取得日期，並帶有描述目前的使用者文字與藝人；沒有選取時按 `u` 會以顯示的數量詢問，`y` 送出所有顯示的列，`n` 什麼都不送；加入失敗則不送出 `EditPlaylist`，頁面保持原樣；`EditPlaylist` 失敗則顯示 `Added <N> tracks to <title>, but its update date was not saved`；成功顯示 `Added <N> tracks to <title>`、回到上一頁、把頁面從歷程中移除，並重新取得播放清單的頁面；在其他任何地方按 `u` 什麼都不做 *（已由 [0034](0034-tracking-ranges.md) 取代）*
- **AC11** — *Stop tracking*（表格）：`confirm_removals` 開啟時以上面的文字詢問，關閉時立即作用；`y` 送出僅含使用者文字的 `EditPlaylist`；`n`／`Esc` 不送出任何東西
- **AC12** — 標記與描述（表格）：只有音樂庫 Playlists 視窗中追蹤中的列有 `↻ `，其他地方都沒有，篩選與依名稱排序都忽略它；頁面標題的 `tracking` 部分（一到三個名稱，然後是數量）；描述列只顯示使用者的文字，為空時沒有描述列，區塊損壞時顯示整份文字；*Edit description…* 以使用者的文字開啟，儲存時保留區塊
- **AC13** — 設定：`tracking_first_months` 是 1–120 的整數，預設 3，`TIDAL_PLAYER_TRACKING_FIRST_MONTHS` 可覆寫它，超出範圍是 0008 的設定錯誤；`examples/app.toml` 列出它；播放器把它傳給音樂庫客戶端 *（已由 [0034](0034-tracking-ranges.md) 取代）*
- **AC14** — 按鍵對應與說明：`ConfirmUpdate` 是預設綁定 `u`、且不綁定其他任何按鍵的指令；它與它的文字都在按鍵說明中，離開 New tracks 頁面則變暗；Tracked artists 彈出視窗的說明列
- **AC15** — 繪製（`insta`，以肉眼審閱，加上 `contains`）：在 80 × 24 下，有選取的 New tracks 頁面、帶有追蹤中列的音樂庫 Playlists 視窗、追蹤中播放清單的頁面（標題與使用者的文字）、Tracked artists 彈出視窗；上述每一個從 1 × 1 到 200 × 60 都不會 panic（0004 AC17 的測試，新增列）
- **AC16** — 文件：`docs/tui.md` 有「Artist-tracking playlists」與這些動作，`docs/config.md` 有 `tracking_first_months` 與 `ConfirmUpdate`，`examples/app.toml` 與 `examples/keymap.toml` 有它們，`README.md` 提到這項功能，zh-TW 版本相符；0006 與 0022 的「Out of scope」中本規格涵蓋的各行指向這裡

<a id="edge-cases--errors"></a>
## 邊界情況與錯誤

- **中斷連線或已登出**：這些動作不送出任何東西，並像其他寫入一樣說明（0005）；執行中的 *Update contents* 在連線中斷時被遺忘，它的頁面也不會開啟
- **更新期間播放清單變動**（在別處加入了曲目）：去重用的是載入當時的清單，所以期間加入的曲目可能被重複加入。頁面的加入如 *Add to playlist…* 一樣，經過 0006 的重複檢查
- **更新期間描述變動**（在另一個應用程式中編輯）：曲目加入之後，TUI 會再讀一次播放清單的標頭，並依當時它所持有的內容（使用者的文字與藝人）改寫區塊，只移動 `since:`。已經損壞或消失的區塊不寫入任何東西：`Added <N> tracks to <title>; it no longer tracks artists`
- **Tidal 上已移除的藝人**（`404`）：算作失敗的藝人並指名，和其他失敗相同
- **遭到速率限制（`429`）**：請求被拒絕的藝人算作失敗的藝人；這裡不等待 Tidal 的 `Retry-After`（0006 的請求也不等） *（已由 [0034](0034-tracking-ranges.md) 取代）*
- **沒有 `releaseDate` 的發行項目**：不算新的（無法放進時間範圍）；不計入任何訊息
- **晚上傳的舊歌**（`releaseDate` 比 `streamStartDate` 早好幾年，見「事實與假設」）：不提供，因為時間範圍是依 `releaseDate` 判斷的（決策 2）。*Sped Up* 這類晚上架的版本，反正也會被預設的 `hide_versions` 隱藏
- **有數百個發行項目的被追蹤藝人**：翻頁在時間範圍的第一天處停止，所以一次更新對每位藝人大約讀三頁，外加每個新發行項目一次；首次更新若 `tracking_first_months` 很長，讀取的就更多 *（已由 [0034](0034-tracking-ranges.md) 取代）*
- **同一個發行項目出現在兩份清單中**（某位藝人的單曲列在另一位被追蹤藝人的 *Appears on* 中）：它的曲目每次更新只取得一次
- **許多候選曲目**：頁面是一整份清單（不翻頁）；加入如 0006 AC7 一樣每批 100 首
- **被追蹤藝人的名稱改變**：區塊保留舊名稱，直到編輯藝人為止；不依名稱取得任何東西
- **收藏載入失敗**（在 Tracked artists 彈出視窗中）：彈出視窗只顯示被追蹤的藝人，失敗顯示在它的標題中，就像播放清單選擇器顯示它自己的失敗一樣（0006）
- **極小的終端機**：頁面與彈出視窗和任何清單、彈出視窗一樣繪製（0004 AC17）

<a id="test-plan"></a>
## 測試計畫

每個測試都以它的條件命名。紅燈是對存根的斷言失敗，存根有存根本體（`parse` 傳回沒有區塊、`candidates` 什麼都不傳回、新的動作不在彈出視窗中、請求回答沒有候選曲目），沒有 `todo!()`，也沒有編譯錯誤。

| AC | 測試（檔案 :: 名稱） | 斷言 | 預期的紅燈失敗 |
|----|---------------------|------|----------------|
| AC1 | `crates/core/src/tracking/tests.rs` :: `ac1_state_block`（表格） | 解析與繪出、損壞的形式、上限 | 存根 `parse` 找不到區塊 |
| AC2 | `crates/core/src/tracking/tests.rs` :: `ac2_dates`（表格） | 日期形式、`minus_months`、`is_new` | 存根 `is_new` 永遠是 `false` |
| AC3 | `crates/core/src/tracking/tests.rs` :: `ac3_candidates`（表格） | 曲目上的藝人、隱藏、不可串流、ID/ISRC 去重、順序 | 存根不傳回候選曲目 |
| AC4 | `crates/api/tests/tracking.rs` :: `ac4_fetch_updates`（表格，wiremock + 測試資料） | 有請求與沒請求的項目、停止規則、時間範圍、失敗的藝人、失敗的播放清單、`isrc` | 存根回答沒有候選曲目，也不請求任何東西 |
| AC5 | `crates/core/src/ui/tracking/tests.rs` :: `ac5_tracking_actions`（表格） | 每種列與狀態的動作 | 動作不存在 |
| AC6 | `crates/core/src/ui/tracking/tests.rs` :: `ac6_tracked_artists_popup`（表格） | 列、切換、寫入、上限、`Esc` | 彈出視窗沒有開啟 |
| AC7 | `crates/core/src/ui/tracking/tests.rs` :: `ac7_track_in_playlist`（表格） | 選擇器、附加、已追蹤、新播放清單 | 選擇器改為加入曲目 |
| AC8 | `crates/core/src/ui/tracking/tests.rs` :: `ac8_update_contents`（表格） | 請求、訊息、有頁面或沒有頁面 | 存根不送出請求 |
| AC9 | `crates/core/src/ui/tracking/tests.rs` :: `ac9_new_tracks_page`（表格） | 標題、列、清單按鍵、歷程 | 頁面沒有列 |
| AC10 | `crates/core/src/ui/tracking/tests.rs` :: `ac10_confirm_update`（表格） | 依序的兩次寫入、問題、失敗、歷程 | `u` 什麼都不做 |
| AC11 | `crates/core/src/ui/tracking/tests.rs` :: `ac11_stop_tracking`（表格） | 問題、`confirm_removals`、寫入 | 動作不送出任何東西 |
| AC12 | `crates/core/src/ui/tracking/tests.rs` :: `ac12_marks_and_description`（表格） | 列的標記、標題部分、描述列、*Edit description…* | 沒有標記；區塊被顯示出來 |
| AC13 | `crates/app/src/config/tests.rs` :: `ac13_tracking_first_months`（表格）+ `crates/app/tests/examples.rs` 的預設值檢查 | 解析、範圍、環境變數、預設值、範例 | 這個鍵未知 |
| AC14 | `crates/core/src/ui/keymap/tests.rs` :: `ac14_confirm_update_binding` + `crates/core/src/ui/help/tests.rs` :: `ac14_tracking_in_help` | 預設 `u`、說明列與變暗 | `ConfirmUpdate` 不是指令 |
| AC15 | `crates/app/src/tui/render.rs` :: `ac15_tracking_*`（快照）、`ac17_no_panic_any_size`（新增列） | 四個畫面、尺寸 | 存根的繪製沒有標記或日期 |
| AC16 | `crates/app/tests/docs.rs` :: `ac16_tracking_documented` + zh-TW 版本與 README 於驗收時審閱 | `tui.md`、`config.md`、範例、zh-TW 版本 | 文件尚未更改 |

驗收時手動檢查，在 tmux 中對 live API 進行，使用事後刪除的臨時播放清單：從藝人的頁面對 *New playlist…* 使用 *Track in playlist…*；*Edit tracked artists…* 從收藏中加入第二位藝人；Tidal 網頁播放器中的描述顯示提示與區塊；在 `since: never` 時 *Update contents* 開啟 New tracks 頁面，內有最近幾個月的曲目，在有的情況下其中包含一首客串的曲目（假設 A4）；對兩列按 `s c` 再按 `u` 就把它們加入，且區塊的 `since:` 是今天；再次 *Update contents* 顯示沒有新的東西；*Stop tracking* 留下使用者的文字。

<a id="crate-placement"></a>
## Crate 配置

- `tidal-player-core::track`：`Track` 新增 `isrc: Option<String>`（`#[serde(default)]`，所以相差一個發行版的客戶端與播放器仍能溝通）
- `tidal-player-core::tracking`（新增；純函式，沒有 I/O，沒有新的相依套件）：`Date`（解析、輸出、`minus_months`）、`Tracking { since: Option<Date>, artists: Vec<ArtistRef> }`、`parse`、`user_text`、`render`、`TooLong`、`is_new`、`Release`、`candidates`。它放在 core，是因為兩個客戶端（這個 TUI 與 #126 的 CLI）以及播放器的音樂庫客戶端都用它
- `tidal-player-core::library`：`LibraryRequest::ArtistUpdates { uuid, artists: Vec<ArtistRef>, since: Option<Date> }` → `LibraryResponse::Updates(Updates)`，`Updates { fetched: Date, range_start: Date, candidates: Vec<Candidate>, failed: Vec<ArtistRef> }`，`Candidate { track: Track, released: Date }`。它是音樂庫請求，而不是頁面請求：在得知回應之前沒有頁面
- `tidal-player-api::library::updates`（新增模組）：帶停止規則的三份清單、專輯曲目、整份播放清單、並行處理藝人（一次最多 4 位），每位藝人的失敗各自被攔下。`TrackDto` 讀取 `isrc`。接收 `hidden_words` 與 `first_months`，就像 `credits` 接收 `hidden_words` 一樣
- `tidal-player-core::ui`：新的 `tracking` 模組：這些動作的處理、`Popup::TrackedArtists`、*Track in playlist…* 選擇器的標題（0006 的選擇器加上 `Purpose`）、每份播放清單待處理的更新、`PageKind::NewTracks(uuid)`（沒有 `request()`：它的列來自回應，並為歷程保留）、`Rows::Candidates`、確認的兩次寫入。`popup::playlist_actions`/`artist_actions` 新增這些動作，`MenuAction` 新增它的變體；`keymap` 新增 `ConfirmUpdate`；`help` 新增它的列；`page::Page::title` 新增 `tracking` 部分；0022 的描述編輯經過 `tracking::parse`/`render`
- `tidal-player`（執行檔）：`config`/`settings` 讀取 `tracking_first_months`，播放器的執行期把它與 `hidden_words` 一起傳遞；`tui/render` 繪製標記、發行日期欄與彈出視窗
- `xtask layering`：沒有改變

<a id="facts-vs-assumptions"></a>
## 事實與假設

已驗證（2026-12-08，live Tidal，`scripts/tidal-artist-tracking-probe.sh`，維護者收藏中的三位藝人）：

- `artists/{id}/albums`（純的）以及帶 `filter=EPSANDSINGLES` 與 `filter=COMPILATIONS` 的，第一頁都依 `releaseDate` 由新到舊；`orderBy=RELEASE_DATE&orderDirection=DESC` 給出相同的順序（沒有增加任何東西）
- 每個發行項目都帶有 `releaseDate`（`YYYY-MM-DD`）與 `streamStartDate`（`2026-11-28T00:00:00.000+0000`）。兩者常不相同：*Delusional Daydreams (Sped Up)* 2025-04-25 / 2025-06-13，*Control* 2018-12-28 / 2020-11-08
- *Appears on* 列出其他藝人的單曲，其中該藝人在專輯層級是**客串**（TryHardNinja 的 13 個中有 7 個），也列出該藝人在專輯上完全沒有掛名的合輯與 EP（13 個中有 5 個）
- 藝人的 *All tracks*（`pages/contributor` → `ITEM_LIST_WITH_ROLES`，0006）依人氣排序，每頁最多 50 筆（`limit=100` 是 `400`），並在 291 首曲目中只把藝人列為 `FEATURED` 一次；*Appears on* 中 7 首客串的單曲沒有一首在其中。它不是客串曲目的來源（決策 15）
- 專輯曲目（`albums/{id}/tracks`）帶有 `isrc`（`QTAFB2642213`）與 `streamStartDate`；它們的 `album` 物件沒有 `releaseDate`，所以曲目的發行日期來自取得它的那個發行項目
- 播放清單（`users/{id}/playlists`、`playlists/{uuid}`）帶有 `created`、`lastUpdated` 與 `lastItemAddedAt`
- 在臨時的私人播放清單上寫入描述（`POST playlists/{uuid}`，`description=`）：255、256、500、501、1000、1001、2000 與 4000 個 ASCII 字元，以及 300、500、1000 與 2000 個 CJK 字元（5897 位元組），都被儲存並原樣讀回，包含換行與 `{"a":[1,2]} <x> & ü`；8000 個字元回答 `500`（`subStatus 999`），描述維持原樣。上限計算的是字元，不是位元組

已驗證（2026-12-08，錄製的測試資料 `crates/api/tests/fixtures/metadata/playlist_page_with_video.json`、`album_page.json`）：播放清單項目與專輯頁面的曲目帶有 `isrc`。

仍是假設：

- A1：三份清單在第一頁之後仍維持 `releaseDate` 的順序（只看過第一頁；停止規則依賴這一點）。驗收時在 EP 與單曲超過 50 個的藝人上檢查。**成立**（2026-12-09，TryHardNinja，220 個 EP 與單曲，發行日期取自 Tidal 公開的專輯頁面）：EP 與單曲的第 47–54 列跨過第 50 列，依序為 2022-11-18、10-21、10-08、10-01、09-10、04-15、03-20、03-20，由新到舊
- A2：Tidal 的描述上限落在 4000 到 7999 個字元之間的某處；本規格採用 4000
- A3：預告為之後某天的發行項目，其 `streamStartDate` 晚於今天（沒有看過這種情況）
- A4：藝人在別人的專輯中客串的曲目（專輯上沒有掛名），會透過該專輯列在 *Appears on* 中；兩種情況都還沒看過。如果沒有，這類客串就不會被提供：在手動試用時檢查。2026-12-09 的試用後仍未確認，因為沒遇到這種曲目（唯一被提供的 *Appears on* 曲目是 Mori Calliope 在合輯 *J-POP ON : GAME MODE* 中的曲目，Mori Calliope 是該曲的主要藝人）
- A5：透過 `POST playlists/{uuid}` 寫入的描述，就是 Tidal 自己的應用程式顯示的內容（經由 API 讀回看過，在應用程式中沒看過）

<a id="decisions"></a>
## 決策

使用者於 2026-12-08 在 #125 中回答：

1. **狀態放在哪裡**：播放清單的 Tidal 描述，放在一段以白話說明的提示之後，提示說明這由 tidal-player 維護、不要手動編輯；損壞的區塊是「沒有追蹤」，從不是錯誤。*（落選：本機的狀態檔，它不會在裝置之間同步）*
2. **基準日**：上次確認更新的那一天，與每個發行項目的 `releaseDate` 比較；第一次更新提供最近 `tracking_first_months` 個月 *（已由 [0034](0034-tracking-ranges.md) 取代）*
3. **顯示了但沒有挑選的曲目不會被記住**：確認更新時基準日往前移，所以它們不會再被提供
4. **「客串」從哪裡來**：留給本規格決定（在 15 回答）
5. **替代版本**以 `hide_versions` 捨棄；混音版保留，並由頁面的篩選縮小範圍
6. **去重**：留給本規格決定（在 17 回答）
7. **只有自己的播放清單**能追蹤藝人；刪除播放清單就刪除狀態
8. **CLI** 是 #126；本規格只涵蓋 TUI
9. **候選曲目以頁面開啟**，有篩選、排序與選取，並有確認動作；離開不會加入任何東西
10. *（沒有新的狀態請求：描述透過 0006 與 0022 的請求讀取與寫入）*
11. ***Stop tracking* 在 `confirm_removals` 之下詢問 `y/n`**
12. *（`logout` 沒有需要遺忘的東西）*
13. ***Track in playlist…*** 重用 *Add to playlist…* 的選擇器，*New playlist…* 排第一

本草案提出，使用者於 2026-12-08 照提案接受：

14. **區塊的格式**：提示行、`since:`，以及每位藝人一行 `artist: <id> <name>`（見上文）。*其他選項*：一行 JSON（較短，但在 Tidal 的應用程式中無法閱讀）；只有 ID 而沒有名稱（較短，但 TUI 為了顯示 `tracking …` 得取得每一個名稱） *（已由 [0034](0034-tracking-ranges.md) 取代）*
15. **新曲目的來源**：藝人的專輯、EP 與單曲，以及 *Appears on*，然後把每個新發行項目的曲目篩選成曲目上有該藝人的。不使用 *All tracks*（credits）：探測發現它漏掉客串的單曲、依人氣排序，而且必須整份讀取。*其他選項*：*Appears on* 加上 *All tracks*（像 TryHardNinja 這樣的藝人要多 6 次請求，在探測中只多得到 1 首客串曲目）
16. **開始與編輯共用一個彈出視窗**：*Track artists…* 與 *Edit tracked artists…* 開啟同一份核取清單（被追蹤的藝人，然後是收藏）。*其他選項*：在彈出視窗中搜尋藝人（每按一個鍵就一次搜尋請求，而且是新種類的彈出視窗）；分開的 *Add artist…* / *Remove artist…* 動作
17. **去重**：依曲目 ID 與 ISRC，對照播放清單與候選曲目之間，保留較早的發行項目。*其他選項*：只依曲目 ID（單曲的曲目與專輯中它的副本都會被提供，兩者都選就都加入）；保留較晚的發行項目（專輯中的副本）
18. **確認**：頁面上的 `u`（`ConfirmUpdate`）；有選取時加入選取的曲目，沒有選取時在加入每個顯示的列之前先詢問。*其他選項*：`Enter`（但在其他每份清單上 `Enter` 都是播放曲目，而候選曲目值得先聽）；沒有選取時什麼都不加入
19. **標記**：音樂庫中列的標題之前加 `↻ `；頁面標題中加 `tracking <names>`。*其他選項*：一欄；標題之後的後綴
20. **上限**：50 位藝人、4000 個字元。*其他選項*：只限字元（120 位藝人的更新至少要讀 360 份清單）
21. **寫入的基準日**是取得候選曲目的那一天，而不是確認的那一天，所以在兩者之間發行的項目下次會被提供。*其他選項*：確認的那一天
22. **首次更新的時間範圍**：`tracking_first_months`，預設 3，由播放器讀取。*其他選項*：固定 3 個月；每次第一次更新時詢問 *（已由 [0034](0034-tracking-ranges.md) 取代）*

<a id="out-of-scope"></a>
## 不在範圍內

- CLI（`playlist create` / `track` / `update`）：#126，見 [0033](0033-tracking-commands.md)
- 依排程或在背景更新，以及在沒有更新的情況下告訴使用者有新曲目
- 在收藏（追蹤）的播放清單或 *Collected Tracks* 中追蹤藝人
- 記住顯示了但沒有挑選的曲目（決策 3）
- 在 Tracked artists 彈出視窗中查找收藏與被追蹤之外的藝人（從任何藝人頁面使用 *Track in playlist…* 即可涵蓋）
- 依發行日期排序（#62 的欄位）
- 影片

<a id="implementation-notes-choices-made-where-the-spec-was-silent-2026-12-08"></a>
## 實作備註（規格沒有說明之處所做的選擇，2026-12-08）

- **讀取區塊**：使用者的文字是最後一個提示行之前的描述，去掉結尾的換行，以及至多一行空白分隔行（兩者之前的 `\r` 也一併去掉）；其餘部分原樣保留，所以 `render` 的輸出讀回來完全相同。區塊之後的空白行會被忽略，所以以換行結尾的描述不算損壞。區塊各行結尾的空格與 `\r` 會被去掉。提示行的下一行必須是 `since:`，`artist:` 行接在它之後；其他順序都是損壞。`since:` 必須是 `never` 或真實存在的日期（`2026-02-30` 是損壞）。`artist:` 行需要數字 ID；名稱可以是空的，並會去掉前後空白
- **寫入區塊**：沒有使用者的文字時，描述只有區塊；否則是使用者的文字、一行空白，再接區塊。名稱中的換行變成空格。先檢查藝人上限（`TooLong::Artists`），再檢查整份寫出的描述（含使用者的文字與提示行）的字元數（`TooLong::Characters`）
- **日期**：`Date::parse` 只接受 `YYYY-MM-DD`，並拒絕不存在的日期；`Date::parse_tidal` 原樣讀取 `releaseDate` 與 `streamStartDate` 的日期部分，忽略時間與時區偏移。取得日期是播放器的 UTC 日期（`Date::from_unix_secs`），在 `tidal-player-api` 中計算，因為 core 沒有時鐘。`Date` 在協定中以字串 `"YYYY-MM-DD"` 傳遞
- **候選曲目**：`candidates` 接受所有被追蹤藝人、所有清單的新發行項目，順序不拘。同一個曲目 ID 或 ISRC 出現在兩個發行項目中時，保留較早的發行項目，再來是較小的曲目 ID；同一個發行項目中重複的同一首曲目只算一列。同一天的發行項目維持取得時的順序
- **擷取更新**（S2，`tidal-player-api::library::updates`）：「今天」是 `Authenticator` 時鐘的 UTC 日期。一位藝人的三份清單並行讀取，每份每頁 50 筆；它的發行項目則逐一擷取，所以一次 4 位藝人最多同時發出 4 個專輯請求。出現在多份清單或屬於多位藝人的發行項目，整次更新只擷取一次（失敗也一樣），所以共用它的藝人會一起失敗。不足 50 筆的頁面，或已達清單總數的頁面，就是清單的最後一頁；最後一列讀不到 `releaseDate` 的頁面不會停止翻頁。所有藝人都失敗時，請求以第一位藝人（依要求的順序）的錯誤失敗；部分失敗則是帶 `failed` 的回應。失敗藝人的曲目不會出現在其他藝人的發行項目下，因為 `candidates` 只找有讀到的藝人
- **TUI**（S3）：*Track in playlist…* 是 0006 的播放清單選擇器加上追蹤用途（`Track <artist> in`）；其中的 *New playlist…* 預先填入藝人名稱，且不加入任何曲目。Tracked artists 彈出視窗整份載入收藏的藝人，可用 `/` 篩選（輸入時按 `Esc` 清除篩選），載入失敗時像播放清單選擇器一樣以狀態列顯示。因上限而被拒絕的儲存會讓彈出視窗保持開啟，以便取消勾選藝人。新增區塊的寫入從 `user_text` 開始，所以損壞的區塊會被取代。確認進行中再按一次 `u` 不會有作用；`Done` 之後，會先重新讀取播放清單的標頭，再改寫區塊。加入之後 `EditPlaylist` 失敗時，頁面仍會關閉並從歷史中移除，因為再確認一次會重複加入曲目；使用者已經離開的頁面則改為清空它的列。`ConfirmUpdate` 列在每個清單視窗的按鍵說明中，不在 New tracks 頁面時顯示為暗色。播放清單自己的頁面沒有動作彈出視窗，所以播放清單的動作在它的列上（音樂庫、搜尋、瀏覽）
