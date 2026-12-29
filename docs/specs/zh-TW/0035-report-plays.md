[English](../0035-report-plays.md) | 正體中文

<a id="0035--reporting-plays-to-tidal"></a>
# 0035 — 回報播放紀錄給 Tidal

- **狀態**：implemented（2026-12-29；approved 2026-12-29；draft 2026-12-27）
- **負責人**：主要工作階段
- **Issue**：[#134](https://github.com/PEKKA1117/spotify-player-but-for-tidal/issues/134)
- **相依於**：0002（implemented：登入）、0003（implemented：播放引擎）、0004（implemented：佇列）、0008（implemented：`app.toml`）、0009（implemented：狀態目錄）、0025（implemented：runtime 怎麼知道曲目狀態）、0027（implemented：記錄檔）
- **使用者文件**：[`docs/playback.md`](../../zh-TW/playback.md)、[`docs/config.md`](../../zh-TW/config.md)、`examples/app.toml`、`README.md`，以及各自的 zh-TW 版本

<a id="context"></a>
## 背景

tidal-player 只跟 Tidal 要串流，不會說「這首聽過了」。所以用它聽的歌不會進「最近播放」，Tidal 的推薦也用不到。官方播放器會另外送 `playback_session` 事件。python-tidal 的 PR #415（還沒合併）照 Tidal 的開源 SDK 做了一版；本規格以它為參考，請求格式則以對正式服務實測過的為準。

<a id="behaviour"></a>
## 行為

`app.toml` 新增 `report_plays`（環境變數 `TIDAL_PLAYER_REPORT_PLAYS`，`on`／`off`），預設 `false`。

開啟後，實際在播放的行程（獨立模式的 TUI、常駐程式、`play`）會在一首曲目結束播放時記一筆：播完、跳過、停止、換掉佇列或關閉播放器。實際聽滿 30 秒才算；比 30 秒短的曲目是長度減 1 秒。暫停和緩衝的時間不算。

一筆紀錄包含：曲目、開始和結束的時間與位置、中途的暫停和 seek、Tidal 實際給的音質。來源一律是曲目所屬的專輯，不管從哪裡播的。只有沒有專輯的曲目才以自己為來源。

送出在背景進行：不影響播放，失敗也不在畫面上顯示，只在記錄檔寫一行。沒送成功的存在狀態目錄，下次記下一筆播放或下次啟動播放器時再送。

<a id="acceptance-criteria"></a>
## 驗收條件

- **AC1**（開工門檻，2026-12-29 通過）：用 tidal-player 自己的登入送一筆真的聽過的紀錄，來源填專輯，會出現在官方 app 的「最近播放」
- **AC2**：`report_plays` 預設關。關著時不送任何請求、不建檔。值寫錯照 0008 的方式在啟動時報錯
- **AC3**：聽不滿門檻不記；暫停、緩衝的時間不算
- **AC4**：暫停、繼續、seek 都記成動作；seek 是舊位置停一筆、新位置開始一筆
- **AC5**：每次播放最多一筆；重複播放單曲每輪各一筆；無縫換曲時上一筆結束
- **AC6**：請求是 form 格式的批次（`SendMessageBatch`），最多 10 筆名為 `playback_session` 的事件，欄位照「請求格式」。來源填專輯，沒有專輯才填曲目。使用者欄位取自 access token；client 欄位如實寫 tidal-player 和作業系統，不冒充官方 app
- **AC7**：回應列為收下的移除；標成送方錯誤（`SenderFault`）的丟掉並在記錄檔寫一行；其他情況（沒列到、不是預期格式、網路錯誤、`5xx`）都保留
- **AC8**：未送出的在 `plays.json`，先寫暫存檔再改名。超過 14 天或 500 筆時丟最舊的。讀不懂的檔改名為 `plays.json.bad`，播放器照常啟動
- **AC9**：送出不擋播放和按鍵；記錄檔裡不出現權杖和請求內容
- **AC10**：關閉時先存下目前這筆；下次啟動再送
- **AC11**：`tidal-player logout` 刪掉 `plays.json`
- **AC12**：連上的 TUI 不回報：一次播放不會因為開了幾個客戶端而重複
- **AC13**：使用者文件寫清楚：預設關、開了會把聽歌紀錄和作業系統資訊送給 Tidal、這不是官方 client

<a id="request-format"></a>
## 請求格式

2026-12-29 正式服務收下的格式。`POST https://ec.tidal.com/api/event-batch`，帶 `Authorization: Bearer <access token>`，內文是 `application/x-www-form-urlencoded`。第 N 筆（從 1 起算）的欄位都以 `SendMessageBatchRequestEntry.N.` 開頭：

| 欄位 | 值 |
|---|---|
| `Id` | 這筆事件的 UUID |
| `MessageBody` | 事件的 JSON（見下） |
| `MessageAttribute.1.Name` | `Name` |
| `MessageAttribute.1.Value.StringValue` | `playback_session` |
| `MessageAttribute.1.Value.DataType` | `String` |
| `MessageAttribute.2.Name` | `Headers` |
| `MessageAttribute.2.Value.StringValue` | headers 的 JSON（見下） |
| `MessageAttribute.2.Value.DataType` | `String` |

`MessageBody`（`<…>` 是值的說明；時間和位置是 JSON 數字）：

```json
{
  "group": "play_log",
  "name": "playback_session",
  "version": 2,
  "ts": "<同 endTimestamp>",
  "uuid": "<同 Id>",
  "user": {
    "id": "<token 的 uid，原樣>",
    "clientId": "<token 的 cid，原樣>",
    "sessionId": "<token 的 sid，原樣>"
  },
  "client": {
    "token": "<token 的 cid，轉成字串>",
    "deviceType": "desktop",
    "version": "<tidal-player 版本>",
    "platform": "<作業系統，小寫：linux>"
  },
  "payload": {
    "playbackSessionId": "<每次播放一個 UUID>",
    "startTimestamp": "<Unix 毫秒>",
    "startAssetPosition": 0.0,
    "isPostPaywall": true,
    "productType": "TRACK",
    "requestedProductId": "<曲目 ID，字串>",
    "actualProductId": "<曲目 ID，字串>",
    "actualAssetPresentation": "FULL",
    "actualAudioMode": "STEREO",
    "actualQuality": "<實際拿到的音質：LOSSLESS>",
    "sourceType": "ALBUM",
    "sourceId": "<Track.album.id，字串>",
    "actions": [
      {
        "timestamp": "<Unix 毫秒>",
        "assetPosition": 12.672,
        "actionType": "PLAYBACK_STOP"
      }
    ],
    "endTimestamp": "<Unix 毫秒>",
    "endAssetPosition": "<秒>"
  }
}
```

`actionType` 是 `PLAYBACK_STOP` 或 `PLAYBACK_START`。沒有專輯時，`sourceType` 是 `ITEM`，`sourceId` 是曲目 ID。播放器只播立體聲串流（0003），所以 `actualAudioMode` 一律是 `STEREO`。

headers，全部是字串：

```json
{
  "app-name": "tidal-player",
  "app-version": "<tidal-player 版本>",
  "os-name": "<作業系統：Linux>",
  "os-version": "<作業系統版本；Linux 是 kernel release>",
  "consent-category": "NECESSARY",
  "requested-sent-timestamp": "<Unix 毫秒>",
  "authorization": "<access token，不加 Bearer>",
  "client-id": "<更新這個權杖所用的 client；實測是 PKCE client>"
}
```

回應是 XML：`200`，每筆收下的事件有一個 `SendMessageBatchResultEntry`（內有 `Id`），每筆拒收的有一個 `BatchResultErrorEntry`（`Id`、`SenderFault`）。

<a id="edge-cases--errors"></a>
## 邊界情況與錯誤

- 工作階段過期：保留，重新登入後再送
- access token 缺需要的欄位：不送，記錄檔寫一行
- 系統時間被調整：聽了多久用單調時鐘算
- 程式當掉：正在播的那一筆會掉，已存的不受影響
- 曲目沒有長度資訊：門檻是 30 秒
- `report_plays` 開著時，`play` 單一曲目 ID 會去要該曲目的中繼資料，否則不知道專輯；要不到時照原本的方式播，來源填曲目自己

<a id="test-plan"></a>
## 測試計畫

| AC | 測試 | 驗證內容 | 紅燈時的失敗 |
|---|---|---|---|
| AC1 | 手動 | 官方 app 的「最近播放」看得到。需要真的帳號，沒有自動測試。2026-12-29 通過 | — |
| AC2 | `crates/app/src/config/tests.rs` :: `ac2_report_plays_defaults_off`；`crates/app/tests/daemon.rs` :: `ac2_off_sends_and_writes_nothing` | 預設值、設定檔、環境變數、錯誤值；關著的常駐程式不送、不建檔 | 設定沒有作用 |
| AC3 | `crates/core/src/playlog/tests.rs` :: `ac3_counts_only_listened_time` | 門檻、暫停、緩衝 | 沒有紀錄 |
| AC4 | `crates/core/src/playlog/tests.rs` :: `ac4_records_pause_and_seek` | 動作的順序、時間和位置 | 沒有紀錄 |
| AC5 | `crates/core/src/playlog/tests.rs` :: `ac5_one_play_per_playthrough` | 重複、無縫、跳過、停止、換佇列 | 沒有紀錄 |
| AC6 | `crates/api/tests/playlog.rs` :: `ac6_batch_request_shape` | 在模擬伺服器比對請求，含有專輯和沒有專輯 | 沒有請求 |
| AC7 | `crates/api/tests/playlog.rs` :: `ac7_keeps_what_was_not_confirmed` | 各種回應 | 沒有確認任何一筆 |
| AC8 | `crates/app/src/player/report/tests.rs` :: `ac8_persists_unsent` | 檔案、上限、壞檔 | 沒有檔案 |
| AC9 | `crates/app/src/player/report/tests.rs` :: `ac9_sending_never_blocks_or_leaks` | 永遠不回應的伺服器；記錄檔內容 | 沒有送出 |
| AC10 | `crates/app/src/player/report/tests.rs` :: `ac10_saves_on_shutdown` | 請求卡住時關閉，再下次啟動 | 沒有檔案 |
| AC11 | `crates/app/tests/daemon.rs` :: `ac11_logout_removes_plays` | 檔案被刪 | 檔案還在 |
| AC12 | `crates/app/tests/daemon.rs` :: `ac12_attached_tui_does_not_report` | 常駐程式加兩個客戶端、全部開啟，只有一筆事件 | 沒有事件 |
| AC13 | `crates/app/tests/docs.rs` :: `ac13_report_plays_documented` | 中英文件都有設定和三項說明 | 沒有表格列 |

<a id="crate-placement"></a>
## Crate 配置

- `tidal-player-core`：`playlog`，純邏輯。吃跟 0025 hook 一樣的狀態變化（`Transition`）和時間，產出結束的播放紀錄
- `tidal-player-api`：`playlog`，組請求、讀回應；`Authenticator` 新增「內文含權杖」的請求
- binary：`player/report.rs` 在背景保存、存檔和送出，由 `player/runtime.rs` 呼叫；設定在 `config` 和 `settings`

<a id="facts-vs-assumptions"></a>
## 事實與假設

**看程式確認的**（2026-12-27，master `87c3842`）

- 程式連的是 Tidal 的登入、API 和圖片主機，寫入類的請求只有登入、收藏和播放清單。沒有任何回報播放的請求

**對正式服務實測的**（2026-12-29，PKCE client）

- 曲目 348841508，來源填 `ITEM`：`200`，但維護者在官方 app 的「最近播放」沒看到。填 `ALBUM`：有出現。各一次
- 所以 `200` 不代表有算，「最近播放」看得到才算
- 用 tidal-player 播、不回報，曲目不會進「最近播放」：兩次送出前都看過
- 曲目 317201496，即時播放，中途暫停和 seek 各一次（四個動作），由 Rust 送出、來源填 `ALBUM`：`200`，10 秒後專輯就排在 Tidal 首頁 feed 的「最近播放」第一個。這個 feed 就是 0024 的 *Home* 讀的
- 完成後的功能：開著 `report_plays = true` 的常駐程式以真實時間播了曲目 348841508 共 35 秒，中途暫停一次，並在播放中停止。`plays.json` 裡有這筆；下次啟動時送出並刪掉檔案，專輯排到同一份首頁資料的第一個
- 同一個 feed 裡也有 `TRACK` 348841508。可能是先前那筆 `ITEM`，feed 有而 app 沒顯示；沒有人確認過。決策不受它影響
- access token 有 `uid`、`cid`（數字）和 `sid`（字串）
- ALSA 的 `null` 裝置不是即時的（13 秒播掉 39 秒），在它上面播不算聽過，不能送給 Tidal

**還是假設的**

- 30 秒門檻、14 天、每批 10 筆、拒收事件的回應：照 python-tidal 對官方 SDK 的解讀
- 沒有實測：一批多筆、開始位置不是 0、device flow client 的權杖、從播放清單播而回報為專輯
- 同一個事件 UUID，Tidal 只算一次，所以回應遺失後重送不會重複計算
- 對推薦和藝人分潤有沒有影響：未知

「請求格式」沒寫到的部分取自 python-tidal PR #415 的 `tidalapi/playlog.py`。

<a id="decisions"></a>
## 決策

1. **預設開或關**：關（2026-12-29）。這會把聽歌紀錄送出去，而且不是官方 client。沒採用：開
2. **播放來源**：曲目所屬的專輯，沒有才填曲目（2026-12-29）。以曲目自己為來源時在「最近播放」沒看到；專輯 ID 在曲目的中繼資料裡就有，不用等 #53。代價：從播放清單聽的也會算成專輯。沒採用：一律填曲目；等佇列知道自己的來源
3. **沒送出去的紀錄**：存檔，之後再送（2026-12-29），代價是多一個檔案和重試。沒採用：丟掉

<a id="out-of-scope"></a>
## 不在範圍內

- 開啟設定之前的播放
- 影片
- Last.fm 等其他 scrobbling（0025 的 hook 已經能做）
- 在播放器裡顯示「最近播放」（#68，不打算做）

<a id="implementation-notes"></a>
## 實作備註

- 緩衝和暫停的記法相同：在同一個位置停一筆、開始一筆。兩者都是沒有聲音，格式裡也沒有別的說法
- 一筆播放從第一次聽到聲音算起，不是從載入算起。時間是那一刻的系統時間加上單調時鐘經過的時間，所以中途改系統時間不會影響。電腦休眠時單調時鐘會停住：跨越休眠的播放，回報給 Tidal 的結束時間會比實際早
- 自然播完的，結束位置是曲目長度；被停止的，是停止前最後知道的位置
- 每一輪把留著的紀錄以 10 筆一批送出，遇到第一批失敗就停。啟動播放器時和每記下一筆播放時各跑一輪；沒有計時器
- `plays.json` 沒有內容時就刪除。每筆播放的事件 ID 和工作階段 ID 都存在裡面，所以重送時是同一個事件
- 關閉時最多等 2 秒讓最後一次存檔完成，不等送出。`play` 播完佇列時也一樣，所以只播一首時，那筆通常要等下次啟動開著 `report_plays` 的播放器才送出
- `Authenticator::post_event` 遇到 `401` 會重新產生表單，因為權杖就在表單裡
- `logout` 管不到執行中的播放器：它下次有變動時會重新寫入 `plays.json`，和 `playback.json`（0009）一樣。沒有先 `logout` 就登入另一個帳號，會把前一個帳號的紀錄當成新帳號的送出：檔案裡沒有記是誰的
- debug 版的 `TIDAL_PLAYER_API_BASE` 也會改變收集器的位址（`<base>/event-batch`），所以測試不會送到 Tidal
