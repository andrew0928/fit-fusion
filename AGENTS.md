# 專案協作

共通開發原則請參考 [Andrew 專案開發規範](AGENTS.andrew-project-template.md)。

以 [CONTEXT.md](docs/CONTEXT.md) 的里程碑與資料保存要求為準。處理活動資料時以唯讀方式開啟來源 FIT，產物另存。唯一的清理例外是 B-001 已提交的單筆車錶原檔，須按[備份與清理規格](docs/decisions/2026-12-06-device-backup-and-cleanup.md)及[一般磁碟修訂](docs/decisions/2026-12-06-local-backup-cleanup.md)驗證歸檔、備份副本、設備身分及刪除授權。

## 決策紀錄

討論或實作中形成的重要決策，依 [決策文件規範](docs/decisions/README.md) 以繁體中文記錄，並在同一次變更更新索引。適用範圍包括 FIT 函式庫選型、時間對齊、感測器資料優先順序，以及未知欄位與匯出相容性的處理。

仍在比較的方案標為 `proposed`，記下待驗證條件。使用者已確認採用的決策標為 `accepted`，並記下確認依據。後續改變方向時，保留原決策及其取代關係。
