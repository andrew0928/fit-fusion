# FIT Fusion

FIT Fusion 用於查詢、檢查、合併與歸檔自行車騎乘記錄。檢查器用多個獨立解碼器盤點同一份 FIT。合併器把同趟多裝置記錄中的騎乘數據整合成一份 FIT，可按欄位覆寫心率、熱量等數據。[需求與里程碑](docs/CONTEXT.md)

| CLI | 交付範圍與進度 | 規格 | 驗收情境與案例 |
|---|---|---|---|
| 檢查器 | Python、C#、Rust 與 Node.js 可盤點、逐框檢查及往返匯出。Node.js 另列 Garmin 官方 SDK 的讀寫結果。 | [檢查器規格](docs/spec/inspector.md) | [盤點、逐框還原與跨 SDK 比對](docs/spec/testcases/inspector.md) |
| 合併器 | `fit-merge` 以主檔為基準，從另一份 FIT 整條覆寫指定的同名欄位，輸出可手動上傳的 FIT。 | [雙檔覆寫規格](docs/spec/m4-cli.md) | [合併與查詢驗收](docs/spec/testcases/m4-cli.md) |
| 歸檔器 | `fit-archive` 配對同趟活動，依經過的地點命名，保存原始檔、合併 FIT 與造訪次數。 | [歸檔規格](docs/spec/fit-archive.md) | [M6 驗收](docs/milestones/m6-ride-archive.md) |

## 安裝或升級 0.3.2（macOS Apple Silicon）

首次安裝執行：

```sh
brew install andrew0928/tools/fit-fusion
fit-archive --version
```

已有一般版時，執行 `brew update` 和 `brew upgrade andrew0928/tools/fit-fusion`。可用 `brew test andrew0928/tools/fit-fusion` 驗證安裝。0.3.2 包含 `fit-archive`、`fit-merge`、`fit-inspector` 及查詢本機 FIT、Apple Health、Garmin Connect 的三支 `fit-query-*`。執行 `fit-merge --skill index` 可查閱各工具用途。

也可從發佈頁下載 `fit-fusion-v0.3.2-macos-arm64.tar.gz` 與 `SHA256SUMS`，在下載目錄執行 `shasum -a 256 -c SHA256SUMS`，再解開壓縮檔。附件包含上述六支 CLI、多語言檢查器使用的 bridge、設定範本及授權聲明。[v0.3.2 發佈頁](https://github.com/andrew0928/fit-fusion/releases/tag/v0.3.2) · [Homebrew tap](https://github.com/andrew0928/homebrew-tools)

## 騎完後用 fit-archive 歸檔

**第一次設定。** 執行 `fit-query-files config init` 建立 `~/.fit-fusion/config.yaml`，並用 `mkdir -p ~/Documents/bike-records` 建立歸檔庫。下面的範例從已掛載的 Bryton 讀取主檔，按騎乘日期配對 Garmin 活動，採用 Garmin 的整趟總熱量與代謝熱量。心率、GPS 等逐點記錄保留 Bryton 的值。請依實際掛載位置調整 `dir`。

```yaml
version: 1
tools:
  fit-query-files:
    dir: /Volumes/BRYTON/Activities
  fit-query-garmin:
    env_file: .env
  fit-archive:
    root: ~/Documents/bike-records
    sources:
      - kind: garmin
        streams: [session.total_calories, session.metabolic_calories]
```

在 `~/.fit-fusion/.env` 寫入 `GARMIN_PERSONAL_ACCESS_TOKEN=<你的 Garmin Personal API Key>`，執行 `chmod 600 ~/.fit-fusion/.env`。YAML 中的相對路徑從 `~/.fit-fusion/` 解析，因此可從任何目錄執行。只歸檔 Bryton 時，可省略 Garmin 工具區段及 `sources`。

在歸檔庫建立 `~/Documents/bike-records/counters.yaml`。將常去的地點依命名優先順序排列，`radius_m` 為公尺，`count` 填**本次以前**的造訪次數。下面以冷水坑為例，從零開始計數。已有歸檔庫時請沿用原有的計數檔。

```yaml
places:
  - id: lengshuikeng
    name: 冷水坑
    latitude: 25.1655828
    longitude: 121.5640191
    radius_m: 100
    count: 0
```

**每次歸檔。** 接上車錶，等指定的附加來源同步完成後執行：

```sh
fit-archive plan --date 2026-12-05
fit-archive run --date 2026-12-05
```

`plan` 顯示配對活動、命中地點、下次編號與建議檔名。執行 `run` 後按 Enter 接受、輸入新檔名改名，或輸入 `/skip` 略過。當天騎完可直接用 `fit-archive run`。若原為 147 次，本次確認後會產生 `2026/2026-12-05-冷水坑-148/2026-12-05-冷水坑-148.fit`；同一目錄的 `sources/` 保存各設備原檔，`ride.json` 保存來源與本次編號。重跑同一筆 Bryton 原檔會回報既有路徑。

0.3.2 會在歸檔根目錄的 `place-visits.jsonl` 追加每個景點的實際到訪日期、編號與活動來源。同一天騎兩趟會留下兩筆，共用當天的編號；跨午夜按 GPS 取樣的日期分別登記。可在地點設定加入 `display_name: 冷水坑遊客中心`，把全名寫入 `place_name`。在歸檔根目錄可查閱該景點的全部活動。

```sh
jq -c 'select(.place_id == "lengshuikeng")' place-visits.jsonl
```

在 `tools.fit-archive.backup` 指定已存在的備份根目錄後，`run` 會逐筆備份並讀回核對 SHA-256。可用 `run --no-backup` 略過，或用 `fit-archive backup --id <Bryton SHA-256>` 補做一筆。若備份根目錄是 Synology Drive 本機同步資料夾，車錶原檔會保留。一般磁碟及已掛載的 SMB 共享通過驗證並取得刪除授權後，可清理車錶原檔。[目的地與授權方式](docs/decisions/2026-12-06-local-backup-cleanup.md)

Apple Watch 與離線快取的配置可用 `fit-archive --skill config` 查看。[歸檔使用規格](docs/spec/fit-archive.md) · [個人設定](docs/config/README.md)

## 專案目錄

| 位置 | 內容 |
|---|---|
| [docs/](docs/) | [處理規格](docs/specification.md)、[決策索引](docs/decisions/README.md)、[研究](docs/research/)與[實騎分析](docs/research/rides/)。 |
| [src/python/](src/python/) | Python FIT 檢查器、FIT Profile 對照表、依賴與測試。 |
| [src/csharp/](src/csharp/) | 獨立的 .NET FIT 檢查器。 |
| [src/node/inspector/](src/node/inspector/) | Node.js FIT 檢查器與 Garmin JavaScript SDK 驗證。 |
| [src/rust/inspector/](src/rust/inspector/) | Rust 檢查器與 RustyFIT 讀寫驗證。 |
| [src/rust/pair-merge/](src/rust/pair-merge/) | 獨立的雙檔串流覆寫 CLI。 |
| [src/rust/archive/](src/rust/archive/) | 個人騎乘歸檔主控 CLI。 |
| [src/rust/query-files/](src/rust/query-files/) | 獨立的本機 FIT 活動查詢與原檔匯出 CLI。 |
| [src/rust/query-apple/](src/rust/query-apple/) | 本機 Apple Health ZIP 查詢與轉製 FIT。 |
| [src/rust/query-garmin/](src/rust/query-garmin/) | Garmin Connect 查詢、原生 FIT 匯出與快取。 |
| [src/tools/](src/tools/) | 跨語言逐框比對與原檔雜湊驗證工具。 |
| `data/` | 本機唯讀輸入。原始 FIT、Apple 健康匯出與騎乘索引由 Git 忽略。 |
| `runtime/` | 本機產物。建置快取在 `build/`，驗證結果在 `reports/`，開發用 Python 虛擬環境可放在 `venv/`。 |

## fit-merge

從專案根目錄建置後，直接指定主檔、附檔、要整條覆寫的欄位與新輸出檔。[M4 覆寫規格](docs/spec/m4-cli.md) · [CLI 的 help 與 skill 契約](docs/spec/cli-common.md)

```sh
cargo build --locked --release --manifest-path src/rust/pair-merge/Cargo.toml
runtime/build/rust/release/fit-merge --help
runtime/build/rust/release/fit-merge --skill index
runtime/build/rust/release/fit-merge --primary src/tools/tests/fixtures/activities/rider.fit \
  --overlay src/tools/tests/fixtures/activities/cirqa.fit --stream record.heart_rate \
  --stream session.total_calories --out runtime/ride.fit
```

## fit-query-files

從專案根目錄建置後，可用隨 repo 提供的 Garmin SDK 樣本走完查詢和匯出。下例清單有三趟，設備篩選後會匯出兩份 Bryton FIT。再次執行最後一行，可在回傳的 `exports[].status` 看到 `reused`。[本機查詢規格與實騎範例](docs/spec/m4-cli.md#本機-fit-目錄)

```sh
cargo build --locked --release --manifest-path src/rust/query-files/Cargo.toml
cli=./runtime/build/rust/release/fit-query-files
rides=src/tools/tests/fixtures/activities
"$cli" --skill index
"$cli" --dir "$rides" list --date 2024-01-09 --json
id=$("$cli" --dir "$rides" list --device 267/2205 --json | jq -er '.activities[0].id')
"$cli" --dir "$rides" read --id "$id" --json
"$cli" --dir "$rides" export --date 2024-01-09 --device 267/2205 --out runtime/selected/bryton --json
```

0.2.1 可加 `--text` 顯示人讀版活動、設備、串流及匯出結果。預設維持縮排 JSON，`--json` 是單行 JSON。

## fit-query-garmin 0.2.1

從 repo 根目錄建置。現行本機流程以 `--env-file .env` 讀取 Garmin 個人 API 金鑰，預設讀取工作目錄的 .env。既有快取可離線按 Garmin 活動 ID 重用。[命令規格](docs/spec/m4-cli.md#garmin-connect-個人活動)

```sh
cargo build --release --locked --manifest-path src/rust/query-garmin/Cargo.toml
cli=./runtime/build/rust/release/fit-query-garmin
"$cli" --skill index
"$cli" --env-file .env list --date 2026-11-21 --text
"$cli" --env-file .env --cache-dir data/cache/garmin-query export --id 25149578721 --out runtime/selected/garmin --json
"$cli" --cache-dir data/cache/garmin-query read --id 25149578721 --offline --json
```

## Apple Health 查詢與取樣檢查（0.2.2）

```sh
cargo build --release --locked --manifest-path src/rust/query-apple/Cargo.toml
cargo build --release --locked --manifest-path src/rust/inspector/Cargo.toml
bin=runtime/build/rust/release
archive=data/sources/apple-health/apple-health-export.zip
"$bin/fit-query-apple" --archive "$archive" list --date 2026-11-21 --text
"$bin/fit-query-apple" --archive "$archive" export --date 2026-11-21 --source-name AndrewWatch --out data/exports/apple-watch --json
"$bin/fit-inspector" inspect src/tools/tests/fixtures/activities/rider.fit --stream record.heart_rate --stream record.power
```

## 從專案根目錄執行

Python 3.9 以上可用標準函式庫執行離線檢查。Python 和 Node.js 的入口會從 repo 的 release 建置目錄或 PATH 找到共用的 `fit-inspector-bridge`。macOS arm64 壓縮檔已附上這個執行檔。C# 檢查器使用 .NET 10 SDK，建置時會以 Cargo 編譯並複製 bridge。將下列 `path/to/ride.fit` 換成自己的檔案。

```sh
cargo build --release --locked --manifest-path src/rust/inspector/Cargo.toml
PYTHONPATH=src/python python3 -m fit_fusion inspect --decoder wire path/to/ride.fit
dotnet build src/csharp/FitFusion
dotnet run --no-build --project src/csharp/FitFusion -- inspect path/to/ride.fit
```

執行測試，或以同趟兩個原檔重跑獨立驗證：

```sh
PYTHONPATH=src/python python3 -m unittest discover -s src/python/tests -v
python3 src/tools/compare_inspectors.py path/to/bryton.fit path/to/garmin.fit
npm ci --prefix src/node/inspector
python3 src/tools/verify_roundtrip.py  # 四種語言各自重編碼合成樣本，印出報告位置
```

比對工具將結果寫入 `runtime/reports/milestone-1-1/`。舊版文件裡的 `reports/` 指當時執行環境的產物目錄。[檢查器安裝、原始資料與報告格式](docs/inspectors.md)

## 作者與聯絡方式

從 v0.2.6 起，在任一 CLI 執行 `--skill author`（例如 `fit-merge --skill author`），即可離線查看 Andrew Wu 的聯絡方式、專案 GitHub 網址與工具介紹文章的刊登狀態。[作者頁](src/python/fit_fusion/guides/author.md)

## 授權

FIT Fusion 的原創程式碼與隨附使用文件採用 MIT License。第三方 SDK、函式庫及其資料沿用各自的授權。[MIT 授權全文](LICENSE)
