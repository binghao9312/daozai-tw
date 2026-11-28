# 郵箱檢視擴充套件（mail.view v1）

無指令碼資源外掛，啟用後擴充套件原生郵箱頁。未啟用或解除安裝後恢復原來的郵箱頁。只能啟用一個郵箱檢視。請在支援本能力的本體釋出後再上架外掛。

維護者負責清單、檢視配置、設定項、封面和外掛版本，不需要提交假郵件或指令碼。郵件資料、收信、驗證碼、原生閱讀器和本機／同步寫操作由本體負責，外掛不讀取這些資料。

## plugin.json

```json
{
  "id": "author.mail-view",
  "name": "多帳號郵箱檢視",
  "author": "Author",
  "version": "1.0.0",
  "api": 1,
  "runtime": "assets",
  "entry": "mail-view.json",
  "cover": "cover.png",
  "owner": "mail",
  "capabilities": [
    "mail.view",
    "settings"
  ],
  "dataVersion": 1,
  "permissions": {},
  "settings": [
    {
      "key": "since",
      "label": "起始日期（0001-01-01 表示不限）",
      "type": "date",
      "default": "0001-01-01"
    },
    {
      "key": "nicknames",
      "label": "郵箱別名",
      "type": "list",
      "default": "[]",
      "maxItems": 20,
      "item": [
        {
          "key": "address",
          "label": "已連線的完整郵箱地址",
          "type": "text",
          "default": "請輸入郵箱"
        },
        {
          "key": "alias",
          "label": "別名",
          "type": "text",
          "default": "請輸入別名"
        }
      ]
    }
  ]
}
```

## mail-view.json

```json
{"version":1,"showUnread":true,"startDateSetting":"since","aliasesSetting":"nicknames"}
```

日期和別名設定可省略。日期按裝置時區計算；已指定日期時只顯示收信日期明確且符合範圍的郵件。列表、未讀數和回收站共用篩選範圍。單帳號且未按日期篩選時才啟用批次已讀；按日期篩選時請逐封操作。別名僅作為介面標籤，不參與郵件和帳號標識。

## 驗收

用兩個隔離的測試郵箱檢查帳號切換、同名別名、未讀數、回收站、相同 UID 的不同郵件、掃碼/驗證碼提醒及停用回退。分別驗證僅本機與同步操作不觸及其他帳號。
