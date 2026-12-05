# 功能建議

收集已提出、待排期的想法。每項保留固定編號、想解決的問題與待決定事項。選入開發時，在原項目補上對應的 milestone 或 task 連結。

## B-001　車錶原檔備份到 NAS，歸檔後清理車錶

**狀態**　一般磁碟預覽驗收通過，列於 [M6-5](milestones/m6-ride-archive.md)，目標 0.3.1。2026-12-06 提出，延續原有 `copy-gps` 工作流程；同日騎士要求先切換正式歸檔目的地，再設計備份與清理。備份介面、NAS 驗證與失敗情境見[備份與清理規格](decisions/2026-12-06-device-backup-and-cleanup.md)。

騎士希望將車錶上的原始 FIT 備份到自己指定的 NAS 路徑。騎乘歸檔完成、NAS 原檔備份也確認成功後，可刪除車錶上對應的記錄，釋放容量。

**已確認的順序**　以檔案安全與完整性為優先。`run` 每成功歸檔一筆，才備份該筆、核對 NAS 副本並清理同一個車錶原檔，之後才開始下一筆。備份或驗證失敗時顯示錯誤，保留車錶原檔及已完成的歸檔，直接處理下一筆。預設接續備份，可用命令列參數略過；失敗時不自動重試，騎士可在之後手動指定一筆重跑。[逐筆安全決策](decisions/2026-12-06-per-ride-backup-safety.md)

**目錄配置**　騎士指定 `Bike/Records/` 與 `Bike/Backup/` 為同層目錄。`Bike/` 之前的路徑由使用者指定。

- `Bike/Records/` 是 `tools.fit-archive.root`。沿用現有結構：根目錄放 `counters.yaml`，各趟在 `<年份>/<騎乘名稱>/` 保存來源、合併 FIT 與 `ride.json`。
- `Bike/Backup/<device name>/*.fit` 是原檔備份。每台設備一個子目錄，裡面直接保存原始檔名，例如 `Bike/Backup/Bryton Rider 460/261205134054.fit`。0.3.0 尚無 `backup` 設定欄位。

**實際環境**　騎士透過 macOS 的 Synology Drive 隨需同步存取 NAS。原檔可先寫入指定的本機同步資料夾，Drive 隨後上傳。設計清理條件時，須能分辨「副本已寫入 Mac」與「NAS 已收到完整副本」。[Synology 隨需同步說明](https://kb.synology.com/en-au/DSM/tutorial/What_is_On-demand_Sync)

歸檔庫也可以另選同步資料夾。騎士希望沿用 `tools.fit-archive.root`，只以路徑設定選擇目的地。2026-12-06 在 Mac mini 的 Synology Drive 同步目錄，以 Homebrew 0.3.0 及兩份合成 FIT 驗證預覽、正式歸檔、來源與輸出的 SHA-256、FIT 讀回及重跑。測試計數從 4 增至 5，重跑維持 5。

在 Finder 釋放測試資料夾空間後，已核對 `counters.yaml`、`ride.json` 與合併 FIT 均為僅在線上。再次預覽只下載前兩者，合併 FIT 維持僅在線上。重跑辨識既有歸檔；主動讀取 FIT 後，雜湊符合先前的輸出，檢查器也成功解析。

**待決定**　正式 SMB 路徑與掛載實測結果待補。

同日修訂，主要需求可用一般磁碟完成，CloudStorage 另驗。預覽版使用本機合成 FIT 驗收。[一般磁碟決策](decisions/2026-12-06-local-backup-cleanup.md)
