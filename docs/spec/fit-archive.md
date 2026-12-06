# fit-archive 騎乘歸檔規格

2026-12-06 使用者確認介面並授權開發，以[獨立里程碑 M6](../milestones/m6-ride-archive.md) 追蹤。每筆 Bryton 原始 FIT 代表一趟待處理的騎乘。`fit-archive` 透過本機 `fit-*` 執行檔編排騎乘歸檔，使用者可從終端獨立操作。已確認事項見[地點計數與命名決策](../decisions/2026-12-06-ride-archive-workflow.md)及[主控 CLI 分工決策](../decisions/2026-12-06-archive-cli-boundary.md)。

## 使用者命令

日常使用 `plan` 與 `run`。兩者預設處理個人時區的今天。可用 `--date YYYY-MM-DD` 選出發日，或用 `--id ID` 指定一趟 Bryton 活動。未輸入子命令時顯示 help。

```sh
fit-archive plan --date 2026-12-05
fit-archive run --date 2026-12-05
fit-archive run --date 2026-12-05 --offline
fit-archive plan --date 2026-12-05 --offline --json
fit-archive --skill index
```

| 入口 | 使用者能看到或執行的操作 |
|---|---|
| `plan` | 列出每趟的 Bryton ID、配對候選與缺件、命中地點、預計編號與建議檔名。可預覽多趟，按出發時間試算。歸檔目錄及計數維持原狀。若設定選用線上來源，查詢工具可使用自己的快取。 |
| `run` | 重新核對輸入與目前計數，逐趟顯示候選及名稱。使用者可按 Enter 接受、改名或略過。成功時列出最終檔案路徑與已登記的地點次數。先前略過的活動不占用編號。 |
| `run --confirm PROPOSAL [--name FILENAME]` | 腳本或 agent 可交回使用者確認過的單筆預覽，接受建議檔名或指定新名稱。預覽識別值涵蓋 Bryton ID、配對來源的活動 ID 與 FIT 內容雜湊、命中地點、預計編號及建議檔名。正式寫入前重新核對，若與預覽不同則請使用者重新確認。此入口一次處理一筆，與 `--date`、`--id` 互斥。 |
| `--offline` | `plan` 與 `run` 都只使用本機來源。Garmin 已匯出的 FIT 可由 `fit-query-files` 配對。已知 Garmin 活動 ID 時也可委派離線快取讀取。缺指定資料時列出缺項，不嘗試連線。目前 Garmin 的按日期 `list` 需要網路。 |
| `--json` | 將結果寫到 stdout。`plan --json` 在來源唯一且齊備的每筆活動附上 `proposal`。正式歸檔可用 `run --confirm PROPOSAL --json`。整批 `run` 需要終端逐筆確認。 |
| `--help`、`--version`、`--skill [TOPIC]` | 在沒有設定、來源、憑證或網路時也能使用。`--skill` 與 `--skill index` 等價。包含 `workflow`、`config`、`recovery`、`author`。工作流程主題示範從 JSON 預覽到由使用者逐筆確認，並列出輸入、產物、副作用、結束碼及故障處理。 |

腳本或 agent 先將 `plan --json` 的地點、編號與檔名交給使用者確認，再用該筆的 `proposal` 執行。例如 `fit-archive run --confirm "$proposal" --offline --json`。如要自訂名稱，可加上 `--name '2026-12-05-陽明山縱走.fit'`。

## 主控與子工具的介面

| 工具 | 子工具承擔的工作 | 主控取得的結果 |
|---|---|---|
| `fit-query-files` | 從 Bryton 掛載目錄或本機 FIT 目錄執行 `list/read/export`。 | 活動 ID（原始內容 SHA-256）、UTC 起訖、設備與原始檔路徑。用 ID 做去重。 |
| `fit-query-garmin` | 查詢 Garmin Connect、處理授權、驗證快取及匯出原始 FIT。 | 活動 ID、UTC 起訖與匯出檔位置。主控只處理標準查詢結果及錯誤。 |
| `fit-query-apple` | 讀取本機健康匯出 ZIP、依指定 Watch 寫入來源篩選 Workout、轉製 FIT。 | Workout ID、UTC 起訖、寫入來源與轉製檔位置。 |
| `fit-inspector` | 既有 `inspect` 可盤點串流及讀回輸出。`places` 負責從 Bryton GPS 取樣判定地點。 | 檢查報告，以及命中的地點 ID。主控依 `counters.yaml` 的順序選主地點。 |
| `fit-merge` | 以 `--primary`、`--overlay`、`--stream` 及 `--out` 執行雙檔合併。 | 新 FIT 的路徑與結果。多來源時由主控串接前次輸出。 |

子程序以結束碼回報成敗。主控只解析各命令公開的 stdout JSON；stderr 留給診斷。批次查詢部分失敗時須讀取各項狀態，該趟仍缺資料就不提交。主控可搬存整份檔案及寫入 YAML、JSON。FIT 解碼、GPS 距離運算、Health XML／GPX 解析、Connect 驗證與 FIT 編碼均由表中的專責工具執行。[既有 CLI 契約](m4-cli.md)

### 景點查詢

`fit-inspector places bryton.fit --definitions -` 是景點查詢入口。主控從 YAML 取出幾何定義，透過 stdin 傳送精簡的 JSON；也可用 `--definitions FILE.json` 單獨操作。Inspector 不需要知道使用者的歸檔根目錄、命名順位或目前計數。

```json
{"places":[{"id":"lengshuikeng","latitude":24.0,"longitude":121.0,"radius_m":100}]}
```

成功時的 stdout 如下，座標與結果僅供示範。

```json
{"status":"ok","valid_gps_points":3721,"matched_ids":["lengshuikeng"]}
```

自 0.3.2 起，歸檔器另在 definitions 傳入 IANA 時區 `timezone`，Inspector 會回傳 `visit_dates`，形如 `{"lengshuikeng":["2026-12-05"]}`。命中點缺少可解讀的時間時，按日查詢會提示錯誤。

`matched_ids` 的每個 ID 只出現一次，順序不具優先語意。有效 GPS 點大於零且清單為空代表沿途均未命中。零個有效點代表無法判斷，主控須在逐筆確認時明示原因，由使用者選擇手動命名歸檔或略過。兩種情境均不增加地點次數。FIT 損壞或地點定義無效則以錯誤結束。

## 地點順序、計數與命名（已確認）

1. 由使用者在本機 YAML 的 `places` 清單排列地點。依 Bryton 軌跡找出本趟到過的地點，再從清單頂端往下，取第一個命中的地點作為主地點。
2. 自 0.3.2 起，地點依實際命中取樣的當地日期計數。同地同日共用編號，新日期取累計與既有明細最高值加一。第一版檔名用主地點，其他命中地點一樣登記。
3. 每趟顯示全部命中地點、本次編號及建議檔名，由使用者接受或改名。改名只改歸檔名稱。歸檔成功才寫回各地點的累計值。
4. 首次啟用時，以使用者一次性匯出的 Strava 歷史活動盤點各地點，由使用者手動校正、確認起始值。日常使用時，只處理尚未計入的騎乘。日後追加資料由使用者手動執行 `fit-merge`，沿用原先登記的次數。

延用使用者的例子，若清單先列冷水坑（147 次）、再列擎天崗（49 次），騎乘順序即使是擎天崗 → 冷水坑 → 擎天崗，仍建議 **`2026-12-05-冷水坑-148.fit`**。本趟登記冷水坑第 148 次、擎天崗第 50 次。未來可選的多地點檔名為 `2026-12-05-冷水坑-148_擎天崗-50.fit`，對應的 Strava 標題為 `2026-12-05-冷水坑#148, 擎天崗#50`。

## 本機檔案設計

已確認地點清單存為 `<歸檔根目錄>/counters.yaml`，備份歸檔時一起保存。既有的 `~/.fit-fusion/config.yaml` 沿用 `common.timezone` 及各查詢工具的來源設定，由 `tools.fit-archive` 指定歸檔根目錄、這趟需要的來源及各自提供的串流。[共用 CLI 設定規格](cli-common.md)

第一版由使用者先挑選景點並排序，建檔時依指定的 Google Maps 地點圖釘取得中心座標，保留圖釘連結供日後核對。半徑由騎乘到訪範圍決定，歷史次數由使用者校正。日常歸檔直接使用本機值。以下座標、半徑與次數僅示範格式。

```yaml
places:
  - id: lengshuikeng
    name: 冷水坑
    latitude: 24.0000
    longitude: 121.0000
    radius_m: 100
    count: 147
  - id: qingtiangang
    name: 擎天崗
    latitude: 24.0100
    longitude: 121.0100
    radius_m: 100
    count: 49
```

- `id` 是地點的固定識別值，須唯一。`name` 用於顯示和命名。使用者可直接移動整個清單項目調整順序。CLI 寫回 `count` 時保留此順序及地點定義。
- `display_name` 可選填，用於明細列的 `place_name`，省略時取 `name`。各列保留寫入時的名稱。[JSONL 欄位與每日計數](../decisions/2026-12-06-daily-place-visit-log.md)
- `maps_name` 與 `maps_url` 可選填，供人工核對地點。命中判定只使用本機座標與半徑。
- `count` 是已確認的累計值，初訪前填 `0`。建立地點清單時可填 `null` 表示歷史次數待校正。遇到本趟命中的待校正地點時，預覽列出缺項，待填妥再歸檔。每趟另存當時依序命中的地點、名稱與編號，日後重新排序或手動校正基準，舊檔名及紀錄維持當時的值。
- 以公尺為單位設定每個地點的半徑。只要一個有效 Bryton GPS 點到中心的距離小於或等於該半徑，即算命中。若兩個範圍重疊，可以同時命中。無命中時逐筆請使用者命名，該趟可歸檔，地點計數均維持原值。

## 每趟如何配對、合併與歸檔

| 步驟 | 主控 CLI 的行為 |
|---|---|
| 1. 選取主檔 | 委派 `fit-query-files` 選出 Bryton 騎乘，以其回報的活動 ID 辨識已歸檔的騎乘，即使換了檔名也能找到上次的結果。 |
| 2. 找齊來源 | 依個人設定用 `fit-query-garmin` 取得 Garmin Connect 活動，或用 `fit-query-apple` 從健康匯出 ZIP 選取 Apple Watch 的 Workout，排除 Connect 寫入健康的副本。比對運動類型與 UTC 起訖的重疊，含跨午夜活動。須能唯一對應每個指定來源，有歧義時列出候選供選擇，缺件時回報該趟並保留原計數。 |
| 3. 確認名稱 | 以 Bryton 出發時間及個人時區決定檔名日期。委派 inspector 回報命中地點，由主控排序、試算次數並逐趟顯示配對來源與完整建議檔名。按 Enter 接受，也可輸入自訂檔名或取消。 |
| 4. 合併及驗證 | 用 `fit-inspector` 核對輸入串流，再以 Bryton 為主檔呼叫 `fit-merge`。每次傳入一份附加 FIT 及設定明列的覆寫串流。若有兩份附加 FIT，以上一輪輸出作為下一輪的主檔。沿用既有覆寫與缺樣規則，最終 FIT 須能由 `fit-inspector` 讀回。[雙檔覆寫決策](../decisions/2026-11-25-independent-pair-merge.md) |
| 5. 完成歸檔 | 保存原始來源、需要的中間檔、最終 FIT 及本趟紀錄後，登記本次計數。同一批的下一趟使用更新後的值。重跑已完成的活動回報原歸檔路徑。若途中中斷，重試須使該趟只有一份完成紀錄，每個命中地點各計一次。 |

### 歸檔範例

以下示範同時採用 Garmin 與 Apple 的一趟。資料夾與最終 FIT 共用逐筆確認的名稱。

```text
<歸檔根目錄>/
  counters.yaml
  place-visits.jsonl
  sources/apple/<匯出檔雜湊>.zip
  2026/2026-12-05-冷水坑-148/
    sources/bryton/<原檔名>.fit
    sources/garmin/<活動識別值>.fit
    derived/apple-watch.fit
    derived/01-bryton-garmin.fit
    2026-12-05-冷水坑-148.fit
    ride.json
```

Apple 原始 ZIP 涵蓋多趟活動，建議每份匯出只保存一次。逐趟轉製的 Watch FIT 放在該趟的 `derived/`。建議 `ride.json` 記下 Bryton 原檔雜湊、各來源檔位置與活動識別值、Apple 匯出檔雜湊、實際覆寫的串流、確認檔名，以及本趟依序命中的地點與編號。建議名稱遇到同名歸檔會依序加上 `-2`、`-3`，也可手動指定檔名。

## 審閱與驗收情境

| 情境 | 預期結果 |
|---|---|
| 設定先冷水坑，實際先到擎天崗且折返 | 建議冷水坑 148 的檔名，冷水坑與擎天崗分別登記為 148、50。 |
| 完成上一趟後，將擎天崗移到清單最上方，再騎一趟同樣路線 | 新一趟建議以擎天崗 51 命名，冷水坑累計 149。上一趟仍保留冷水坑 148 的檔名。 |
| 使用者把第一個範例的建議名稱改成「陽明山縱走」 | 最終檔採使用者確認的名稱。該趟仍登記冷水坑 148、擎天崗 50。 |
| 缺少指定來源、使用者取消或最終檔驗證失敗 | 本趟維持待處理，兩個地點的計數維持原值。 |
| 原始 Bryton FIT 改名後再次執行，或使用者手動補跑合併 | 同一份原始 FIT 可找到既有歸檔。兩種操作都保留原先的地點次數。 |
| 斷網，Bryton 與 Garmin 原檔已在本機，所需 Apple 匯出 ZIP 也已備妥 | 終端執行 `run --offline` 可從配對到歸檔走完全程。未啟動 agent 或登入來源服務也能完成。 |
| 沒有設定、沒有活動檔，讀取 `--skill` | 能離線取得與 `--skill index` 相同的索引，各主題提供足以從終端執行的範例。 |

目前 `min_overlap` 預設 0.90，交集時長必須同時達到兩份紀錄各自時長的這個比例；可在個人設定調整。個人地點的半徑及 Strava 歷史盤點截止範圍仍待騎士核定。設定例見[離線設定指引](../../src/rust/archive/guides/config.md)。

## 0.3.1 原檔備份與車錶清理

每筆成功歸檔後依 `tools.fit-archive.backup` 備份。
`run --no-backup` 可略過，`backup --id <SHA-256>` 可單筆補做。介面、安全條件與驗收情境見 [B-001 決策](../decisions/2026-12-06-device-backup-and-cleanup.md)。

一般磁碟亦可完成備份後清理；CloudStorage 為獨立相容性情境。[目的地與授權修訂](../decisions/2026-12-06-local-backup-cleanup.md)
