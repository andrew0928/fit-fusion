# fit-archive 透過本機 CLI 編排歸檔流程

## 狀態

`accepted`。2026-12-06 使用者指定主控 CLI 只負責工作流程，FIT、Apple Health、Garmin Connect 的處理委派給現有工具，並要求可獨立運作及提供離線 `--skill`。使用者同日回覆 OK，同意依[命令與地點查詢介面](../spec/fit-archive.md)開發，並指定[獨立里程碑 M6](../milestones/m6-ride-archive.md)追蹤。

## 背景

每趟歸檔會先取得各設備的活動，再從 Bryton 軌跡辨識景點，最後依個人順位命名與計數。來源格式或平台驗證方式的變更應由熟悉該來源的工具處理，個人命名規則則只需維護一份。

## 決策

- `fit-archive` 使用本機子程序的公開命令、JSON 結果與結束碼。它負責配對候選活動、逐筆確認、檔案命名與搬存、保存處理紀錄及更新計數。對 FIT 或 ZIP 只做一般檔案操作。
- 來源查詢、下載及 Apple 轉製委派給對應的 `fit-query-*`。需要解讀逐點 GPS 的地點命中屬於檢查工具的工作，由 `fit-inspector places` 回報命中 ID。主控依個人清單排序該結果。實際產生合併 FIT 委派給 `fit-merge`。
- 主控的依賴樹須排除 FIT SDK、FIT parser 及來源平台客戶端。本機資料齊備時，整趟歸檔可在斷網環境執行。選用 Garmin Connect 即時查詢時由 `fit-query-garmin` 自行連線與讀取憑證。
- 使用者可直接從終端執行。Agent 是使用者選擇的另一種呼叫方式，使用同一份工作流程。`--skill` 及 `--skill index` 隨執行檔離線提供；日常執行只用本機地點定義。

## 影響

現有 `fit-inspector inspect` 回報取樣及欄位統計。景點命中查詢提供獨立的 `places` 介面。Google Maps 用於首次準備地點資料，已保存的座標足以供之後每趟判定。

## 替代方案

主控直接連結 FIT 程式庫，或自行解讀 `fit-inspector raw` 的逐幀 JSON，都會讓主控承擔軌跡解讀與座標有效性的處理。保留專責 CLI 邊界，使景點檢查也可單獨使用。

## 後續工作

M6 的驗收紀錄涵蓋斷網、缺少指定來源、逐筆確認、離線 skill 及主控的依賴樹。[規格與驗收情境](../spec/fit-archive.md)
