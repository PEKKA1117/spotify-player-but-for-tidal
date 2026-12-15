[English](../tui.md) | 正體中文

<a id="the-tui"></a>
# 終端介面（TUI）

直接執行 `tidal-player`（可加上[項目](playback.md#items)）即開啟終端介面。若沒有正在執行的播放器，播放器與畫面在同一個行程中執行（獨立模式）：離開時會停止播放並釋放音訊裝置。若已有播放器在執行（[常駐程式](daemon.md)，或另一個 TUI），TUI 會改為連上它：畫面與按鍵完全相同，離開時音樂會繼續播放（見[連上 TUI](daemon.md#attaching-a-tui)）。設計文件：[spec 0004](../specs/zh-TW/0004-queue-and-controls.md)、[spec 0005](../specs/zh-TW/0005-daemon-and-clients.md) 與 [spec 0006](../specs/zh-TW/0006-library.md)（頁面與音樂庫）、[spec 0007](../specs/zh-TW/0007-search.md)（搜尋）、[spec 0011](../specs/zh-TW/0011-mixes-and-radio.md)（mix 與電台），[spec 0008](../specs/zh-TW/0008-keymap-and-config.md)（按鍵對應、設定檔與按鍵說明），[spec 0013](../specs/zh-TW/0013-key-hints.md)（按鍵提示），[spec 0014](../specs/zh-TW/0014-device-selection.md)（輸出裝置），[spec 0016](../specs/zh-TW/0016-cover-art.md)（專輯封面），[spec 0021](../specs/zh-TW/0021-lyrics.md)（歌詞），以及 [spec 0027](../specs/zh-TW/0027-logs-page.md)（記錄頁）。

<a id="the-screen"></a>
## 畫面

一個標題為 `tidal-player` 的外框，頂端是**播放視窗**（4 列，顯示[專輯封面](#album-cover)時更多），下方是一個**頁面**。第一個頁面是**播放佇列**；其他頁面列於[頁面](#pages)：

```
┌tidal-player──────────────────────────────────────────────────────────────────┐
│▶ Hell Above · Pierce The Veil                     shuffle  repeat: queue  80%│
│  Collide With The Sky                                                        │
│  LOSSLESS FLAC 16-bit 44.1 kHz → hw:1,0 · not bit-perfect: volume below 100% │
│  ━━━━━━━━━━━━━━━━━━━━━━━━━──────────────────────────────────────  1:23 / 3:32│
│┌Queue (12)──────────────────────────────────────────────────────────────────┐│
││  1   May These Noises Start…  Pierce The Veil    Collide With The S…   4:01││
││▶ 2   Hell Above               Pierce The Veil    Collide With The S…   3:32││
││  3   A Match Into Water       Pierce The Veil    Collide With The S…   4:22││
│…                                                                             │
││  9   I'm Low On Gas And You…  Pierce The Veil    Collide With The S…   3:43││
││  ── Suggested ─────────────────────────────────────────────────────────────││
││  10  If I'm James Dean, You…  Sleeping With Si…  With Ears To See A…   3:39││
```

<a id="playback-window"></a>
### 播放視窗

1. 狀態、曲名與藝人，右側是各種模式：
   - `▶` 播放中、`⏸` 已暫停、`…` 載入或緩衝中、`■` 已停止；佇列為空時顯示 `Nothing playing`
   - 開啟隨機播放時顯示 `shuffle`，開啟重複播放時顯示 `repeat: queue` 或 `repeat: track`，開啟自動播放時顯示 `autoplay`，接著是音量（`80%`）或 `muted`
2. 專輯
3. 播放方式：Tidal 提供的音質、格式、輸出裝置，以及 `bit-perfect` 或不是位元完美（bit-perfect）的原因（與 [`play`](playback.md#output-kinds-and-bit-perfect) 的「Track」與「Output」兩行相同）；暫停期間若裝置已[釋放](daemon.md#releasing-the-device-while-paused)，後面會加上 ` · device released`。出錯時，訊息會取代這一列（見[失敗處理](#failures)）；連上播放器的 TUI 與播放器失去連線時，這一列也會顯示 `Disconnected from the player: reconnecting…`
4. 進度條、目前位置與長度。若 Tidal 未提供長度，則不顯示進度條：`1:23 / ?:??`。顯示[專輯封面](#album-cover)時視窗較高，進度條在最後一列

啟動時播放器會接續上次的工作階段：原本的佇列，以 `■` 停止在相同的位置，模式與音量也相同；按 `Space` 從那裡開始播放（見[接續上次的工作階段](playback.md#resuming-the-last-session)）。

<a id="album-cover"></a>
#### 專輯封面

當終端機能夠繪製圖片時，專輯封面會畫在這幾列的左側；顯示封面時播放視窗會變高（`cover_img_rows`，預設 6 列），讓封面呈正方形：

```
┌tidal-player──────────────────────────────────────────────────────────────────┐
│████████████ ▶ Hell Above · Pierce The Veil        shuffle  repeat: queue  80%│
│████████████   Collide With The Sky                                           │
│████████████   LOSSLESS FLAC 16-bit 44.1… · not bit-perfect: volume below 100%│
│████████████                                                                  │
│████████████                                                                  │
│████████████   ━━━━━━━━━━━━━━━━━━━━──────────────────────────────  1:23 / 3:32│
│┌Queue (12)──────────────────────────────────────────────────────────────────┐│
```

- **何時顯示**：`cover_img` 開啟（預設），終端機能以下列其中一種協定繪製圖片，且終端機夠大：外框內至少 `cover_img_rows + 2` 列，以及封面寬度再加 21 欄。終端機較小時，播放視窗是一般的 4 列；終端機調大後封面會立刻回來。顯示封面期間，不論播放什麼都會保留它的位置：沒有播放、曲目沒有封面或封面載入中時，該區域是空白的，視窗仍然維持較高，因此下方的頁面不會隨曲目跳動
- **協定**：TUI 啟動時會詢問終端機支援哪一種（只問一次，最多等 2 秒）：

  | 協定 | 終端機 |
  |---|---|
  | kitty graphics | kitty、Ghostty |
  | sixel | foot、xterm（以 `-ti vt340` 啟動）、mlterm |
  | iTerm2 inline images | iTerm2、WezTerm |

  目前實際試過的有：foot（sixel）、kitty、WezTerm（iTerm2），以及在 foot 中執行的 tmux 3.8。表中其他終端機是依 `ratatui-image` 的相容性說明列出，尚未實際試過；GNOME Terminal 與 `halfblocks` 也還沒試過。若有終端機的表現與這裡描述的不同，請開 issue 回報

  回答不支援任何一種的終端機（GNOME Terminal 與其他未內建 sixel 的 VTE 終端機、Linux 主控台）不顯示封面；Konsole 也一樣，因為它的 sixel 不被信任（可以試試 `cover_img_protocol = "sixel"`）：視窗是一般的 4 列。`cover_img_protocol = "halfblocks"` 會在任何彩色終端機中以彩色 `▀` 字元繪製低解析度的封面
- **強制使用某個協定**：`cover_img_protocol`（`auto`、`sixel`、`kitty`、`iterm2`、`halfblocks`）不論終端機如何回答都使用指定的協定，適用於回答有誤的終端機（例如 xterm 在不允許視窗操作時（這是它的預設）回答時不附字元格大小，`auto` 因此找不到協定：請設為 `"sixel"`）。TUI 看不到終端機實際畫出什麼：如果封面顯示亂碼或什麼都沒有，請改用其他協定或關閉封面
- **tmux**：圖片會穿過 tmux 送到外層終端機，這需要 passthrough。TUI 啟動時會自動為自己的窗格開啟它（`tmux set -p allow-passthrough on`），所以通常不需要做任何事；只有在失敗時（例如 tmux 版本太舊、不支援窗格層級的選項），才需要在 `tmux.conf` 加上 `set -g allow-passthrough on`。協定是外層終端機的，也就是 TUI 啟動時找到的那一種。tmux 以 `TERM`（`tmux-…`）或 `TERM_PROGRAM=tmux` 辨識
- **關閉**：`cover_img = false`（或 `TIDAL_PLAYER_COVER_IMG=off`）：TUI 不會傳送任何東西給終端機，畫面與沒有封面時完全相同。三項設定見[設定](config.md#apptoml)
- **圖片從哪裡來**：TUI 從不下載封面。播放器（獨立模式，或連上的 TUI 所顯示的常駐程式）會把目前曲目的封面存放在它的封面快取中（見[專輯封面](mpris.md#album-covers)），TUI 從那裡讀取；曲目第一次播放時，封面會稍後才出現。因此 `max_cover_arts = 0` 時不顯示封面，而且 TUI 與它的常駐程式必須使用同一個快取目錄：`TIDAL_PLAYER_CACHE_DIR` 要嘛兩者都設定，要嘛都不設定
- 無法讀取或解碼的封面，該曲目的區域會維持空白，記錄檔會說明原因一次

<a id="queue"></a>
### 佇列

佇列依播放順序排列（開啟隨機播放時為打亂後的順序）。正在播放的曲目標記為 `▶`，切換曲目時會保持在畫面中。反白的那一列是**游標**，可用下方的按鍵移動；佇列變動時游標會停留在原本的曲目上，該曲目被移除時則移到相鄰的列。由[自動播放](#shuffle-repeat-and-autoplay)加入的曲目排在 `Suggested` 列之後，並以淡色顯示。

終端機太窄時，欄位會以 `…` 截斷；先截專輯欄，再截藝人欄。終端機少於 8 列時（顯示登入已過期那一行時為 9 列），不論目前在哪個頁面，都只顯示播放視窗。登入工作階段（session）過期時，最後一列會顯示 `Session expired — run "tidal-player login" in another terminal`（見[登入](login.md)）。

<a id="keys"></a>
## 按鍵

以下為預設按鍵及各自執行的指令。每個按鍵都可在 `keymap.toml` 中更改，下方提到的設定則在 `app.toml` 中：請見[設定](config.md)，其中列出所有指令與按鍵語法（`C-s` 是 Control-s，`M-p` 是 Alt-p，`backtab` 是 Shift-Tab）。

| 按鍵 | 指令 | 作用 |
|---|---|---|
| `space` | `ResumePause` | 播放／暫停 |
| `n` / `p` | `NextTrack` / `PreviousTrack` | 下一首／上一首 |
| `>` / `<` | `SeekForward` / `SeekBackward` | 依跳轉間隔（5 秒）往後／往前跳轉 |
| `^` | `SeekStart` | 回到曲目開頭 |
| `C-s` | `Shuffle` | 開啟／關閉隨機播放 |
| `C-r` | `Repeat` | 重複播放：關 → 佇列 → 單曲 → 關 |
| `A` | `ToggleAutoplay` | 開啟／關閉自動播放 |
| `+` / `-` | `VolumeUp` / `VolumeDown` | 依音量間隔（5 %）調高／調低音量 |
| `_` | `Mute` | 靜音／取消靜音 |
| `D` | `SwitchDevice` | 選擇[輸出裝置](#output-device)（Devices 彈出視窗） |
| `T` | `SwitchTheme` | 選擇[佈景主題](#themes)（Themes 彈出視窗） |
| `o` | `AddToQueuePrompt` | 將連結或曲目 ID 加到佇列尾端 |
| `O` | `PlayNextPrompt` | 將連結或曲目 ID 加入為下一首播放 |
| `j`, `down`, `C-n` / `k`, `up`, `C-p` | `SelectNextOrScrollDown` / `SelectPreviousOrScrollUp` | 游標下移、上移 |
| `g g` / `G`, `end` | `SelectFirstOrScrollToTop` / `SelectLastOrScrollToBottom` | 游標移到最上方、移到最後一個已載入的列 |
| `C-f`, `page_down` / `C-b`, `page_up` | `PageSelectNextOrScrollDown` / `PageSelectPreviousOrScrollUp` | 游標下移、上移一個視窗的高度 |
| `enter` | `ChooseSelected` | 在佇列上：播放該項目；在頁面上：連同所在清單播放該曲目，或開啟專輯、播放清單或藝人（見[從頁面播放與加入佇列](#playing-and-queueing-from-a-page)）；在彈出視窗中：執行該項目 |
| `Z`, `C-z` | `AddSelectedItemToQueue` | 將選取的曲目、專輯或播放清單加到佇列尾端 |
| `d d` | `RemoveSelectedItem`* | 在 [`y/n` 詢問](#confirming-removals)之後，從所在清單（佇列、你的播放清單、你的收藏）移除游標所在的列；`RemoveFromQueue` 在佇列上作用相同，且沒有自己的按鍵 |
| `s c` | `SelectCurrent`* | [選取](#selecting-rows)游標所在的列，或取消選取 |
| `s j`、`s <N> j` / `s k`、`s <N> k` | `SelectDown`* / `SelectUp`* | 從游標往下、往上選取 `N` 列（預設 1） |
| `s m` | `SelectMotion`* | 動作模式開啟／關閉：起點與游標之間的列都會被選取 |
| `s a` | `SelectionActions`* | 對選取的列執行動作 |
| `d s` | `RemoveSelection`* | 在列出這些列的 [`y/n` 詢問](#confirming-removals)之後，把選取的列從所在清單移除 |
| `S t` / `S a` / `S A` / `S d` / `S D` | `SortTrackByTitle`* / `SortTrackByArtists`* / `SortTrackByAlbum`* / `SortTrackByDuration`* / `SortTrackByAddedDate`* | 依曲名、藝人、專輯、長度、加入日期[排序](#sorting-a-list)焦點的曲目視窗 |
| `S r` | `ReverseTrackOrder`* | 反轉焦點曲目視窗顯示的順序 |
| `S l a` / `S l r` | `SortLibraryAlphabetically`* / `SortLibraryByRecent`* | 在音樂庫頁面：依名稱排序它的三個視窗，或回到最近加入的在前 |
| `z` | `Queue` | 開啟佇列頁面 |
| `g l` | `LibraryPage` | 開啟音樂庫 |
| `g y` | `LikedTrackPage` | 開啟 [Collected Tracks](#the-library-and-collected-tracks) |
| `g s` | `SearchPage` | 開啟[搜尋](#search)頁面（在搜尋頁面上：回到輸入框） |
| `g m` | `MixesPage` | 開啟你的 [mix](#mixes-and-radio) |
| `g b` | `BrowsePage` | 開啟[瀏覽](#browse)頁面：Tidal 精選的內容（首頁、曲風、心情、年代） |
| `l`、`g L` | `LyricsPage` | 開啟正在播放曲目的[歌詞](#lyrics) |
| `g o` | `OpenLogs` | 開啟[記錄](#logs)頁 |
| `e` | `ExportLogs` | 在記錄頁：把頁面持有的記錄行[匯出](#logs)到檔案 |
| `g p` | `OpenSpotifyLinkFromClipboard` | 開啟[剪貼簿](#links-and-the-clipboard)中的 Tidal 連結 |
| `r` | `GoToRadio`（`[[actions]]` 項目） | 開啟選取曲目或藝人的[電台](#mixes-and-radio) |
| `/` | `Search` | [篩選](#filtering-a-list)焦點視窗或佇列的列 |
| `backspace`, `C-q` | `PreviousPage` | 回到上一個頁面 |
| `tab`, `backtab` | `FocusNextWindow`, `FocusPreviousWindow` | 將焦點移到頁面的下一個、上一個窗格（在藝人頁面上為左半或右半） |
| `[`, `]` | `PreviousTab`, `NextTab` | 顯示焦點窗格的上一個、下一個分頁（藝人頁面的 *Top tracks* / *All tracks* 與 *Albums* / *Appears on*） |
| `g a`, `C-space` | `ShowActionsOnSelectedItem` | 對選取列的[動作](#actions) |
| `a` | `ShowActionsOnCurrentTrack` | 對正在播放曲目的動作 |
| `f` | `RoleFilter` | 在藝人的 *All tracks* 中：[角色篩選](#the-role-filter) |
| `N` | `CreatePlaylist` | 在音樂庫中：[新增播放清單](#editing-your-playlists) |
| `C-k` / `C-j` | `MovePlaylistItemUp` / `MovePlaylistItemDown` | 在你自己的播放清單頁：將[曲目](#editing-your-playlists)上移／下移 |
| `esc` | `ClosePopup` | 關閉彈出視窗或開啟中的輸入提示，或取消正在載入的清單；在頁面上：清除焦點視窗保留的[篩選](#filtering-a-list)，沒有篩選時清除其[選取](#selecting-rows)；在歌詞頁：重新跟隨目前這一行；在記錄頁：重新跟隨最新的一行 |
| `?`, `C-h` | `OpenCommandHelp` | [按鍵說明](#the-keys-help) |
| `q`, `C-c` | `Quit` | 離開（連上播放器的 TUI 會中斷連線；播放器繼續播放） |

`g g` 是按兩次 `g`；`g l`、`g y`、`g s`、`g m`、`g b`、`g L` 與 `g a` 是先按 `g` 再按第二個鍵；`s` 以同樣的方式開頭[選取](#selecting-rows)的按鍵，`S` 則開頭[排序](#sorting-a-list)的按鍵。`g` 之後若接其他按鍵，就執行那個按鍵原本的作用。按下 `g` 後稍候，會有[提示](#key-hints)列出可接的第二個鍵。佇列為空時，在佇列上只有音量、靜音與模式按鍵（以及 `o`/`O`、`q`）有作用；此時設定的模式與音量會套用到之後加入的內容。

彈出視窗開啟時，只有它自己的按鍵有作用（見[動作](#actions)）；`space`、`n`、`q` 等按鍵不會傳到播放器。文字輸入框（`o`/`O` 的輸入提示、搜尋輸入框、播放清單名稱、正在輸入的[篩選](#filtering-a-list)）會接收所有可列印的按鍵，不受按鍵對應影響。

間隔設定為 `app.toml` 中的 `volume_step`（1–25 %，預設 5）與 `seek_duration_secs`（1–600 秒，預設 5），或環境變數 `TIDAL_PLAYER_VOLUME_STEP` 與 `TIDAL_PLAYER_SEEK_STEP`；見[設定項目](playback.md#settings)。連上播放器的 TUI 使用自己的 `keymap.toml` 與間隔設定，而非常駐程式的。

<a id="the-keys-help"></a>
### 按鍵說明

除了在文字輸入框中，任何地方按 `?`（或 `C-h`）都會開啟標題為 `Keys` 的彈出視窗，列出**目前所在位置**有作用的按鍵：先列出開啟中的彈出視窗或焦點視窗的按鍵（`Queue`、`Library · Albums`、`Search · Tracks`……），接著是 `Lists`、`Pages`、`Playback`、`Actions`（你的 `[[actions]]` 綁定）與 `App`。顯示的是套用 `keymap.toml` 之後實際生效的按鍵，並使用該檔案的語法，因此可以直接貼進檔案中。目前按下也不會有作用的按鍵（佇列為空時的播放按鍵、失去連線時的任何按鍵）會以淡色顯示。

```
┌Keys────────────────────────────────────────────────────────┐
│ Library · Albums                                           │
│   enter           open the album                           │
│   Z  C-z          add to the end of the queue              │
│   g a  C-space    actions on the selected row              │
│ Lists                                                      │
│   j  down  C-n    move down                                │
│   …                                                        │
│ / filter · enter run · esc close                           │
└────────────────────────────────────────────────────────────┘
```

- 清單按鍵（`j`、`k`、`C-f`、`G`……）可在按鍵之間移動反白
- `/` 開始**篩選**：輸入文字後，只保留按鍵、指令名稱或說明文字中包含所輸入內容的項目（不分大小寫）；`backspace` 刪除字元，`enter` 結束輸入並保留篩選，`esc` 清除篩選。沒有符合的項目時顯示：`No keys match "xyz"`
- `enter` 關閉說明並**執行**反白的按鍵，效果如同在開啟說明的位置按下該鍵
- `esc`（沒有篩選時）、`?` 或 `q` 關閉說明。說明開啟期間，其他按鍵都沒有作用

<a id="key-hints"></a>
### 按鍵提示

按下按鍵序列的第一個鍵（`g`）後稍候，一秒後頁面底部會開啟一個**提示**框，標題是目前已按下的按鍵（`g …`），列出接下來可以按的按鍵，以及每個鍵在此處的作用：

```
│┌g …─────────────────────────────────────────────────────────────────────────┐│
││a  actions on the selected row     y  Collected Tracks                       ││
││g  move to the top                 s  the search page (on one: its…         ││
││l  the library                     m  your mixes                            ││
│└────────────────────────────────────────────────────────────────────────────┘│
```

- 只列出在目前位置有作用的按鍵，說明文字與順序都與[按鍵說明](#the-keys-help)相同；目前按下也不會有作用的按鍵會以淡色顯示。你在 `keymap.toml` 中設定的序列也會列出；若某個鍵是更長序列的開頭，會顯示它通往多少個綁定（`l  +2`）：按下它即可看到下一層
- 提示不會改變任何按鍵的作用：無論提示是否出現，都照常按下一個鍵。若在延遲時間內就輸入完序列，提示不會出現。序列完成、按下不屬於任何序列的鍵（`esc` 可取消），或開啟按鍵說明時，提示就會關閉
- 項目放不下時，最後一格顯示 `… +N more`；按 `?` 可看到全部。按鍵說明開啟時、整份清單載入期間，或終端機小到無法顯示頁面時，不會顯示提示
- 在 `app.toml` 中設定 `key_hints = false`（或 `TIDAL_PLAYER_KEY_HINTS=off`）即可關閉；`key_hints_delay_ms`（0–10 000，預設 `1000`；`0` 表示立即顯示，或使用 `TIDAL_PLAYER_KEY_HINTS_DELAY_MS`）設定等待時間。連上播放器的 TUI 使用自己的設定；見 [`app.toml`](config.md#apptoml)

<a id="pages"></a>
## 頁面

播放視窗下方的區域一次顯示一個頁面。開啟頁面會將它放到**歷史紀錄**的最上層；`Backspace`（或 `Ctrl-q`）會回到下面那一頁，且完全保持離開時的樣子（列、游標與焦點），不會重新抓取。開啟頁面則一律重新抓取。TUI 啟動時顯示音樂庫，其下是佇列（按 `Backspace` 或 `z` 顯示）。佇列永遠位於歷史紀錄的最底層，無法關閉；開啟已在最上層的頁面不會有任何作用，歷史紀錄最多保留最近 50 個頁面。

| 頁面 | 開啟方式 | 視窗（`Tab` 在窗格之間移動） |
|---|---|---|
| 佇列 | `z`；啟動時在音樂庫按 `Backspace` | 佇列 |
| 音樂庫 | `g l`；啟動時的頁面 | Playlists、Albums、Artists |
| Collected Tracks | `g y`；在音樂庫 Playlists 的釘選列上按 `Enter` | 曲目 |
| 搜尋 | `g s` | 輸入框、最佳結果、Tracks、Albums、Artists、Playlists（見[搜尋](#search)） |
| Mixes | `g m` | 你的 mix（見 [Mix 與電台](#mixes-and-radio)） |
| 瀏覽 | `g b`；在連結上按 `Enter` | Tidal 精選的內容，以及它通往的頁面（見[瀏覽](#browse)） |
| Lyrics | `l`、`g L` | 正在播放曲目的歌詞（見[歌詞](#lyrics)） |
| Logs | `g o` | 播放器的記錄行（見[記錄](#logs)） |
| Mix | 在 mix 上按 `Enter` | 該 mix 的曲目 |
| 電台 | 在曲目或藝人上按 `r`；*Go to radio* | 電台的曲目 |
| 專輯 | 在專輯上按 `Enter`；*Go to album* | 專輯的曲目 |
| 播放清單 | 在播放清單上按 `Enter` | 播放清單的曲目 |
| 藝人 | 在藝人上按 `Enter`；*Go to artist* | 兩個窗格，各有兩個分頁：Top tracks \| All tracks，以及 Albums \| Appears on（`[` `]` 切換窗格的分頁） |

每個頁面在視窗上方都有一列標題：`Library`、`Collected Tracks · 362 tracks`、`<album> · <artists> · <year> · 17 tracks · 1:02:15`、`<playlist> · 39 tracks · 2:41:07`、`Mixes · 7 mixes`、`<mix> · 10 tracks`、`<track> Radio · <artists>`、`<artist> Radio`、`Lyrics · <track> · <artists>`，或藝人名稱。數量是 Tidal 提供的總數，第一批列一抵達就會顯示。

```
┌tidal-player──────────────────────────────────────────────────────────────────┐
│▶ Hell Above · Pierce The Veil                     shuffle  repeat: queue  80%│
│  Collide With The Sky                                                        │
│  LOSSLESS FLAC 16-bit 44.1 kHz → hw:1,0 · not bit-perfect: volume below 100% │
│  ━━━━━━━━━━━━━━━━━━━━━━━━━──────────────────────────────────────  1:23 / 3:32│
│Library                                                                       │
│┌Playlists (22)───────────────┐┌Albums (14)──────────────────┐┌Artists (196)─┐│
││  Collected Tracks        362││Collide With Th…  Pierce The…││Pierce The Ve…││
││  Running                  42││Misadventures     Pierce The…││Sleeping With…││
││♥ Late night               17││Hold On Till May  Pierce The…││Bring Me The… ││
│…                                                                             │
```

<a id="windows"></a>
### 視窗

含有多個視窗的頁面，在外框內寬至少 60 欄時，會將視窗並排顯示：

- **音樂庫**：Playlists 40 %、Albums 40 %、Artists 20 %（[`app.toml`](config.md#apptoml) 中的 `[layout] library = { playlist_percent, album_percent }` 可調整前兩者；Artists 佔剩餘的寬度）
- **藝人**：左窗格（60 %）有 *Top tracks* 與 *All tracks* 兩個分頁，右窗格（40 %）有 *Albums*（先列專輯，再列 EP 與單曲）與 *Appears on*；窗格顯示目前的分頁，標題列出該窗格的分頁並反白目前的那一個，後面接 `[ ]`：`Top tracks (91) │ All tracks  [ ]`（標題太窄放不下另一個分頁名稱時就省略它）

不足 60 欄時只顯示焦點視窗，其標題後面接 `‹Tab›`（在藝人頁面上，先顯示分頁清單與 `[ ]`，再顯示代表另一個窗格的 `‹Tab›`）。`Tab` 將焦點移到下一個窗格，`Shift-Tab` 移到上一個，到底會循環，且每個窗格停在它上次顯示的分頁；`[` 與 `]` 切換焦點窗格的分頁（*All tracks* 在第一次顯示時才抓取）；在窗格只有一個分頁的頁面上沒有作用。每個視窗都有自己的游標；焦點視窗的游標反白，其他視窗的游標以淡色顯示。播放清單列顯示曲目數量，你追蹤的播放清單會加上 `♥`；專輯列顯示藝人與年份（視窗夠寬時還有 `EP` 或 `Single`）；Tidal 在你所在國家不提供串流的曲目以淡色顯示，因為播放器會略過它們。

<a id="the-library-and-collected-tracks"></a>
### 音樂庫與 Collected Tracks

你在 Tidal 上收藏的內容就是你的**收藏（collection）**，播放器的用語與 Tidal 一致：曲目加入 *Collected Tracks*，專輯、藝人與播放清單加入你的 *collection*（命令仍沿用 spotify-player 的名稱 `AddToLiked`、`DeleteFromLiked`、`LikedTrackPage`）。

音樂庫的 Playlists 視窗第一列是一個**釘選（pinned）列** *Collected Tracks*，顯示你收藏的曲目數，其後才是你的播放清單。它畫成你自己的播放清單（沒有 `♥`），不論播放清單的排序為何都固定在第一列，游標一開始也停在它上面：

```
┌Playlists (22)───────────────┐
│  Collected Tracks        362│
│  Running                  42│
│♥ Late night               17│
```

視窗標題的數字只算播放清單。播放器沒有送出總數時（較舊的 daemon），數字不顯示。

| 按鍵／動作 | 在釘選列上 |
|---|---|
| `Enter` | 開啟 Collected Tracks 頁面（同 `g y`） |
| `Z`、`C-z`、*Add to queue* | 把所有收藏的曲目加到佇列尾端 |
| *Play next* | 把所有收藏的曲目加到正在播放的曲目之後 |
| *Add to playlist…* | 把所有收藏的曲目加到選擇的播放清單，與專輯相同 |
| `g a`、`C-space`（動作選單） | *Open*、*Add to queue*、*Play next*、*Add to playlist…*：沒有收藏、改名、描述、公開或刪除的動作 |
| `/` | 以名稱 `Collected Tracks` 比對，如同播放清單的標題，並計入符合數 |
| `s c`、`s <N> j`/`k`、`s m` | 無法被選取：在它上面按 `s c` 沒有作用，涵蓋到它的數量或動作模式只會選取播放清單 |
| `d d`、`d s` | 對它沒有作用 |
| `r`、*Go to radio* | 沒有作用 |

*Add to queue*、`Z`、*Play next* 與 *Add to playlist…* 需要所有曲目，因此會先抓取剩餘的頁面（`Loading 300 of 1 234…`，`Esc` 取消且不送出任何內容；超過 40 000 首則拒絕，同[從頁面播放與加入佇列](#playing-and-queueing-from-a-page)）。沒有收藏的曲目時不會送出任何內容，訊息列顯示 `Collected Tracks is empty`。

Collected Tracks 頁面（`g y`，或在釘選列上按 `Enter`）像其他曲目清單一樣列出你收藏的曲目。從任何地方加入或移除曲目的收藏後，只要音樂庫在歷史紀錄中就會重新抓取，釘選列的數字因此保持最新。

<a id="lists-load-as-you-scroll"></a>
### 清單隨捲動載入

每個清單都是一次抓取一頁：開啟頁面時抓第一頁，之後當游標接近最後一個已載入的列、距離不到一個視窗高度時，抓取下一頁。抓取期間，最後一列顯示 `Loading more…`；若抓取失敗，該列改為顯示錯誤訊息，下次游標移近清單尾端時會再試一次。視窗標題中的總數來自 Tidal，一開始就已知道，所以 `Collected Tracks (362)` 在所有列載入前就會顯示總數。`G` 會移到目前已載入的最後一列（因此會載入下一頁）。視窗的列在音樂播放時於背景載入，絕不會延遲按鍵反應。

每頁大小為 `app.toml` 中的 `page_size` 或環境變數 `TIDAL_PLAYER_PAGE_SIZE`（1–10 000，預設 100；播放清單與參與作品（credits）清單每頁最多抓取 50 筆）；見[設定項目](playback.md#settings)。

頁面抓取期間，其視窗顯示 `Loading…`。抓取失敗時，頁面中會顯示錯誤訊息（`Could not load the library: Could not reach Tidal: …`、`Could not load Collected Tracks: <reason>`、`Album 123 was not found`、登入已過期的訊息）；`Backspace` 可返回，重新開啟該頁面會再試一次。清單為空時會明確說明：`No playlists yet`、`No albums in your collection yet`、`No artists in your collection yet`、`No collected tracks yet`、`This album has no tracks`、`This playlist has no tracks`、`No top tracks`、`No albums`、`No credits`（篩選後沒有剩下任何項目時為 `No credits (37 hidden)`）。

無法連上播放器時（連上播放器的 TUI，而播放器已離線），仍可瀏覽已載入的頁面並使用歷史紀錄，但不會抓取任何新內容：此時開啟的頁面會顯示 `Disconnected from the player: reconnecting…`，並在播放器恢復後重新抓取。

<a id="the-artists-all-tracks"></a>
### 藝人的 *All tracks*

*All tracks* 是 Tidal 的「Credits for <artist>」：該藝人以演出者、詞曲作者、製作人或錄音工程師身分列名的所有曲目，依熱門程度排序。第一次將焦點移到它時才會抓取。寬視窗會在專輯旁顯示藝人在每首曲目上的角色類別（`Performer, Songwriter`）。

以下項目會被排除，並在視窗標題中顯示隱藏的數量（`All tracks (548 · 37 hidden)`）：沒有立體聲混音的版本（只有 Dolby Atmos，播放器無法解碼），以及**替代版本**：曲目的版本名稱，或曲名中括號內的部分或 ` - …` 後綴，屬於隱藏字詞之一，例如 `Instrumental`、`TV Size`、`Sped Up` 或 `Slowed + Reverb`。`Acoustic`、`Live` 與混音版本會保留。隱藏字詞由 `TIDAL_PLAYER_HIDE_VERSIONS` 設定；見[設定項目](playback.md#settings)。其他視窗會顯示所有版本。

<a id="the-role-filter"></a>
#### 角色篩選

在 *All tracks* 中按 `f` 會開啟彈出視窗，以核取方塊列出四種角色類別（Performer、Songwriter、Producer、Engineer），預設全部勾選。`j`/`k` 移動，`Space` 切換勾選，`Enter` 套用，`Esc` 取消。只會顯示藝人具有已勾選角色的曲目，標題會註明勾選了哪些（`All tracks (548 · Performer, Songwriter · 37 hidden)`）。捲動時仍會照常載入更多列。只要該頁面還在歷史紀錄中，篩選就會持續有效。

<a id="filtering-a-list"></a>
## 篩選清單

`/` 會篩選焦點視窗或佇列：開始輸入，視窗就只保留包含輸入內容的列，不分大小寫。所有清單都適用：音樂庫的視窗、Collected Tracks、專輯或播放清單的曲目、藝人頁面的四個視窗、搜尋頁面的結果、mix 列表、單一 mix 與電台。

```
│┌Collected Tracks (548 · /love▏ · 12 matches)───────────────────────────────┐│
││  1    Love Song               The Cure           Disintegration      3:29││
││  2    Lovely                  Billie Eilish      Lovely              3:20││
│…                                                                           │
```

**輸入。** 按下 `/` 後，每個按鍵都會輸入到篩選中（包括 `q`、`n`、`g` 與 `?`，不論 `keymap.toml` 如何對應），列會隨著輸入即時縮減。也可以貼上。

| 按鍵 | 輸入時 |
|---|---|
| 字元、`space`、貼上 | 加入篩選（最多 100 個字元） |
| `backspace` | 刪除最後一個字元 |
| `C-u` | 清空文字（繼續輸入） |
| `enter` | 停止輸入；保留篩選 |
| `esc` | 停止輸入並清除篩選 |
| `up`、`down`、`page_up`、`page_down` | 在符合的列之間移動 |
| `C-c` | 離開 |

**比對方式。** 輸入的內容（包括空白）必須原樣出現在該列的某一個欄位中：曲目的曲名、版本、藝人或專輯；專輯的名稱、藝人或年份；播放清單的名稱；藝人的名字；mix 的標題或副標題。不分大小寫（`RÓS` 找得到 `Rós`），但區分重音符號（`ros` 找不到）。因此 `hell ab` 找得到 *Hell Above*，`the veil` 找得到所有 *Pierce The Veil* 的曲目，而 `pierce hell` 什麼也找不到，因為沒有單一欄位同時包含兩者。

**保留的篩選。** 按 `enter` 後，按鍵照常作用於顯示的列：在曲目上按 `enter` 會從該曲開始播放**符合的曲目**（清單尚未完整載入時，會像沒有篩選時一樣先載入整份清單）；`Z`、`g a`、`r`、佇列與你自己清單上的 `d d`，以及動作，都作用於選取的列。`esc` 清除篩選（只清篩選：[選取](#selecting-rows)保留），`/` 編輯篩選。每個視窗有自己的篩選，切換視窗、透過歷史紀錄返回或頁面重新載入時都會保留；新開啟的頁面與新的搜尋則沒有篩選。在 *All tracks* 中，角色篩選與文字篩選會同時套用。

**標題**會顯示篩選與符合的列數：`Collected Tracks (548 · /love · 12 matches)`、`Queue (40 · /veil · 9 matches)`；輸入時，文字後面會有游標。沒有符合的列時，視窗會顯示 `No rows match "xyz"`。在佇列上，項目保留它們在佇列中的位置編號，且只有在有推薦項目符合時才會顯示 `Suggested`。

**隨捲動載入的清單。** 篩選只比對目前已載入的列，但會自動載入更多：只要游標下方符合的列少於一個視窗的高度，就會一次一頁地載入下一頁，直到符合的列足夠或清單已完整（期間符合的列下方會顯示 `Loading more…`）。`esc` 會停止載入。

<a id="sorting-a-list"></a>
## 排序清單

`S` 加上第二個鍵會排序焦點的曲目視窗；`S l a` 與 `S l r` 排序音樂庫。排序只是視窗顯示列的順序：不會改變 Tidal、佇列或其他客戶端上的任何東西，且每個視窗有自己的排序。

| 按鍵 | 指令 | 排序依據 |
|---|---|---|
| `S t` | `SortTrackByTitle` | 曲名，再依版本，A 到 Z |
| `S a` | `SortTrackByArtists` | 顯示的藝人名稱，再依曲名，A 到 Z |
| `S A` | `SortTrackByAlbum` | 專輯名稱，A 到 Z（同一張專輯的曲目維持原本順序） |
| `S d` | `SortTrackByDuration` | 最短的在前（沒有長度的曲目排最後） |
| `S D` | `SortTrackByAddedDate` | 曲目的加入日期，最新的在前 |
| `S r` | `ReverseTrackOrder` | 反轉視窗目前顯示的順序 |
| `S l a` | `SortLibraryAlphabetically` | 在音樂庫頁面：播放清單與專輯依名稱（專輯再依藝人），藝人依名字 |
| `S l r` | `SortLibraryByRecent` | 在音樂庫頁面：回到最近加入的在前 |

```
│┌Collected Tracks (548 · by title, reversed)─────────────────────────────────┐│
││  1    Zombie                  The Cranberries    No Need to Argue    5:06││
││  2    Yellow                  Coldplay           Parachutes          4:29││
│…                                                                           │
```

**作用的地方。** 曲目排序作用於曲目視窗：Collected Tracks、專輯或播放清單的曲目、藝人頁面的 *Top tracks* 與 *All tracks*、搜尋頁面的 *Tracks*、mix 與電台的曲目。在其他視窗（專輯、播放清單、藝人、mix、佇列、仍在載入的頁面）上它們什麼也不做，且[按鍵說明](#the-keys-help)會將它們顯示為暗色。`S D` 需要日期，只有 Collected Tracks 與播放清單的曲目有：其他地方訊息列會顯示 `This list has no added dates`。音樂庫的排序可從音樂庫頁面的任何視窗使用，會同時排序 Playlists、Albums 與 Artists 三個視窗，在其他頁面上什麼也不做；Collected Tracks 仍固定在 Playlists 的最前面。

**順序與 Tidal 的順序。** 文字比較不分大小寫（`abba` 與 `ABBA` 相等；`Ásgeir` 排在 `Zola` 之後，因為不折疊重音符號），鍵相同的列維持 Tidal 的順序。已排序視窗上的 `S r` 會在升冪與反轉之間切換；在 Tidal 順序的視窗上，它顯示反轉的 Tidal 順序（最舊的收藏在前、播放清單從尾端開始）。再按一次目前使用的排序鍵（在依曲名排序的視窗上按 `S t`），視窗就回到 Tidal 的順序；按另一個鍵則換成該排序。

**隨捲動載入的清單。** 排序需要整份清單，因此在尚未完整的清單上，會先載入全部（訊息列顯示 `Loading 300 of 1 234…`；`Esc` 取消，且不排序），再排序。載入失敗則不排序。

**列。** 游標會留在原本的曲目上，不論它移到哪裡。[篩選](#filtering-a-list)與[角色篩選](#the-role-filter)套用於排序後的列，列號從顯示的列開始計算。在曲目上按 `Enter` 會播放**顯示的列**，所以排序過的清單依排序後的順序播放；對整份清單按 `Z` 與 *Add to playlist…* 仍以 Tidal 的順序送出。[選取](#selecting-rows)的列在排序後仍然保留，`s a` 會依顯示的順序播放或加入佇列。移除（`d d`、`d s`）作用於你看到的那一列。在已排序的視窗中，`C-k`/`C-j` 不會移動曲目並顯示 `Clear the sort to move tracks`：先再按一次目前使用的排序鍵。

**標題**會說明視窗如何排序：`Collected Tracks (548 · by title)`、`Collected Tracks (548 · by title, reversed)`、`Tracks (12 · reversed)`（反轉的 Tidal 順序），保留篩選時為 `Collected Tracks (548 · by artists · /love · 12 matches)`。名稱有 `by title`、`by artists`、`by album`、`by duration`、`by added date`，音樂庫中則是 `by name`。

**維持多久。** 曲目視窗的排序屬於它所在的頁面，和篩選一樣：返回與前進會保留它，重新載入的頁面（重新連線、編輯播放清單）會保留它並排序新的列，新開啟的頁面從 Tidal 的順序開始，新的搜尋會清除搜尋頁面的排序。音樂庫的排序則在這次執行期間保留：`g l` 會依你離開時的樣子開啟音樂庫。跨執行不會記住任何排序。

這些是預設按鍵；可像任何指令一樣在 `keymap.toml` 中綁定（[設定](config.md#commands)）。把排序綁在 `s` 之下的 spotify-player `keymap.toml` 仍可載入：其中的 `s a`（`SortTrackByArtists`）會取代預設的 `s a`（`SelectionActions`），不會顯示通知，和綁定任何預設本身的按鍵一樣。

<a id="selecting-rows"></a>
## 選取多列

每個列出多列的視窗（頁面的清單、搜尋頁面的四個視窗、佇列）都有自己的**選取**：你標記的列，之後 `s` 開頭的按鍵會一併對它們操作。不需要進入任何模式：下面的按鍵會把列加入選取或移出選取；作用於游標所在列的按鍵（`enter`、`a`、`d d`、`g a`）不論選了什麼，仍然只作用於游標所在的列。

```
│┌Tracks (12 · 2 selected)────────────────────────────────────────────────────┐│
││+   1  Collide With The Sky      Pierce The Veil    Collide With The Sky 4:01││
││+   2  Hell Above                Pierce The Veil    Collide With The Sky 3:32││
││    3  A Match Into Water        Pierce The Veil    Collide With The Sky 4:22││
```

被選取的列前面有 `+ `（其他列是兩個空格，欄位因此不會移動；選取為空的視窗不畫標記欄，寬度不到 10 欄的視窗只用樣式表示選取），並使用佈景主題的 `selected_row`（見[元件](config.md#components)；預設為 `Bold`）繪製，疊在游標所在列自己的 `selection` 樣式之下。視窗標題會在篩選的項目之後列出數量：`Tracks (12 · 2 selected)`、`Collected Tracks (548 · /love · 12 matches · 3 selected, 1 hidden)`，動作模式（motion）開啟時再加上 `· motion`。把焦點移到另一個視窗時，每個視窗各自保留自己的選取。

| 按鍵 | 命令 | 作用 |
|---|---|---|
| `s c` | `SelectCurrent` | 選取游標所在的列，若已選取則取消；游標不動 |
| `s j`、`s 5 j` | `SelectDown` | 從游標往下選取 1 列（游標所在的列）或 `N` 列；游標停在最後一列 |
| `s k`、`s 5 k` | `SelectUp` | 同上，往上 |
| `s m` | `SelectMotion` | 從游標所在列開始動作模式；再按一次 `s m` 結束 |
| `s a` | `SelectionActions` | 開啟[選取的動作](#the-selection-actions) |
| `d s` | `RemoveSelection` | 從所在清單[移除選取的列](#confirming-removals) |

單獨按 `s` 沒有作用；按下後稍候，[提示](#key-hints)會列出可以接著按的按鍵。`N` 是在 `s` 之後輸入的一個或多個數字鍵：`s 5 j` 選取 5 列，`s 1 2 k` 選取 12 列。只有 `SelectDown` 與 `SelectUp` 接受數量；數量為 0，或數字後面接其他按鍵，會取消整個按鍵序列。選取已選取的列仍是已選取，超出清單尾端的列不存在（在倒數第三列按 `s 9 j` 只會選取三列）。在隨捲動載入的清單中，尚未載入的列不會被選取；游標移到尾端時，會照常載入下一頁。

**動作模式（motion）。** `s m` 把游標所在列記為錨點；模式開啟期間，從錨點到游標（不論往哪個方向）的每一列都顯示為已選取，不論游標如何移動（`j`、`k`、`G`、`g g`、`C-f`……）。再按一次 `s m` 會結束模式，並把這些列加入選取；先前已選取的列仍保持選取。`s a` 與 `d s` 會對含有該範圍的選取操作，並結束模式。模式中 `s c` 沒有作用（游標所在列一定在範圍內），按鍵說明會把它變暗。設定了篩選時，範圍是錨點與游標之間顯示出來的列。把焦點移到另一個視窗時，範圍會加入選取。

**清除。** 沒有開啟任何彈出視窗、輸入提示或篩選輸入時，`esc` 會清除焦點視窗的選取（以及動作模式，範圍也一併清除）。視窗保留著[篩選](#filtering-a-list)時，第一次 `esc` 只清除篩選、選取保留，所以可以先篩選、選取，再按 `esc` 看回整份清單，選取的列仍在；再按一次 `esc` 才清除選取。換頁會清除離開的頁面上所有的選取，經由歷史記錄回來也不會恢復。成功的動作會清除該視窗的選取；失敗的動作則保留；清單重新取得的視窗（寫入之後）會失去選取，但失敗動作的列除外：重新載入的清單中會依它們是什麼（曲目、專輯、藝人或播放清單）再次選取，捲動到它們時也一樣，直到你清除選取或自己更動選取為止。離開佇列的項目也會從選取中消失。

**篩選。** 被[篩選](#filtering-a-list)隱藏的列仍保持選取並會被操作；標題會說明隱藏了幾列（`2 selected, 1 hidden`），清除篩選後它們仍是已選取。在篩選中選取，只會選取顯示出來的列。

<a id="the-selection-actions"></a>
### 選取的動作

有選取時按 `s a`，會開啟標題為 `N selected` 的彈出視窗，列出適用於每一個選取列的動作（沒有選取時沒有作用，按鍵說明也會把它變暗）。動作依清單的順序作用於這些列，被隱藏的列也包括在內：

| 動作 | 按鍵 | 列出的條件 |
|---|---|---|
| *Play* | `p` | 一律列出（藝人除外）：這些列取代佇列，第一首開始播放 |
| *Play next* | `N` | 一律列出（藝人除外） |
| *Add to queue* | `a` | 一律列出（藝人除外） |
| *Add to playlist…* | | 這些列是曲目 |
| *Add to Collected Tracks* | | 選取的列全是曲目，且依清單所知至少有一首還不在 Collected Tracks |
| *Remove from Collected Tracks* | | 選取的列全是曲目，`d s` 會從 Collected Tracks 移除的地方 |
| *Add to collection* | | 其他的選取（專輯、藝人、播放清單），依清單所知至少有一列還不在你的收藏中 |
| *Remove from collection* | | 其他的選取，`d s` 會從你的收藏移除的地方 |
| *Remove from this playlist* | | 你的播放清單的曲目 |
| *Remove from queue* | | 佇列 |

`j`/`k`、`enter` 與 `esc` 的作用與其他彈出視窗相同，`p`、`N` 與 `a` 會立即執行對應的動作，因此 `s a p` 就能播放選取的列。導覽類動作（*Open*、*Go to album*、*Go to artist*、*Go to radio*）一律不會列出：它們只作用於一列。*Add to playlist…* 會開啟播放清單選擇器，曲目加入後選取會清除（在選擇器按 `esc` 則保留）。

<a id="search"></a>
## 搜尋

`g s` 開啟搜尋頁面：一列輸入框（`Search: `）且游標在其中、一列**最佳結果**，以及四個視窗：上方是 *Tracks* 與 *Albums*，下方是 *Artists* 與 *Playlists*。

```
│Search · "pierce the veil"                                                    │
│Search: pierce the veil                                                       │
│Top hit: Pierce The Veil · artist                                             │
│┌Tracks (223)──────────────────────┐┌Albums (55)──────────────────────────────┐│
││King For A Day    Pierce The Veil ││Collide With The Sky  Pierce The Veil 2012││
││Hell Above        Pierce The Veil ││The Jaws Of Life      Pierce The Veil 2023││
│┌Artists (7)───────────────────────┐┌Playlists (3)────────────────────────────┐│
││Pierce The Veil                   ││Pierce The Veil Essentials          15   ││
│…                                                                             │
```

**輸入。** 輸入框有游標時，每個按鍵都會輸入到框中，因此 `q`、`n`、`Space` 與 `g` 不會傳到播放器；也可以貼上。`Backspace` 刪除最後一個字元（輸入框為空時沒有作用），`Ctrl-u` 清空輸入框，查詢字串最長 200 個字元。`Ctrl-c` 仍會離開，`Ctrl-q` 仍會返回。

**搜尋。** `Enter` 執行搜尋（輸入框為空時沒有作用）。各視窗先顯示 `Loading…`，接著顯示 Tidal 的結果與總數，游標移到最佳結果（若無，則移到第一個有結果的視窗）。在同一頁面上再次搜尋會取代原有結果。Tidal 的**最佳結果**是它認為最符合的項目，可以是任何類型：`Pierce The Veil · artist`、`Collide With The Sky · album`、一首曲目或一個播放清單；Tidal 沒有提供時就不顯示最佳結果列。

**移動。** `Tab` 與 `Shift-Tab` 依序在輸入框 → 最佳結果 → Tracks → Albums → Artists → Playlists → 輸入框之間移動。在視窗上，每個按鍵的作用都和其他頁面相同（游標按鍵、`Enter`、`Z`、`g a`、`Backspace`……），`/` 會[篩選](#filtering-a-list)該視窗的結果，`g s` 則回到輸入框。在輸入框中按 `Esc` 會移到結果。透過歷史紀錄回到搜尋頁面時，查詢字串與結果都保持離開時的樣子；從其他頁面按 `g s` 則會開啟一個新的空白搜尋頁面。

**結果隨捲動載入**，一次 20 筆（`TIDAL_PLAYER_SEARCH_PAGE_SIZE`，1–1000；見[設定項目](playback.md#settings)），直到視窗載入 Tidal 的所有結果為止（每個查詢 Tidal 最多只有幾百筆）。只有 Dolby Atmos 版本的曲目會被排除，因為播放器無法播放，所以標題中的總數可能略多於實際的列數。

**播放。** 在結果曲目上按 `Enter` 會播放該曲目，並將 *Tracks* 中**已載入**的曲目依結果順序排入它的前後：剛搜尋完時是 20 首；想排入更多曲目，請先往下捲動。不會為了這個佇列另外抓取任何內容。在最佳結果上按 `Enter`，若是曲目則作用相同（最佳結果曲目若不在已載入的列中，會先播放它，再接已載入的列），若是專輯、藝人或播放清單則開啟其頁面。專輯、藝人與播放清單會開啟各自的頁面；`Z` 與[動作](#actions)的作用與其他頁面相同（搜尋結果中的播放清單一律不視為你自己的）。

沒有符合的結果時顯示：`No tracks found`、`No albums found`、`No artists found`、`No playlists found`。搜尋失敗時，頁面中會顯示 `Could not search: <reason>`。

<a id="mixes-and-radio"></a>
## Mix 與電台

`g m` 開啟你的 **mix**：每日 mix、*My Daily Discovery* 與 Tidal 為你建立的其他 mix，依 Tidal 的順序排列，每列先顯示標題再顯示副標題（`My Mix 1  Pierce The Veil, Sleeping With Sirens and more`），放不下時以 `…` 截斷。在 mix 上按 `Enter` 開啟其頁面：標題列是 mix 的標題，頁面至少 8 列高時，其下以暗色顯示副標題，再來是它的曲目。mix 是像專輯一樣的曲目清單：在曲目上按 `Enter` 會播放它，並將 mix 的其餘曲目排入佇列；在 mix 上按 `Z` 沒有作用（請先開啟它），它的動作選單只有 *Open*。

在選取的曲目或藝人上按 `r`（任何頁面，包括佇列）會開啟它的**電台**：`<track> Radio · <artists>` 或 `<artist> Radio`，最多 100 首 Tidal 推薦的曲目。在你於曲目上按 `Enter`（播放它，並將電台其餘曲目排入佇列）或 `Z` 之前，不會播放任何東西，佇列也維持原樣。[動作](#actions)選單中的 *Go to radio* 作用相同，綁定在其他按鍵的 `[[actions]]` 項目亦同（見[設定](config.md#actions)）；專輯、播放清單與 mix 沒有電台。

這些頁面一次完整送達，因此沒有隨捲動載入，且每次開啟都會重新抓取；`Backspace` 會回到保持離開時樣子的頁面。頁面中的訊息：`No mixes yet`、`This mix has no tracks`、`No radio for this track`、`No radio for this artist`（Tidal 沒有它的電台，並非失敗），失敗時為 `Could not load the mixes: <reason>`、`Mix <id> was not found`、`Track 1 was not found`、`Artist 1 was not found`。曲目列與其他頁面相同，無法串流的曲目以暗色顯示。

<a id="browse"></a>
## 瀏覽

`g b` 開啟**瀏覽**頁面：Tidal 為你精選的內容，而不是你已經擁有的。它是一個窗格、四個分頁，以 `[` 與 `]` 切換：

| 分頁 | 列 |
|---|---|
| *Discover* | *Home*、*Staff picks*、*For you*，接著是 *New*、*Top*、*HiRes* 與 *Clean Content* |
| *Genres* | Hip-Hop、Pop、… |
| *Moods & Activities* | Tidal 列出的心情與活動 |
| *Decades* | 各個年代 |

根頁面的每一列都是**連結**：按 `Enter` 開啟它指向的頁面，標題列顯示該頁面的標題。*Home* 是 Tidal 的個人首頁（你最近播放的內容與推薦）；*Staff picks* 是編輯精選首頁；*For you* 是 Tidal 自己的 `for_you` 頁面。*Discover* 以外的分頁名稱是 Tidal 的，因此會隨它的用字。

連結開啟的頁面，**每個區段一個分頁**，依 Tidal 的順序排列，以區段的標題命名（`New Albums`、`Essentials`；沒有標題的區段以其內容命名：`Tracks`、`Albums`、`Playlists`、`Artists`、`Mixes`、`More`）。只有一個區段的頁面不顯示分頁列，看起來就像一份清單。分頁列會顯示放得下的所有分頁，並一定包含目前分頁（以反白顯示），某一側還有更多分頁時以 `…` 表示；寬度不到 60 欄時只顯示目前分頁的名稱與 `[ ]`，與藝人頁面相同。太長的區段標題在分頁列中會被截斷，在視窗標題中則完整顯示。

```
┌Discover (7) │ Genres │ Moods & Activities │ Decades  [ ]───────────────────┐
│Home                                                                        │
│Staff picks                                                                 │
│For you                                                                     │
```

- 各列的繪製與其他頁面相同：曲目如播放清單中的樣子，專輯如收藏庫中的樣子，依此類推。**包含多種類型**的區段（只有 *Home* 有）會在每一列前面加上類型：`Track`、`Album`、`Playlist`、`Artist`、`Mix`
- 在專輯、播放清單、藝人或 mix 上按 `Enter` 開啟該頁面；在曲目上按 `Enter` 會播放它，並把區段中它之後的曲目加入佇列（在包含多種類型的區段中，只有曲目會加入佇列）；`Z`、[動作](#actions)、[選取](#selecting-rows)、`/` 與 `g a` 在列上的作用與其他地方相同。連結沒有動作，也無法被選取
- 區段會隨捲動載入，與任何清單相同。*Home* 的區段先顯示預覽，並在其分頁第一次顯示時抓取完整清單：完整清單送達前，分頁名稱以 `…` 結尾，游標維持在原位；若抓取失敗，預覽會保留，訊息列會說明原因
- `Backspace` 回到你離開時的頁面，分頁與游標都維持原樣，不會重新抓取；從其他頁面按 `g b` 會重新抓取根頁面
- 影片一律不顯示：影片清單、影片 mix 與只由影片組成的播放清單都會被略過，非立體聲的曲目也是。內容全被略過的頁面會顯示 `Nothing to show here`
- *Home* 來自 Tidal 一個沒有公開文件的來源；若它失敗，頁面會顯示 `Home is not available: Tidal answered <status>`，瀏覽的其餘部分仍可使用。Tidal 不認得的頁面會顯示 `Page <path> was not found`

[`app.toml`](config.md#apptoml) 的 `hide_browse_pages` 列出不顯示連結的頁面，以 `pages/` 之後的名稱表示；預設值 `["videos", "tidal_magazine"]` 會隱藏依上述規則後沒有內容可顯示的那兩個頁面。規格：[0024](../specs/zh-TW/0024-browse.md)。

<a id="lyrics"></a>
## 歌詞

`l`（或 `g L`）會在一個標題為 `Lyrics` 的視窗中開啟**正在播放曲目的歌詞**。此頁面跟隨播放器：目前曲目改變時（你按 `n`、自動播放接著下一首），只要它在最上層，就會顯示 `Loading…`，接著顯示新曲目的歌詞；開過其他頁面後回到它，會看到原本的內容，只有在期間曲目已改變時才會重新抓取。暫停或停止的曲目會保留歌詞與高亮。

```
┌Lyrics (synced)───────────────────────────────┐
│Lantern 5 drifts down the river               │  dim: played
│Lantern 6 drifts down the river               │
│Lantern 7 drifts down the river               │
│Lantern 8 drifts down the river               │
│Lantern 9 drifts down the river               │
│Lantern 10 drifts down the river              │  cyan, bold: the current line
│Lantern 11 drifts down the river              │
└──────────────────────────────────────────────┘
```

- **同步歌詞**（Tidal 有這首曲目的逐行時間）：視窗標題為 `Lyrics (synced)`。正在唱的那一行以 `lyrics_playing` 繪製，之前的行用 `lyrics_played`，其餘維持畫面的樣式（見[元件](config.md#components)）。視窗會捲動，讓目前這一行停在視窗的中間列；歌曲開頭時則停在頂端。沒有文字的計時行是一個空列，在它是目前這一行時畫成 `♪`。跳轉播放位置時，高亮會跟著移動
- **手動捲動**：清單按鍵（`j`、`k`、`C-f`、`C-b`、`g g`、`G`、方向鍵）會捲動歌詞。對同步歌詞而言，第一次按下就會停止跟隨：標題變成 `Lyrics (synced) · scrolled`，畫面停在你放的位置，高亮則繼續移動。`Esc` 會跳回目前這一行（若開著彈出視窗，則先關閉彈出視窗）。換曲後會再次跟隨
- **純文字歌詞**（沒有計時行）：照 Tidal 給的文字，從頂端開始，以同樣的按鍵捲動，不做高亮
- 比視窗寬的行會依顯示寬度換行（CJK 字元佔兩欄），且換行後的每一列都會高亮。Tidal 標示為由右至左的歌詞會靠右對齊；字元以邏輯順序送出，由終端機排序，因此不支援雙向文字的終端機可能會顯示成相反的順序
- 其他作用在列上的按鍵（`Enter`、`Z`、動作）在這裡什麼都不做，也沒有游標
- 視窗中的訊息：`Loading…`、`No lyrics for this track`（純音樂，或 Tidal 沒有歌詞）、`Nothing playing`（沒有目前曲目），失敗時為 `Could not load the lyrics: <reason>`（例如 `Tidal answered 429: try again in a moment`）

<a id="logs"></a>
## 記錄

`g o` 開啟**記錄**頁：播放器與這個 TUI 本身的記錄行，最舊的在最上面、最新的在最下面，放在一個標題為 `Logs` 的視窗中。當發生訊息列說明不了的問題時，就來這裡看：被拒絕的更新權杖、無法保留的音效卡、重新連線的串流、損毀的狀態檔。設計文件：[spec 0027](../specs/zh-TW/0027-logs-page.md)。

```
┌Logs──────────────────────────────────────────────────────────────────────────┐
│13:04:08 INFO  tidal_player::player::runtime: client connected client=3       │
│13:04:09 WARN  tidal_player::player::reserve: cannot reserve card 1: busy     │  黃色
│13:04:11 ERROR tidal_player_api::auth: refresh token rejected: run            │  紅色
│"tidal-player login"                                                          │
└──────────────────────────────────────────────────────────────────────────────┘
```

- **記錄行**：`HH:MM:SS LEVEL target: text`，為本地時間。target 是記錄該行的模組（`tidal_player::player::reserve`），因此看得出一行來自播放器或這個 TUI（`tidal_player::tui::…`）。比視窗寬的行會依顯示寬度換行。`ERROR` 行以 `error` 元件的樣式繪製，`WARN` 行以佈景主題調色盤的 `yellow` 繪製，其餘維持畫面的樣式
- **誰的記錄**：連上[常駐程式](daemon.md#attaching-a-tui)的 TUI 顯示常駐程式的記錄（透過播放器的協定向它索取），並依時間與自己的少數幾行合併。獨立模式的 TUI 只有一份記錄。此頁保留最後 1000 行
- **跟隨**：頁面開啟時停在最新的行並跟隨：新行約一秒內出現並捲動畫面，且只有在此頁位於最上層時才會索取。清單按鍵（`j`、`k`、方向鍵、`C-f`、`C-b`、`page_down`、`page_up`、`g g`、`G`）以記錄行為單位捲動。不在底部的畫面會停在它顯示的行上，新行抵達時不動，標題顯示 `Logs · scrolled`。回到底部（`G`）或按 `Esc` 會再次跟隨
- **篩選**：`/` 如同篩選清單一樣篩選記錄行（見[篩選清單](#filtering-a-list)）：只留下文字包含你輸入內容（不分大小寫）的行，標題顯示 `Logs · /reserve · 3 matches`。`Enter` 保留篩選，`Esc` 清除（先清除保留的篩選，再回到跟隨）
- **匯出**：`e` 把此頁持有的記錄行（保留篩選時只有符合的；不論是否在畫面內，全部都會寫出）寫入快取目錄（`$TIDAL_PLAYER_CACHE_DIR`，否則 `$XDG_CACHE_HOME/tidal-player`，否則 `~/.cache/tidal-player`）中的新檔案 `tidal-player-logs-YYYYMMDD-HHMMSS.log`，只有你能讀寫（權限 `0600`），訊息列會顯示 `Exported 42 log lines to <path>`。同一秒內重複的名稱會加上 `-2`、`-3`……，絕不覆寫任何檔案。斷線時也可使用已顯示的行；沒有可寫的行時會顯示 `No log lines to export`
- 作用於某一列的按鍵（`Enter`、`Z`、動作、`s …`、`d …`、`r`）在此不做任何事，也沒有游標
- 視窗中的訊息：`Loading…`、`No log lines yet`、`Logging is off: set log_level in app.toml`、`Could not load the log: <reason>`（已顯示的行會保留，一秒後再次索取），以及播放器消失時的斷線訊息

<a id="what-is-logged-and-where"></a>
### 記錄什麼、記在哪裡

每個播放器（獨立模式、[常駐程式](daemon.md#the-log)、`play`）都會在其狀態目錄寫入 `tidal-player.log`。[`app.toml`](config.md#apptoml) 的 `log_level`（預設 `info`；`off`、`error`、`warn`、`info`、`debug`、`trace`）是本程式各 crate 保留的最低等級；其他 crate（`reqwest`、`zbus` 等）的記錄無論設定為何都只保留 `warn` 以上，因為 HTTP crate 較低等級的記錄可能含有工作階段的標頭。設為 `off` 時什麼都不保留，也不建立檔案。連上播放器的 TUI 只在記憶體中保留自己的記錄行。

記錄的內容依類別如下（訊息之後的文字是 `name=value` 欄位）：

- **一次執行的過程**，在 `info`：`starting version=… mode=… log_level=… config=…`（每個保留記錄的行程的第一行；`mode` 為 `standalone`、`daemon`、`play` 或 `client`）；開啟輸出裝置時的 `device opened device=… format=… rate=… channels=… bit_perfect=…`（第一首曲目、暫停時放掉裝置之後、更換裝置之後）；`device released device=…`；每首開始播放的曲目各一行 `playing track=… title=… quality=… requested=…`，Tidal 實際給的音質會與你要求的並列；`stopped`；`login required`（警告）與 `login restored`；`shutting down reason=…`（`quit`、`shutdown command`、`signal` 或 `player gone`）。在 `debug` 時，播放器還會記錄 `client connected` 與 `client disconnected`：若狀態列每秒執行一次 `tidal-player playback status`，這些行在 `info` 會塞滿記錄
- **你被告知的事**，在 `warn`，讓已被畫面取代的訊息仍然找得到：播放器以錯誤回答請求時的 `request failed request=… reason=…`，指出請求的名稱（`SetDevice`、`Page` 等）與原因；播放視窗的訊息改變時的 `message text=…`（`Could not save the playback state: …`、失敗的 hook 指令、開不起來的裝置）；以及 TUI 端的 `disconnected reason=…`（連線中斷或版本不合）、`reconnected`、`notice text=…`（啟動時 `keymap.toml` 或 `theme.toml` 被略過的項目）與 `export failed reason=…`
- **當機（panic）**：一行 `ERROR`，`panic location=<file:line:column> message=<panic 的訊息>`，在還原終端機、印出報告之前就寫入記錄檔。若當下記錄正忙（panic 發生在它寫入的途中），這一行會被略過
- **絕不記錄**：權杖或 `Authorization` 標頭、串流或封面的 URL（只留主機名稱）、你帳號的名稱、電子郵件或 ID，以及請求所帶的內容：請求只記名稱，從不引述內容

<a id="playing-and-queueing-from-a-page"></a>
## 從頁面播放與加入佇列

| 按鍵 | 對象 | 作用 |
|---|---|---|
| `Enter` | 頁面上的曲目 | 以**該清單的所有曲目**依顯示順序取代佇列，並播放你選的那一首，播完後佇列會繼續往下播 |
| `Enter` | 佇列中的曲目 | 播放該項目 |
| `Enter` | 專輯、播放清單、藝人或 mix | 開啟其頁面（不會播放） |
| `Z`, `Ctrl-z` | 曲目 | 加到佇列尾端；若沒有在播放則開始播放 |
| `Z`, `Ctrl-z` | 專輯或播放清單 | 將其所有曲目加到佇列尾端 |
| `Z`, `Ctrl-z` | 藝人或 mix | 沒有作用 |
| `d d` | 你自己清單中的列 | 先詢問（見[移除前的確認](#confirming-removals)）；`y` 從佇列（移除正在播放的項目時會接著播下一首）、你的播放清單或你的收藏移除該項目 |

在曲目上按 `Enter` 需要完整的清單，因此只載入部分的清單會先抓取到最後：播放視窗的訊息列會顯示 `Loading 300 of 1 234…`，按 `Esc` 可取消，且不會送出任何內容。超過 40 000 首曲目的清單會被拒絕（`Too many tracks to queue at once (N)`）。

<a id="actions"></a>
## 動作

`g a` 或 `Ctrl-Space` 會開啟一個小型動作選單，列出可對選取列執行的動作，標題為該項目的名稱；`a` 則對正在播放的曲目開啟（沒有在播放時沒有作用）。`j`/`k` 移動，`Enter` 執行動作並關閉選單，`Esc` 關閉。

| 對象 | 動作（依此順序） |
|---|---|
| 頁面上的曲目 | *Go to album*、*Go to artist: <name>*（每位藝人一項）、*Go to radio*、*Add to queue*、*Play next*、*Add to Collected Tracks*、*Remove from Collected Tracks*、*Add to playlist…*，在你自己的播放清單頁面上還有 *Remove from this playlist*，最後是 *Copy link* |
| 佇列中的項目，或正在播放的曲目 | *Go to album*、*Go to artist: …*、*Go to radio*、*Play next*（正在播放的曲目沒有此項）、*Remove from queue*、*Add to Collected Tracks*、*Remove from Collected Tracks*、*Add to playlist…*、*Copy link* |
| 專輯 | *Open*、*Go to artist: …*、*Add to queue*、*Play next*、*Add to collection*、*Remove from collection*、*Add to playlist…*、*Copy link* |
| 播放清單 | *Open*、*Add to queue*、*Play next*、*Add to collection*、*Remove from collection*（你自己的播放清單沒有這兩項）、你自己的播放清單另有[編輯](#editing-your-playlists)與[追蹤](#artist-tracking-playlists)動作及 *Delete playlist*、*Copy link* |
| 藝人 | *Open*、*Go to radio*、*Track in playlist…*（[追蹤](#artist-tracking-playlists)）、*Add to collection*、*Remove from collection*、*Copy link* |
| Mix | *Open*、*Copy link* |
| 音樂庫 Playlists 中釘選的 *Collected Tracks* 列 | *Open*、*Add to queue*、*Play next*、*Add to playlist…*（後三項會先載入所有收藏的曲目） |

沒有專輯的曲目不會出現 *Go to album*。曲目加入 *Collected Tracks*，專輯、藝人或播放清單加入你的 *collection*（[原因](#the-library-and-collected-tracks)）。Tidal 目前無法查詢單一項目是否已收藏，因此 *Add to Collected Tracks* 與 *Remove from Collected Tracks*（或 *Add to collection* 與 *Remove from collection*）都會列出；不適用的那一項執行了也無妨。

<a id="collection-and-playlists"></a>
### 收藏與播放清單

結果會顯示在播放視窗的訊息列：`Added to Collected Tracks`、`Removed from Collected Tracks`（專輯、藝人或播放清單則是 `Added to collection`、`Removed from collection`）、`Added 12 tracks to <playlist>`、`Removed from <playlist>`、`Created <playlist>`、`Deleted <playlist>`，或錯誤訊息。顯示變動內容的頁面（Collected Tracks、音樂庫、播放清單）在變動後會重新抓取。

- **Add to playlist…** 會開啟第二個選單，在 *New playlist…* 之下列出你自己的播放清單（最新的在前）；`Enter` 將該曲目，或專輯的所有曲目，加到播放清單尾端。若曲目已在播放清單中（依已載入的內容判斷），會詢問 `Already in <playlist>: add again? (y/n)`
- **New playlist…** 會在頁面頂端那一列依序詢問 `Playlist name: ` 和 `Description (optional): `；`Enter` 進到下一步，接著建立私人播放清單並將曲目加入；`Esc` 取消；名稱為空時沒有作用
- **Remove from this playlist** 會詢問 `Remove <title> from <playlist>? (y/n)`；`y` 移除該位置的曲目。若播放清單在這段期間已於其他地方被更改，則不會移除任何內容（`The playlist changed: nothing was changed, try again`），並重新抓取該頁面
- **Delete playlist** 會詢問 `Delete <playlist>? (y/n)`；`y` 刪除，`n` 或 `Esc` 取消

<a id="editing-your-playlists"></a>
### 編輯你的播放清單

在音樂庫按 `N` 會建立私人播放清單，提示和 *New playlist…* 相同，共兩步。

音樂庫中你自己的播放清單，動作選單會多出：

- **Rename…** 會詢問 `Playlist name: ` 並帶入目前的名稱；`Enter` 儲存，`Esc` 取消。名稱為空或沒有變更時不會有任何改動
- **Edit description…** 會詢問 `Description: ` 並帶入目前的描述；`Enter` 儲存，內容為空就清除描述，`Esc` 取消。提示只有一行，所以修改內容時換行會變成空格。在[追蹤藝人](#artist-tracking-playlists)的播放清單上，它只編輯使用者的文字，並保留其下的狀態區塊
- **Make public** 或 **Make private** 會立即變更

Tidal 不會比對這三項在其他地方的變更：以最後儲存的為準。

在你自己的播放清單頁，`C-k` 和 `C-j` 會把游標所在的曲目上移、下移，游標跟著曲目走。該列會立即移動，變更在背景儲存，所以可以按住不放。在已載入的最後一列，`C-j` 會先載入下一頁。移動不會改變佇列。視窗有保留的篩選時（`Clear the filter to move tracks`）或在動作模式中（`Leave motion mode to move tracks`）無法移動。移動失敗時（例如播放清單已在其他地方被更改），訊息會說明原因，頁面會依 Tidal 的順序重新載入。

公開的播放清單會在頁面標題顯示 `public`，描述則顯示在標題下一列。

<a id="confirming-removals"></a>
### 移除前的確認

*Remove from Collected Tracks*、*Remove from collection*、*Remove from this playlist* 與 *Remove from queue* 在執行前會先詢問，方式與 *Delete playlist* 相同：`Remove <title> from Collected Tracks? (y/n)`、`Remove <title> from your collection? (y/n)`、`Remove <title> from <playlist>? (y/n)` 與 `Remove <title> from the queue? (y/n)`。按 `y` 執行；按 `n` 或 `Esc` 關閉詢問，不會送出任何內容。詢問針對的是你選的那一列，即使詢問開啟期間清單有變動也一樣。

`d d`（`RemoveSelectedItem`）會透過同一個詢問，把游標所在的列（設定了篩選時為篩選後的列）從它所在的清單移除：

| 視窗 | `d d` |
|---|---|
| 佇列 | *Remove from queue* |
| 你的播放清單的曲目 | *Remove from this playlist* |
| Collected Tracks（`g y`） | *Remove from Collected Tracks* |
| 音樂庫的 Albums 與 Artists | *Remove from collection* |
| 音樂庫的 Playlists：你追蹤的 | *Remove from collection* |
| 音樂庫的 Playlists：釘選的 *Collected Tracks* 列 | 沒有作用 |
| 音樂庫的 Playlists：你自己的 | *Delete playlist*：`Delete <playlist>? (y/n)`，即使 `confirm_removals` 關閉也會詢問 |
| 其他任何清單（專輯或你追蹤的播放清單的曲目、藝人頁面、搜尋結果、mix、電台） | 沒有作用：該清單不屬於你 |

- `d s`（`RemoveSelection`）會以同樣的詢問，從同樣的清單移除[選取的列](#selecting-rows)；詢問會寫出數量，並在下方逐列列出所有要移除的列（被隱藏的也包括在內），清單比彈出視窗長時可用 `j`/`k` 捲動：

  ```
  Remove 3 tracks from Road trip? (y/n)
    Collide With The Sky
    Bloom
    Holocene
  ```

  按 `y` 移除（從你的播放清單是一次寫入），訊息會說明數量：`Removed 3 tracks from Road trip`；若多次寫入中有些失敗，訊息會說明（`Removed 2 albums from collection; 1 failed`），失敗的列仍保持選取，清單重新取得之後也是，所以再按一次 `d s` 就會重試。在音樂庫的 Playlists 中，選取的你自己的播放清單會被刪除、你追蹤的會從收藏移除，合併在同一個詢問中（`Delete 2 playlists and remove 1 from your collection? (y/n)`，兩份清單分別列在 `Delete:` 與 `Remove from your collection:` 之下），即使 `confirm_removals` 關閉也會詢問。沒有選取，或在其他視窗中，`d s` 沒有作用
- 從動作選單、從 [`[[actions]]` 綁定](config.md#actions)（`DeleteFromLiked`、`DeleteFromPlaylist`、`RemoveFromQueue`）以及從 `d d` 執行時，詢問都相同
- 單獨按 `d` 沒有作用；啟用[按鍵提示](#key-hints)時，在佇列頁面按住 `d` 超過等待時間，會顯示 `d …` 提示框，列出 `d  remove from the list`
- 在 `app.toml` 中設定 `confirm_removals = false`（或 `TIDAL_PLAYER_CONFIRM_REMOVALS=off`）會讓這三個動作立即執行；*Delete playlist* 與 *add again?* 的詢問仍會出現。這不會改變按鍵：`RemoveSelectedItem` 仍是 `d d`。連上播放器的 TUI 使用自己的設定；見 [`app.toml`](config.md#apptoml)

<a id="artist-tracking-playlists"></a>
## 追蹤藝人的播放清單

你自己的播放清單可以**追蹤藝人**：之後 *Update contents…* 會找出這些藝人自各自上次更新以來發行的曲目，或他們的整份作品，讓你挑選要加入哪些。不會自動加入任何東西。

<a id="starting-and-changing"></a>
### 開始與變更

- **Track artists…**（在尚未追蹤藝人的你自己的播放清單的動作選單中）開啟 **Tracked artists** 彈出視窗：先列出該播放清單已追蹤的藝人（已勾選），再列出你收藏的藝人（未勾選）。`space` 勾選或取消勾選，`/` 篩選，`Enter` 儲存（`Tracking 3 artists in <title>`），`Esc` 不儲存直接關閉
- **Edit tracked artists…**（在已追蹤藝人的播放清單上）開啟同一個彈出視窗。若儲存時沒有勾選任何藝人，就等於 *Stop tracking*
- **Track in playlist…**（在藝人的列或頁面的動作選單中）開啟標題為 `Track <artist> in` 的播放清單選擇器：尚未追蹤藝人的播放清單會開始追蹤這位藝人，已追蹤的則會把這位藝人加進去（`Tracking <artist> in <title>`，或 `<title> already tracks <artist>`）。*New playlist…* 會建立一個以藝人命名且追蹤該藝人的播放清單
- **Stop tracking** 會詢問 `Stop tracking artists in <title>? Its update date is forgotten. (y/n)`（設定 `confirm_removals = false` 時不會詢問，見[確認移除](#confirming-removals)）；播放清單會保留它的曲目與你的描述

以上述方式新加入的藝人從 `never`（見下）開始；原本就被追蹤的藝人保留各自的日期。一個播放清單最多追蹤 50 位藝人，而它的整個描述（你的文字加上下方的區塊）最多 4000 個字元：變更超過任一上限時會告知（`Too many artists to track in <title> (at most 50)`、`The description of <title> would be too long`），且不會送出任何內容。只有你自己的播放清單可以追蹤藝人；已追蹤（follow）的播放清單與 *Collected Tracks* 不行。

<a id="where-it-is-kept"></a>
### 存放位置

被追蹤的藝人存放在該播放清單在 Tidal 上的描述裡，所以每個裝置與 Tidal 自己的應用程式看到的都一樣：在你的文字下方，有一個以 `[tidal-player]` 行開頭的區塊：

```
Songs I like from these artists.

[tidal-player] New tracks by the artists below are added by tidal-player. Edit them there, not here.
artist: 5003258 2026-12-08 TryHardNinja
artist: 9320271 never Nico Collins
```

每位藝人有自己的日期：最後一次為這位藝人確認或略過更新的那一天；還沒更新過的藝人是 `never`。播放器只顯示你的文字：在音樂庫的 Playlists 視窗中，該播放清單的列以 `↻ ` 開頭，其頁面標題以 `tracking <names>` 結尾（超過三位時為 `tracking 7 artists`）。如果狀態區塊被手動改到無法讀取（日期錯誤、出現不認得的行），這不算錯誤：該播放清單只是不再追蹤藝人，整個描述會當作文字顯示。舊版本追蹤的播放清單（區塊裡有 `since:` 行）也是這樣顯示：用 *Track artists…* 重新追蹤，藝人會從 `never` 開始。

<a id="updating"></a>
### 更新

一位藝人的更新會讀取：

- **從它的日期起**：自那一天以來的發行項目
- **從頭**：日期是 `never` 時，讀取這位藝人的整份作品，也就是專輯、EP、單曲與其*客串*的發行項目的每一頁。設定了 [`tracking_first_months`](config.md#apptoml) 時，則只往前讀那麼多個月。播放清單的內容不影響範圍：你已經有的曲目會從提供的結果中剔除，但不會縮短範圍

**Update contents…**（在已追蹤藝人的播放清單上）開啟 **Update** 彈出視窗，標題為 `Update <title>`：第一列是 *All artists*，接著依區塊的順序列出被追蹤的藝人，右側是各自的日期（`since 2026-12-08`、`never`）：

- `space` 勾選或取消勾選游標所在的藝人（*All artists* 不行），`/` 篩選，`Esc` 不更新直接關閉
- `Enter` 更新已勾選的藝人；沒有勾選時，更新游標所在的列：那位藝人，或在 *All artists* 上更新所有藝人
- 只追蹤一位藝人的播放清單不會開啟彈出視窗：動作會直接更新那位藝人

**Update contents from the start…** 開啟同一個彈出視窗，標題為 `Update <title> from the start`，每一列右側都寫 `from the start`：選定的藝人這一次會讀取整份作品（或 `tracking_first_months` 的範圍）。在你確認或略過這次更新之前，區塊不會改變。

更新時會顯示 `Looking for new tracks for <title>…`，隨著發行項目被找到與讀取，再變成 `Looking for new tracks for <title>… <done>/<total> releases`（`total` 會在讀取清單期間增加），並在背景持續進行；其他按鍵仍可使用，這段期間開啟的頁面照常載入。整份作品是幾百個請求，所以大型藝人的第一次更新要花幾分鐘：播放器同時最多進行 4 個請求，每秒最多開始 4 個；Tidal 回應請求太頻繁時，播放器會等待（最多 30 秒）再重試；仍然失敗的藝人會在下面被點名。

它保留藝人掛名（主要或客串）的曲目，剔除被 [`hide_versions`](config.md#apptoml) 隱藏的版本、播放清單已有的曲目（包含同一錄音的其他發行版本）以及重複的曲目，並把剩下的以最新發行的在前，顯示在 **New tracks** 頁面：

- 標題為 `New tracks for <title> · <N> tracks · since <date>`；有藝人讀取了整份作品時為 `· all releases`；有多位藝人時，`<date>` 是他們起始日中最早的一天。每列附上發行日期
- 和其他清單一樣：可播放、加入佇列、開啟動作選單、[篩選](#filtering-a-list)、[排序](#sorting-a-list)與[選取](#selecting-rows)
- **`u`**（`ConfirmUpdate`）把選取的曲目依顯示順序加入播放清單，然後移動日期。沒有選取任何曲目時，會針對顯示的列詢問 `Add all <N> tracks to <title>, skip them all, or cancel? (a/s/n)`：`a` 全部加入，`s` 什麼都不加、只移動日期（`Skipped <N> tracks for <title>`），`n` 或 `Esc` 什麼都不做。即使設定了 `confirm_removals = false` 也會詢問
- **日期**：這次更新讀取過的藝人，日期移到查詢曲目的那一天（`Added <N> tracks to <title>`，頁面關閉）。無法載入的藝人、沒有被選來更新的藝人，以及更新期間新加入的藝人保留原本的日期，所以下次更新會再讀取他們。你沒有挑選的曲目，在日期移動之後不會再次出現
- 離開頁面不會加入任何東西，也不會移動日期：下次更新會再次提供同樣的曲目

沒有新曲目時會顯示 `No new tracks for <title> since <date>`（或 `in all releases`），且不開啟頁面。無法載入的藝人會被點名（`Could not load <names>`），其餘藝人仍會提供。

<a id="adding-tracks"></a>
## 加入曲目

`o` 會在佇列頂端開啟輸入提示 `Add to queue: `；`O` 則開啟 `Play next: `。輸入或貼上（使用終端機的貼上功能，大多數終端機為 `Ctrl-Shift-v`）曲目 ID，或 Tidal 的曲目、專輯或播放清單連結，格式與[命令列](playback.md#items)相同，然後：

- `Enter` 將項目送給播放器，播放器會抓取曲目並加到佇列尾端（`o`）或緊接在正在播放的曲目之後（`O`）。若沒有在播放（佇列為空，或播放器已停止且沒有目前曲目），會開始播放第一首加入的曲目。播放器加入後，佇列就會顯示這些曲目
- `Backspace` 刪除最後一個字元；`Esc` 關閉輸入提示，不加入任何內容（其他情況下 `Esc` 沒有作用：`q` 才是離開）

輸入提示開啟期間，每個按鍵都會輸入到其中：`Space`、`q` 與其他按鍵不會傳到播放器。項目無效（`Not a Tidal track, album or playlist: …`）或抓取失敗（`Album 123 was not found`）時，會關閉輸入提示並在播放視窗中顯示訊息；佇列不變。

<a id="links-and-the-clipboard"></a>
## 連結與剪貼簿

*Copy link* 是曲目、專輯、藝人、播放清單或 mix 的[動作選單](#actions)的最後一項，會把它的 Tidal 連結放到剪貼簿（`https://tidal.com/browse/album/10`），並顯示 `Link copied: …`。在 `keymap.toml` 中它是 `CopyLink` 動作，預設沒有按鍵（見[動作](config.md#actions)）。

`g p`（`OpenSpotifyLinkFromClipboard`，spotify-player 的名稱）開啟剪貼簿中的 Tidal 連結，讀取方式與[輸入提示](#adding-tracks)讀連結相同，另外也接受藝人與 mix 連結：

- 專輯、播放清單、藝人或 mix 連結會開啟它的頁面；在曲目上按 `Enter` 之前不會播放任何東西
- 曲目連結或曲目 ID 會加到佇列尾端，和 `o` 一樣
- 其他任何內容會顯示 `Not a Tidal link: …`，剪貼簿是空的則顯示 `The clipboard is empty`

不論是否連上常駐程式，TUI 都使用它所執行的機器的剪貼簿：

| 工作階段 | 複製用 | 讀取用 |
|---|---|---|
| Wayland（設定了 `WAYLAND_DISPLAY`） | `wl-copy` | `wl-paste`（兩者都在 `wl-clipboard` 中） |
| X11（設定了 `DISPLAY`） | `xclip` 或 `xsel` | `xclip` 或 `xsel` |
| 兩者皆無（主控台、SSH） | OSC 52：終端機的剪貼簿跳脫序列，kitty、foot、WezTerm、iTerm2 與 xterm（開啟 `allowWindowOps`）支援；在 tmux 中需要 `set -g set-clipboard on` | 無：`g p` 會說明需要什麼 |

缺少的工具會在訊息列中指名（`Copying the link needs wl-copy: install wl-clipboard`）；超過 2 秒仍未完成的工具會被終止。

<a id="playback"></a>
## 播放

- **上一首**（`p`）：已播放超過 3 秒時回到曲目開頭，否則回到上一首（`TIDAL_PLAYER_PREVIOUS_RESTART`，0–60 秒；設為 `0` 時一律回到上一首）。在第一首曲目上則回到開頭
- **下一首**（`n`）：在佇列尾端（且重複播放與自動播放都關閉）時，會停在最後一首曲目的 0:00；之後按 `Space` 會再次播放它
- **跳轉**超過結尾會結束該曲目，接著就像自然播完一樣往下播；跳到 0:00 之前則停在 0:00。在曲目載入期間跳轉，會設定它開始播放的位置
- **載入期間暫停**：曲目會繼續載入，但要再按一次 `Space` 才會開始播放
- 格式相同的曲目之間會無縫播放（下一首曲目會在結束前 30 秒準備好）

<a id="shuffle-repeat-and-autoplay"></a>
### 隨機播放、重複播放與自動播放

- **隨機播放**（`Ctrl-s`）會將正在播放的曲目放到最前面，並打亂其餘曲目；佇列會顯示新的順序。關閉時會恢復原本的順序。不論開或關，正在播放的曲目都會繼續播放。隨機播放開啟期間加入的曲目會放在你指定的位置，不會被打亂
- **重複播放**（`Ctrl-r`）：`queue` 在最後一首之後從第一首重新開始；`track` 在曲目結束時再播一次同一首（`n` 仍會跳到下一首）
- **自動播放**（`A`，預設關閉；`TIDAL_PLAYER_AUTOPLAY=on` 會在啟動時開啟）讓佇列播完後音樂不中斷：在最後一首曲目快結束時，向 Tidal 取得相關曲目，加入佇列（位於 `Suggested` 之下，不含已在佇列中的曲目），並無縫接著播放。重複播放的 `queue` 或 `track` 優先。Tidal 沒有可建議的曲目時，佇列會在尾端停止，並顯示 `Autoplay: no suggestions (…)`

<a id="volume"></a>
### 音量

範圍為 0 到 100 %，**預設 100 %**，每次調整一個音量間隔。在 100 % 時不會更動取樣，因此位元完美的輸出會保持位元完美；低於 100 %（或靜音）時，第三列會顯示 `not bit-perfect: volume below 100%`（或 `muted`）。音量依符合人耳感知響度的曲線變化（50 % 約為 −18 dB）。靜音（`_`）會保留音量，因此取消靜音時會恢復原音量；調整音量會取消靜音。音量與靜音會連同佇列與各模式跨次執行記住（見[接續上次的工作階段](playback.md#resuming-the-last-session)）。

<a id="output-device"></a>
## 輸出裝置

在任何頁面按 `D` 會開啟 **Devices** 彈出視窗：列出播放器的輸出裝置，每次開啟時都從播放器所在的機器重新讀取（之後才插上的 DAC 也會出現），並以 `●` 標示播放器目前使用的裝置：

```
┌Devices─────────────────────────────────────────┐
│● default   shared, through the system mixer    │
│  hw:0,0    HDA Intel PCH: ALC892 Analog        │
│  hw:1,0    E30 II: USB Audio                   │
└────────────────────────────────────────────────┘
```

| 按鍵 | 作用 |
|---|---|
| `j`、`k`（以及方向鍵） | 移動游標（一開始位於使用中的裝置） |
| `Enter` | 切換到該裝置並關閉彈出視窗；在使用中的裝置上則只是關閉 |
| `r` | 重新讀取清單 |
| `esc`、`q` | 關閉而不做任何變更（在這裡 `q` 不會離開程式） |

- 清單送達前顯示 `Loading devices…`；無法讀取時顯示 `Cannot list devices: <reason>`。連上播放器的 TUI 斷線時，彈出視窗會說明原因，且 `D` 在[按鍵說明](#the-keys-help)中會變暗
- 使用中的裝置若不在清單中（`plughw:1,0`、自訂的 PCM、已拔除的 DAC），會列在最前面，標示 `●`，說明為 `not found`
- **播放中**時，曲目會在原位置移到新裝置，不會遺失也不會重複任何片段；新裝置一開啟，第三列就會顯示新的輸出（`hw:1,0 (exclusive) …, bit-perfect`）。**暫停中**時，新裝置會以暫停狀態開啟：按 `space` 之前不會播放。**已停止**、載入中或裝置已[釋放](daemon.md#releasing-the-device-while-paused)時，不會開啟任何裝置：下次播放時才開啟新裝置
- 若新裝置無法開啟（忙碌、不存在、被拒絕），播放器會回到原本使用的裝置並在那裡繼續播放，並顯示訊息 `Cannot switch to hw:1,0: Output hw:1,0 is busy (used by …): …; staying on default`。不會跳過任何曲目，佇列也不變
- 這個選擇屬於**播放器**，因此每個連上的 TUI 與 `tidal-player playback status` 都會顯示它；在 shell 中可用 `tidal-player playback device` 列出與切換（見[單次指令](daemon.md#one-shot-commands)）
- 只在這次執行期間有效：重新啟動的播放器會再次從設定的裝置開始（`app.toml` 中的 `output_device`、`--device` 或 `TIDAL_PLAYER_DEVICE`；見[設定](playback.md#settings)）。要保留某個裝置，請設定在那裡

<a id="themes"></a>
## 佈景主題

除非佈景主題另有指定，TUI 使用終端機本身的顏色。在任何頁面按 `T` 會開啟 **Themes** 彈出視窗：列出所有佈景主題，先是 `default`，接著是 `theme.toml` 中的（見[設定](config.md#themetoml)），並以 `●` 標示目前使用的佈景主題：

```
┌Themes──────────────────────────────────────────┐
│● default                                       │
│  dracula                                       │
│  gruvbox_dark                                  │
└────────────────────────────────────────────────┘
```

| 按鍵 | 作用 |
|---|---|
| `j`、`k`（以及方向鍵） | 移動游標（一開始位於使用中的佈景主題）；整個 TUI 會立刻以游標所在的佈景主題繪製 |
| `Enter` | 保留游標所在的佈景主題並關閉彈出視窗 |
| `esc`、`q` | 回到標有 `●` 的佈景主題並關閉彈出視窗（在這裡 `q` 不會離開程式） |

- 只在該 TUI 的這次執行期間有效：重新啟動的 TUI 會再次使用 `app.toml` 中的 `theme`（或 `TIDAL_PLAYER_THEME`、`-t`）。把佈景主題寫在那裡就能保留；不會寫入任何東西
- 佈景主題屬於 TUI 自己：連到同一個常駐程式的兩個 TUI 可以使用不同的佈景主題，常駐程式完全不知道
- 沒有 `theme.toml` 時，彈出視窗只列出 `default`，也就是沒有佈景主題時 TUI 的外觀
- 在文字輸入框中，`T` 就是輸入 `T`；已有其他彈出視窗開啟時，`T` 不會有任何作用

<a id="failures"></a>
## 失敗處理

訊息會顯示在播放視窗中、取代格式那一列，直到下一首曲目開始或被另一則訊息取代為止。

| 失敗的部分 | 例子 | 結果 |
|---|---|---|
| 僅該曲目 | 在你的國家無法使用、僅提供試聽、找不到、無法解碼 | 顯示訊息並播放下一首。連續 5 首（若佇列較短，則為整個佇列）都無法播放時停止播放：`Stopped: 5 tracks in a row could not be played` |
| 網路或 Tidal | 重試後連線仍中斷、`429`、`5xx` | 停在該曲目原本的位置。絕不略過。按 `Space` 再試一次 |
| 輸出 | `Output hw:1,0 is busy …`、`No such output device …`、`Output hw:1,0 was lost` | 停在該曲目；保留佇列。按 `Space` 在同一個裝置上再試一次 |
| 登入工作階段 | Tidal 不再接受目前的登入 | 停止；最後一列顯示登入已過期的狀態。在另一個終端機執行 `tidal-player login` 後，按 `Space` 繼續播放 |

這些訊息與 `play` 的相同：見[錯誤](playback.md#errors)。
