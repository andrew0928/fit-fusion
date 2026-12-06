# M6 個人騎乘歸檔 CLI

完成後，騎士可預覽當天的 Bryton 騎乘，核對來源、地點及檔名，再將所選活動與各地點本次編號一併歸檔。2026-12-06 使用者同意開發，並指定獨立里程碑追蹤。[功能規格](../spec/fit-archive.md) · [分工決策](../decisions/2026-12-06-archive-cli-boundary.md)

| 任務 | 完成條件 | 狀態 |
|---|---|---|
| M6-1 景點查詢 | Inspector 接受檔案或 stdin 的地點定義，正確處理多地點、無 GPS、無命中及損壞輸入。 | 本機驗收通過 |
| M6-2 配對與預覽 | 主控以公開 CLI 配對來源，依序預估編號，缺件、歧義與待校正次數均可辨識。 | 本機驗收通過 |
| M6-3 歸檔與計數 | 互動或單筆確認後保存原始、中間及最終檔。取消、失敗、中斷及重跑均不重複計數。 | 本機驗收通過 |
| M6-4 離線驗收 | 以本機資料完成整趟歸檔，檢查主控依賴、獨立執行檔與離線 skill。 | 本機驗收通過 |
| M6-5 車錶備份與清理（0.3.1） | 每筆提交後備份至獨立路徑，讀回 SHA-256，僅在一般磁碟或 SMB 的備份與車錶原檔均通過驗證且取得授權後刪除。失敗保留原檔，可手動補做。 | 本機預覽驗收通過。[FAT32 驗收紀錄](../decisions/2026-12-06-fat32-cleanup.md)。[B-001 驗收條件](../decisions/2026-12-06-device-backup-and-cleanup.md) |
| M6-6 每日景點紀錄（0.3.2） | 依 GPS 實際當地日期去重。每行保留景點名稱、編號與來源，重跑能恢復未完成的追加。 | 已以同日多趟、跨午夜、舊收據、同時確認及中斷後恢復驗收。[B-002](../backlog.md) |

## 2026-12-06 驗收紀錄

- Rust 1.93.1 在 Apple Silicon macOS 完成鎖版離線建置。主控的 Cargo 依賴樹已檢查，FIT、Apple Health 及 Garmin Connect 的讀寫工作都經由子工具完成。
- 七個[CLI 驗收案例](../../src/tools/tests/test_archive.py)通過，涵蓋地點清單檔與 stdin、有效座標與缺值、缺件或多候選、同時確認、取消與改名、過期預覽、失敗合併及中斷恢復。
- 以三台設備的 2026-11-01 記錄實跑離線預覽與單筆確認。Bryton 有 17,871 個有效 GPS 點，命中冷水坑。測試使用獨立目錄、起始次數 0，以 Garmin 的 `record.heart_rate` 與 Watch 的 `session.total_calories` 驗證兩次合併。最終 FIT 由 inspector 讀回，重跑回報既有路徑，計數仍為 1。此選源與次數僅用於驗收。
- 合併與本機查詢另跑既有回歸測試，9 個通過，2 個因這台機器缺少舊測試指定的私有資料索引而略過。Inspector 的 Rust 單元測試通過。
- 本機 Homebrew 預覽套件搭配公開版 0.2.6 驗證。從專案外讀取家目錄的 YAML 與 Garmin 金鑰，按日期線上配對 12 月 5 日騎乘，預覽成功。在獨立歸檔庫以快取重跑互動流程，按 Enter 後保存兩份原檔、合併 FIT 和本次編號。補上透過符號連結啟動時優先找到套件內 inspector 的回歸測試，八個 CLI 案例通過。
- 使用者於 2026-12-06 確認實機測試通過，指定歸檔工具隨 0.3.0 六支 CLI 正式發佈。個人地點半徑與 Strava 歷史基準仍由騎士校正。

由 repo 根目錄執行以下命令可重跑 M6 的固定資料驗收。

```sh
python3 -m unittest discover -s src/tools/tests -p test_archive.py -v
cargo tree --locked --manifest-path src/rust/archive/Cargo.toml
```

## 0.3.2 發佈驗收

macOS arm64 發佈附件解壓後，以套件內執行檔完成 16 個歸檔案例，包括 FAT32 合成裝置、同日多趟、跨午夜、舊收據、保留手動修訂與中斷後補寫 JSONL。六個 Rust crate 的單元測試通過。其他查詢、合併與 Homebrew 配方測試中，兩個需另外提供私人騎乘檔的案例略過。

附件 `fit-fusion-v0.3.2-macos-arm64.tar.gz` 的 SHA-256 為 `12a92fd403327ca34279f4c8a4fe5587037141ab96399efee737edb39c18088a`。[0.3.2 發佈頁](https://github.com/andrew0928/fit-fusion/releases/tag/v0.3.2)
